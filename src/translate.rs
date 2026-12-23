use crate::wide;
use std::{
    collections::VecDeque,
    ptr::null,
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;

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

fn encode(input: &str) -> String {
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
    let path = format!("/get?q={}&langpair={from}%7C{to}", encode(text));
    let data = unsafe { get(&path) }?;
    let value = parse(&data, from)?;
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
struct Handle(*mut std::ffi::c_void);
impl Handle {
    fn new(h: *mut std::ffi::c_void) -> Result<Self, &'static str> {
        if h.is_null() {
            Err(NETWORK)
        } else {
            Ok(Self(h))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
unsafe fn get(path: &str) -> Result<Vec<u8>, &'static str> {
    let session = Handle::new(WinHttpOpen(
        wide("SnapLingua/0.4").as_ptr(),
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        null(),
        null(),
        0,
    ))?;
    WinHttpSetTimeouts(session.0, 3500, 3500, 5000, 7000);
    let host = Handle::new(WinHttpConnect(
        session.0,
        wide("api.mymemory.translated.net").as_ptr(),
        443,
        0,
    ))?;
    let req = Handle::new(WinHttpOpenRequest(
        host.0,
        wide("GET").as_ptr(),
        wide(path).as_ptr(),
        null(),
        null(),
        null(),
        WINHTTP_FLAG_SECURE,
    ))?;
    let redirects = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
    if WinHttpSetOption(
        req.0,
        WINHTTP_OPTION_REDIRECT_POLICY,
        (&redirects as *const u32).cast(),
        4,
    ) == 0
        || WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
        || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
    {
        return Err(NETWORK);
    }
    let mut bytes = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let mut n = 0;
        if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
            return Err(NETWORK);
        }
        if n == 0 {
            break;
        }
        if bytes.len() + n as usize > 512 * 1024 {
            return Err("Translation response too large.");
        }
        bytes.extend_from_slice(&buf[..n as usize]);
    }
    Ok(bytes)
}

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
