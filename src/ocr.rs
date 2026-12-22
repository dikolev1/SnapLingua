use crate::translate::LANG;
use std::ptr::null_mut;
use windows::{
    core::Result as WinResult,
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    Win32::{
        System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
        UI::Accessibility::*,
    },
};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
pub struct Apartment;
impl Apartment {
    pub fn open() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED).is_ok().then(|| Self) }
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}

pub fn selected() -> WinResult<String> {
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let el = ui.GetFocusedElement()?;
        if el.CurrentIsPassword()?.as_bool() {
            return Ok(String::new());
        }
        let pattern: IUIAutomationTextPattern = el.GetCurrentPatternAs(UIA_TextPatternId)?;
        let ranges = pattern.GetSelection()?;
        if ranges.Length()? != 1 {
            return Ok(String::new());
        }
        let s = ranges.GetElement(0)?.GetText(501)?.to_string();
        Ok(s.trim().to_owned())
    }
}

pub struct Crop {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u8>,
    pub point: Option<(f32, f32)>,
}

pub unsafe fn capture(start: POINT, end: POINT) -> Result<Crop, &'static str> {
    let click = (start.x - end.x).abs() < 5 && (start.y - end.y).abs() < 5;
    let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let right = left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let bottom = top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
    let (x, y, r, b) = if click {
        (start.x - 200, start.y - 48, start.x + 200, start.y + 48)
    } else {
        (
            start.x.min(end.x) - 3,
            start.y.min(end.y) - 3,
            start.x.max(end.x) + 3,
            start.y.max(end.y) + 3,
        )
    };
    let x = x.max(left);
    let y = y.max(top);
    let cw = r.min(right) - x;
    let ch = b.min(bottom) - y;
    if cw < 2 || ch < 2 {
        return Err("Drag a box around the text.");
    }
    let scale = (if ch < 120 { 2.0_f32 } else { 1.0 })
        .min(2400.0 / cw.max(ch) as f32)
        .min((850000.0 / (cw as f32 * ch as f32)).sqrt());
    let w = ((cw as f32 * scale) as i32).max(1);
    let h = ((ch as f32 * scale) as i32).max(1);
    let mut info: BITMAPINFO = std::mem::zeroed();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = w;
    info.bmiHeader.biHeight = -h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits = null_mut();
    let screen = GetDC(null_mut());
    let dc = CreateCompatibleDC(screen);
    let bmp = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let prev = SelectObject(dc, bmp);
    SetStretchBltMode(dc, HALFTONE);
    let ok = !bits.is_null()
        && !prev.is_null()
        && StretchBlt(dc, 0, 0, w, h, screen, x, y, cw, ch, SRCCOPY) != 0;
    GdiFlush();
    let pixels = if ok {
        std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec()
    } else {
        vec![]
    };
    SelectObject(dc, prev);
    DeleteObject(bmp);
    DeleteDC(dc);
    ReleaseDC(null_mut(), screen);
    if !ok {
        return Err("Screen capture failed. Try another window.");
    }
    Ok(Crop {
        w,
        h,
        pixels,
        point: click.then_some(((start.x - x) as f32 * scale, (start.y - y) as f32 * scale)),
    })
}
fn bitmap(crop: &Crop) -> WinResult<SoftwareBitmap> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(&crop.pixels)?;
    let buf = writer.DetachBuffer()?;
    SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, crop.w, crop.h)
}

fn read(
    engine: &OcrEngine,
    bitmap: &SoftwareBitmap,
    point: Option<(f32, f32)>,
) -> WinResult<String> {
    let result = engine.RecognizeAsync(bitmap)?.get()?;
    let mut lines = Vec::new();
    let mut closest = 0.65_f32;
    let mut word = String::new();
    for line in result.Lines()? {
        if let Some((x, y)) = point {
            for item in line.Words()? {
                let r = item.BoundingRect()?;
                let dx = (r.X - x).max(x - r.X - r.Width).max(0.0);
                let dy = (r.Y - y).max(y - r.Y - r.Height).max(0.0);
                let distance = dx.hypot(dy) / r.Height.max(1.);
                if distance < closest {
                    closest = distance;
                    word = item.Text()?.to_string_lossy();
                }
            }
        } else {
            lines.push(line.Text()?.to_string_lossy())
        }
    }
    Ok(if point.is_some() {
        word.trim().to_owned()
    } else {
        lines.join("\n").trim().to_owned()
    })
}

fn score(s: &str, lang: &str) -> i32 {
    if s.is_empty() {
        return i32::MIN;
    }
    let mut good = 0;
    let mut bad = 0;
    // Wrong-script OCR often expands a single glyph into a mixture of
    // capitals, lowercase letters and digits. Prefer coherent words.
    for word in s.split_whitespace() {
        let mut lower = false;
        for c in word.chars() {
            if lower && c.is_uppercase() {
                bad += 6;
            }
            lower |= c.is_lowercase();
        }
        if lower && word.chars().any(|c| c.is_numeric()) {
            bad += 5;
        }
    }
    for c in s.chars() {
        if c.is_alphanumeric() {
            good += 2;
            if match lang {
                "ru" | "uk" | "kk" => ('\u{0400}'..='\u{052f}').contains(&c),
                "zh" | "ja" => ('\u{3000}'..='\u{9fff}').contains(&c),
                "ko" => ('\u{ac00}'..='\u{d7af}').contains(&c),
                _ => c.is_ascii_alphabetic() || ('À'..='ÿ').contains(&c),
            } {
                good += 2;
            }
        } else if !c.is_whitespace() && !".,!?-'".contains(c) {
            bad += 3;
        }
    }
    good - bad
}
fn engines() -> Vec<(String, Language)> {
    let mut langs = Vec::new();
    if let Ok(installed) = OcrEngine::AvailableRecognizerLanguages() {
        for l in installed {
            if let Ok(tag) = l.LanguageTag() {
                let code = tag
                    .to_string_lossy()
                    .split('-')
                    .next()
                    .unwrap_or("")
                    .to_lowercase();
                if LANG.iter().any(|(id, _)| id.starts_with(&code))
                    && !langs.iter().any(|(existing, _)| existing == &code)
                {
                    langs.push((code, l));
                }
            }
        }
    }
    langs
}
pub fn recognize(crop: Crop, source: Option<usize>) -> Result<String, &'static str> {
    let image = bitmap(&crop).map_err(|_| "Could not prepare this selection.")?;
    let point = crop.point;
    drop(crop);
    let langs = engines();
    let requested = source.map(|idx| LANG[idx].0.split('-').next().unwrap());
    let mut best = String::new();
    let mut found = false;
    let mut rank = i32::MIN;
    for (code, lang) in langs {
        if let Some(want) = requested {
            let exact = code == want;
            let similar = matches!(want, "fr" | "de" | "es" | "en") && code == "en"
                || matches!(want, "uk" | "kk") && code == "ru";
            if !exact && !similar {
                continue;
            }
        }
        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
            found = true;
            if let Ok(text) = read(&engine, &image, point) {
                let n = score(&text, &code);
                if n > rank || (requested == Some(&code) && !text.is_empty()) {
                    rank = n;
                    best = text;
                    if requested == Some(&code) {
                        break;
                    }
                }
            }
        }
    }
    let _ = image.Close();
    if !found {
        Err("OCR pack missing. Use Alt+T on selected text or install the Windows language pack.")
    } else if best.is_empty() {
        Err("No text found. Drag a closer box or change the source language.")
    } else {
        Ok(best)
    }
}
