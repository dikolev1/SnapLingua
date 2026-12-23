//! Optional local Tesseract data next to the executable. Only load one model at a time.
use crate::{ocr::Crop, stroke::Word, wide};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::PathBuf,
    ptr::null_mut,
    sync::Mutex,
};
use windows_sys::Win32::{Foundation::*, System::LibraryLoader::*};

const MODELS: [&str; 10] = [
    "eng", "rus", "kaz", "ukr", "jpn", "chi_sim", "fra", "deu", "spa", "kor",
];
static LOCK: Mutex<()> = Mutex::new(());
type Api = *mut c_void;
struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
fn directory() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(p) = std::env::var_os("SNAP_TEST_OCR") {
        return Some(p.into());
    }
    Some(std::env::current_exe().ok()?.parent()?.join("ocr"))
}

pub fn read(crop: &Crop, id: usize) -> Option<(String, f32)> {
    let dir = directory()?;
    let model = MODELS[id];
    if !dir.join(format!("{model}.traineddata")).is_file() {
        return None;
    }
    let _guard = LOCK.lock().ok()?;
    let dll = wide(dir.join("tesseract50.dll").to_str()?);
    let path = CString::new(dir.to_str()?).ok()?;
    let lang = CString::new(model).ok()?;
    unsafe {
        let module = LoadLibraryExW(
            dll.as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if module.is_null() {
            return None;
        }
        let _lib = Library(module);
        // C API signatures from Tesseract's capi.h. Resolve the full set before allocating.
        macro_rules! symbol {
            ($name:literal,$ty:ty) => {
                std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(GetProcAddress(
                    module,
                    concat!($name, "\0").as_ptr(),
                )?)
            };
        }
        let create = symbol!("TessBaseAPICreate", unsafe extern "C" fn() -> Api);
        let delete = symbol!("TessBaseAPIDelete", unsafe extern "C" fn(Api));
        let init = symbol!(
            "TessBaseAPIInit3",
            unsafe extern "C" fn(Api, *const c_char, *const c_char) -> i32
        );
        let mode = symbol!("TessBaseAPISetPageSegMode", unsafe extern "C" fn(Api, i32));
        let set = symbol!(
            "TessBaseAPISetImage",
            unsafe extern "C" fn(Api, *const u8, i32, i32, i32, i32)
        );
        let tsv = symbol!(
            "TessBaseAPIGetTsvText",
            unsafe extern "C" fn(Api, i32) -> *mut c_char
        );
        let free = symbol!("TessDeleteText", unsafe extern "C" fn(*mut c_char));
        let api = create();
        if api.is_null() {
            return None;
        }
        if init(api, path.as_ptr(), lang.as_ptr()) != 0 {
            delete(api);
            return None;
        }
        let gray: Vec<u8> = crop
            .pixels
            .chunks_exact(4)
            .map(|p| ((p[0] as u16 + 2 * p[1] as u16 + p[2] as u16) / 4) as u8)
            .collect();
        mode(api, 6);
        set(api, gray.as_ptr(), crop.w, crop.h, 1, crop.w);
        let data = tsv(api, 0);
        let result = if !data.is_null() {
            let rows = CStr::from_ptr(data).to_string_lossy();
            let words = parse(&rows);
            let selected = crop.stroke.select(&words);
            free(data);
            Some(selected)
        } else {
            None
        };
        delete(api);
        result
    }
}
fn parse(rows: &str) -> Vec<Word> {
    let mut result = Vec::new();
    for row in rows.lines() {
        let f: Vec<_> = row.splitn(12, '\t').collect();
        if f.len() != 12 || f[0] != "5" || f[11].trim().is_empty() {
            continue;
        }
        let number = |i: usize| f[i].parse::<f32>().unwrap_or(0.);
        let (x, y) = (number(6), number(7));
        result.push(Word {
            text: f[11].trim().into(),
            bounds: [x, y, x + number(8), y + number(9)],
            confidence: number(10),
        });
    }
    result
}

pub fn supplement(crop: &Crop, native: String, missing: impl Fn(usize) -> bool) -> String {
    // Keep the common Windows path fast. Probe other scripts for a poor native result.
    let mut best = native.clone();
    let mut rank = 0.;
    let cyr = native
        .chars()
        .any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё' | 'і' | 'І'));
    let latin = native.chars().any(|c| c.is_ascii_alphabetic());
    let alpha = native.chars().filter(|c| c.is_alphabetic()).count();
    let mixed = native
        .split_whitespace()
        .any(|w| w.chars().skip(1).any(char::is_uppercase) && w.chars().any(char::is_lowercase));
    // Mixed case is common in product names. When the English model
    // independently agrees, avoid replacing the word with another script.
    if mixed
        && latin
        && native.is_ascii()
        && !missing(0)
        && read(crop, 0).is_some_and(|(text, confidence)| confidence >= 90. && text == native)
    {
        return native;
    }
    let uncertain = alpha == 0
        || (cyr && latin)
        || mixed
        || native
            .chars()
            .filter(|c| !c.is_alphanumeric() && !c.is_whitespace())
            .count()
            * 3
            > alpha
        || (alpha >= 2 && !native.chars().any(char::is_lowercase));
    if !uncertain && (latin || cyr) {
        // Windows English and Russian OCR can flatten accents or replace
        // language-specific letters. Only accept confident alternate spellings.
        let candidates: &[usize] = if cyr { &[2, 3] } else { &[8, 6, 7] };
        for &id in candidates {
            if !missing(id) {
                continue;
            }
            if let Some((alt, conf)) = read(crop, id) {
                let distinct = if cyr {
                    alt.to_lowercase()
                        .contains(['ә', 'ғ', 'қ', 'ң', 'ө', 'ұ', 'ү', 'һ', 'і', 'ї', 'є', 'ґ'])
                } else {
                    alt.chars()
                        .any(|c| matches!(c, 'À'..='ÿ' | 'Œ' | 'œ' | '¿' | '¡'))
                };
                if !distinct && conf > 95. && native == alt {
                    break;
                }
                if distinct
                    && conf > 89.
                    && (alt.chars().count().abs_diff(native.chars().count()) <= 2
                        || (crop.stroke.path.len() > 1
                            && alt.split_whitespace().count() > native.split_whitespace().count()))
                    && conf > rank
                {
                    best = alt;
                    rank = conf;
                    if conf >= 95. {
                        break;
                    }
                }
            }
        }
        return best;
    }
    if !uncertain {
        return native;
    }
    let ids: &[usize] = &[4, 5, 9, 2, 3, 0, 1, 6, 7, 8];
    for &id in ids {
        if !missing(id) {
            continue;
        }
        let Some((s, conf)) = read(crop, id) else {
            continue;
        };
        let matches = match id {
            4 | 5 => s
                .chars()
                .any(|c| matches!(c,'\u{3040}'..='\u{30ff}'|'\u{3400}'..='\u{9fff}')),
            9 => s.chars().any(|c| matches!(c, '\u{ac00}'..='\u{d7a3}')),
            1..=3 => s.chars().any(|c| matches!(c, '\u{0400}'..='\u{052f}')),
            _ => s.chars().any(|c| c.is_ascii_alphabetic()),
        };
        if matches && conf > rank && (conf >= 65. || native.is_empty()) {
            rank = conf;
            best = s;
            if rank >= 95. {
                break;
            }
        }
    }
    best
}
