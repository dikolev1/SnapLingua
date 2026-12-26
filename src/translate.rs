use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

pub const LANG: [(&str, &str); 10] = [
    ("en", "English"),
    ("ru", "Русский"),
    ("kk", "Қазақша"),
    ("uk", "Українська"),
    ("ja", "日本語"),
    ("zh-CN", "中文 (简体)"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("ko", "한국어"),
];

#[derive(Clone, Debug)]
pub struct Translation {
    pub from: String,
    pub text: String,
    pub cached: bool,
}
type Answer = Result<Translation, &'static str>;
struct Entry {
    key: String,
    value: Translation,
    time: Instant,
}
static CACHE: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());
pub fn clear() {
    CACHE.lock().unwrap().clear();
}

// Leave ambiguous text to the service, especially single Han characters and
// Cyrillic words that occur in several of the supported languages.
fn hint(text: &str) -> &'static str {
    let s = text.to_lowercase();
    if s.contains(['ә', 'ғ', 'қ', 'ң', 'ө', 'ұ', 'ү', 'һ']) {
        "kk"
    } else if s.contains(['ї', 'є', 'ґ']) || s.contains("ранку") || s.contains("дякую")
    {
        "uk"
    } else if s.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c)) {
        "ja"
    } else if s.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c)) {
        "ko"
    } else {
        "autodetect"
    }
}

pub(crate) fn encode(input: &str) -> String {
    let mut s = String::new();
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            s.push(b as char)
        } else {
            use std::fmt::Write;
            write!(s, "%{b:02X}").unwrap();
        }
    }
    s
}
const SAME: &str = "Choose two different languages.";

pub fn language(tag: &str) -> Option<usize> {
    LANG.iter()
        .position(|(id, _)| id.split('-').next() == tag.split('-').next())
}

// Both fields share this routing policy. The field being edited never forces
// a source language. A script hint only changes which target we try first.
pub fn route(
    text: &str,
    source: Option<usize>,
    target: Option<usize>,
    primary: usize,
    second: usize,
) -> Result<(Translation, usize), &'static str> {
    let guess = source.or_else(|| language(hint(text))).or_else(|| {
        let cyr = text.chars().any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё'));
        if cyr {
            Some(1)
        } else if text.chars().any(|c| matches!(c, '\u{4e00}'..='\u{9fff}')) {
            Some(5)
        } else if text.is_ascii() && text.chars().any(|c| c.is_ascii_alphabetic()) {
            Some(0)
        } else {
            None
        }
    });
    let choose = |detected: Option<usize>| {
        let preferred = target.unwrap_or(primary);
        if detected == Some(preferred) {
            if preferred == primary {
                second
            } else {
                primary
            }
        } else {
            preferred
        }
    };
    let first = choose(guess);
    let result = translate(text, source, first);
    // MyMemory returns a special 403 when automatic detection matches the
    // requested destination. It is safe to retry the other direction once.
    let detected = match &result {
        Err(e) if *e == SAME => Some(first),
        Ok(t) => language(&t.from).or(guess),
        Err(e) => return Err(*e),
    };
    let actual = choose(detected);
    if actual == first {
        return result.map(|t| (t, first));
    }
    translate(text, detected, actual).map(|t| (t, actual))
}
pub fn translate(text: &str, source: Option<usize>, target: usize) -> Answer {
    if text.len() > 500 {
        return Err("Select a shorter passage (up to 500 UTF-8 bytes).");
    }
    let from = source.map(|i| LANG[i].0).unwrap_or_else(|| hint(text));
    let to = LANG[target].0;
    if from == to {
        return Ok(Translation {
            from: from.into(),
            text: text.into(),
            cached: false,
        });
    }
    let key = format!("{from}|{to}|{text}");
    {
        let mut cache = CACHE.lock().unwrap();
        cache.retain(|e| e.time.elapsed() < Duration::from_secs(900));
        if let Some(e) = cache.iter().find(|e| e.key == key) {
            return Ok(Translation {
                cached: true,
                ..e.value.clone()
            });
        }
    }
    let value = validated(text, from, to, |query, lang| {
        let path = format!("/get?q={}&langpair={lang}%7C{to}", encode(query));
        let data =
            crate::http::get(crate::http::Endpoint::Translation, &path).map_err(|_| NETWORK)?;
        parse(&data, lang)
    })?;
    let mut cache = CACHE.lock().unwrap();
    if cache.len() >= 96 {
        cache.pop_front();
    }
    cache.push_back(Entry {
        key,
        value: value.clone(),
        time: Instant::now(),
    });
    Ok(value)
}
// Some machine translations contain fragments of typesetting commands
// embedded in words. Do not strip them: letters may also have been lost.
fn malformed(input: &str, output: &str) -> bool {
    let output = output.to_ascii_lowercase();
    let input = input.to_ascii_lowercase();
    ["mathrm", "mathbf", "mathit", "mathsf", "textbf", "textrm"]
        .iter()
        .any(|tag| {
            !input.contains(tag)
                && output.match_indices(tag).any(|(pos, _)| {
                    let before = output[..pos].chars().next_back();
                    let after = output[pos + tag.len()..].chars().next();
                    let foreign = |c: char| !c.is_ascii() && c.is_alphabetic();
                    before == Some('\\')
                        || before.is_some_and(foreign)
                        || after.is_some_and(foreign)
                })
        })
}

fn validated(
    text: &str,
    from: &str,
    to: &str,
    mut request: impl FnMut(&str, &str) -> Answer,
) -> Answer {
    let mut value = request(text, from)?;
    if !malformed(text, &value.text) {
        return Ok(value);
    }
    const INVALID: &str = "Invalid translation. Try editing the text or changing the language.";
    let explicit = language(if from == "autodetect" {
        &value.from
    } else {
        from
    })
    .map(|i| LANG[i].0)
    .filter(|lang| *lang != to)
    .ok_or(INVALID)?;
    if from == "autodetect" {
        value = request(text, explicit)?;
        if !malformed(text, &value.text) {
            return Ok(value);
        }
    }
    // All-caps display titles can produce a different translation in sentence case.
    if text.split_whitespace().count() > 1
        && text.chars().any(char::is_uppercase)
        && !text.chars().any(char::is_lowercase)
    {
        let mut chars = text.chars();
        let sentence = format!("{}{}", chars.next().unwrap(), chars.as_str().to_lowercase());
        if sentence.len() <= 500 {
            value = request(&sentence, explicit)?;
            if !malformed(text, &value.text) {
                return Ok(value);
            }
        }
    }
    Err(INVALID)
}

fn parse(bytes: &[u8], from: &str) -> Answer {
    let j: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "Invalid translation response. Try again.")?;
    if j["responseDetails"]
        .as_str()
        .is_some_and(|m| m.to_ascii_uppercase().contains("TWO DISTINCT LANGUAGES"))
    {
        return Err(SAME);
    }
    if j["quotaFinished"] == true || j["responseStatus"] == 429 || j["responseStatus"] == "429" {
        return Err("MyMemory daily limit reached. Copy still works.");
    }
    if j["responseStatus"] != 200 && j["responseStatus"] != "200" {
        return Err("Translation unavailable. Try setting the source language.");
    }
    let d = &j["responseData"];
    let text = d["translatedText"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("No translation found.")?;
    let source = d["detectedLanguage"]
        .as_str()
        .unwrap_or(if from == "autodetect" { "auto" } else { from });
    Ok(Translation {
        from: source.into(),
        text: text.into(),
        cached: false,
    })
}

const NETWORK: &str = "Cannot reach MyMemory. Check your connection.";
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escape() {
        assert_eq!(encode("é +&?#"), "%C3%A9%20%2B%26%3F%23")
    }
    #[test]
    fn scripts() {
        for (s, id) in [
            ("Қазақша", "kk"),
            ("Київ", "uk"),
            ("ありがとう", "ja"),
            ("안녕", "ko"),
            ("la", "autodetect"),
        ] {
            assert_eq!(hint(s), id)
        }
    }
    #[test]
    fn limit() {
        assert!(translate(&"漢".repeat(167), None, 0).is_err())
    }
    #[test]
    fn broken_markup_is_retried_before_caching() {
        let phrase = "SOUL REFRACTION";
        let bad = "ПРЕЛmathrmЕНИЕ ДУШИ";
        let good = "ПРЕЛОМЛЕНИЕ ДУШИ";
        let reply = |s: &str| {
            Ok(Translation {
                from: "en".into(),
                text: s.into(),
                cached: false,
            })
        };
        let t = validated(phrase, "autodetect", "ru", |q, lang| {
            assert_eq!(q, phrase);
            if lang == "en" {
                reply(good)
            } else {
                reply(bad)
            }
        })
        .unwrap();
        assert_eq!(t.text, good);
        assert!(validated(phrase, "en", "ru", |_, _| reply(bad)).is_err());
        assert!(
            validated(phrase, "en", "ru", |q, _| if q == "Soul refraction" {
                reply(good)
            } else {
                reply(bad)
            })
            .is_ok()
        );
        assert!(!malformed(r"\mathrm{x}", r"\mathrm{x}"));
        assert!(!malformed("text", "версия Windows"));
    }
    #[test]
    fn replies() {
        let t=parse(br#"{"responseStatus":200,"responseData":{"detectedLanguage":"de","translatedText":"hello"}}"#,"autodetect").unwrap();
        assert_eq!(t.from, "de");
        assert_eq!(t.text, "hello");
        assert!(parse(br#"{"responseStatus":"429"}"#, "en").is_err());
        assert!(parse(b"invalid", "en").is_err());
        assert_eq!(parse(br#"{"responseStatus":403,"responseDetails":"PLEASE SELECT TWO DISTINCT LANGUAGES"}"#,"autodetect").unwrap_err(),SAME);
    }
    #[test]
    #[ignore = "uses MyMemory"]
    fn network() {
        let t = Instant::now();
        let a = translate("Good morning", None, 1).unwrap();
        println!("{a:?} {:?}", t.elapsed());
        assert!(!a.text.is_empty());
        assert!(translate("Good morning", None, 1).unwrap().cached);
    }
}
