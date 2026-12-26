use crate::{
    stroke::{Stroke, Word},
    translate::LANG,
};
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

// Standard Edit controls (including WinForms) sometimes expose only a
// ValuePattern through UI Automation. Inspect the focused control's actual
// selection, with short timeouts and no synthesized Ctrl+C or clipboard reads.
pub(crate) unsafe fn edit_selection(active: HWND) -> Option<String> {
    let mut gui: GUITHREADINFO = std::mem::zeroed();
    gui.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    let tid = GetWindowThreadProcessId(active, null_mut());
    if tid == 0 || GetGUIThreadInfo(tid, &mut gui) == 0 || gui.hwndFocus.is_null() {
        return None;
    }
    let edit = gui.hwndFocus;
    let mut buf = [0u16; 256];
    let len = GetClassNameW(edit, buf.as_mut_ptr(), 256);
    let class = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
    if class != "edit" && !class.starts_with("windowsforms10.edit.") {
        return None;
    }
    let send = |msg, w, l| {
        let mut result = 0;
        (SendMessageTimeoutW(
            edit,
            msg,
            w,
            l,
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            90,
            &mut result,
        ) != 0)
            .then_some(result)
    };
    const EM_GETSEL: u32 = 176;
    const EM_GETPASSWORDCHAR: u32 = 210;
    if GetWindowLongW(edit, GWL_STYLE) & ES_PASSWORD != 0 || send(EM_GETPASSWORDCHAR, 0, 0)? != 0 {
        return Some(String::new());
    }
    let range = send(EM_GETSEL, 0, 0)?;
    if range as u32 == u32::MAX {
        return None;
    }
    let start = range & 0xffff;
    let end = (range >> 16) & 0xffff;
    if start >= end {
        return Some(String::new());
    }
    let mut text = vec![0u16; end + 1];
    let n = send(WM_GETTEXT, text.len(), text.as_mut_ptr() as isize)?;
    if n < end
        || send(EM_GETSEL, 0, 0)? != range
        || GetGUIThreadInfo(tid, &mut gui) == 0
        || gui.hwndFocus != edit
    {
        return Some(String::new());
    }
    Some(
        String::from_utf16_lossy(&text[start..end])
            .trim()
            .to_owned(),
    )
}

// A web selection can span several leaf controls. Only the containing
// document may implement TextPattern. Never request the entire document.
unsafe fn selection_ranges(element: &IUIAutomationElement) -> WinResult<String> {
    let pattern: IUIAutomationTextPattern = element.GetCurrentPatternAs(UIA_TextPatternId)?;
    let ranges = pattern.GetSelection()?;
    let mut text = String::new();
    for i in 0..ranges.Length()?.min(16) {
        let part = ranges.GetElement(i)?.GetText(501)?.to_string();
        let part = part.trim();
        if !part.is_empty() {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(part);
            if text.len() > 500 {
                break;
            }
        }
    }
    Ok(text)
}

// On the pointer path accept a selection only from a visible document,
// never an unfocused edit box with a saved highlight.
unsafe fn selection_in_tree(
    ui: &IUIAutomation,
    active: HWND,
    mut element: IUIAutomationElement,
    focused: bool,
) -> Option<String> {
    let walker = ui.RawViewWalker().ok()?;
    for depth in 0..24 {
        if element.CurrentIsPassword().ok()?.as_bool() {
            return Some(String::new());
        }
        let handle = element.CurrentNativeWindowHandle().ok()?.0;
        if !handle.is_null() && GetAncestor(handle, GA_ROOT) != active {
            break;
        }
        let role = element.CurrentControlType().ok()?;
        let document = role == UIA_DocumentControlTypeId;
        if (document || (focused && (depth == 0 || role == UIA_EditControlTypeId)))
            && !element.CurrentIsOffscreen().ok()?.as_bool()
        {
            if let Ok(text) = selection_ranges(&element) {
                if !text.is_empty() {
                    return Some(text);
                }
            }
        }
        if role == UIA_EditControlTypeId {
            return focused.then(String::new);
        }
        if document || handle == active {
            break;
        }
        element = walker.GetParentElement(&element).ok()?;
    }
    None
}

pub fn selected(active: HWND, point: POINT) -> WinResult<String> {
    unsafe {
        if active.is_null() || GetForegroundWindow() != active {
            return Ok(String::new());
        }
        if let Some(text) = edit_selection(active) {
            return Ok(text);
        }
        let ui: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        let _ = ui.SetConnectionTimeout(200);
        let _ = ui.SetTransactionTimeout(200);
        // Chromium can enable its accessibility provider on the first query.
        for attempt in 0..2 {
            if attempt == 1 {
                std::thread::sleep(std::time::Duration::from_millis(55));
            }
            if GetForegroundWindow() != active {
                break;
            }
            if let Ok(el) = ui.GetFocusedElement() {
                if let Some(text) = selection_in_tree(&ui, active, el, true) {
                    return Ok(text);
                }
            }
            if GetAncestor(WindowFromPoint(point), GA_ROOT) == active {
                let p = windows::Win32::Foundation::POINT {
                    x: point.x,
                    y: point.y,
                };
                if let Ok(el) = ui.ElementFromPoint(p) {
                    if let Some(text) = selection_in_tree(&ui, active, el, false) {
                        return Ok(text);
                    }
                }
            }
        }
        Ok(String::new())
    }
}

pub struct Crop {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u8>,
    pub stroke: Stroke,
}

pub struct Capture {
    normal: Crop,
    wide: Option<(Crop, crate::display_text::Ink)>,
}
impl Capture {
    pub fn recognize(self, source: Option<usize>) -> Result<String, &'static str> {
        if let Some((wide, ink)) = self.wide {
            if let Some(text) = crate::display_text::read(&wide, ink, source) {
                return Ok(text);
            }
        }
        recognize(self.normal, source)
    }
}

pub unsafe fn capture(path: &[POINT]) -> Result<Capture, &'static str> {
    let start = *path.first().ok_or("Select a word.")?;
    let mut min = start;
    let mut max = start;
    for p in path {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    let click = max.x - min.x < 5 && max.y - min.y < 5;
    let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let right = left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let bottom = top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
    let path = if click { &path[..1] } else { path };
    // Both reads must finish before the overlay opens.
    windows_sys::Win32::Graphics::Dwm::DwmFlush();
    let grab = |dx, dy, zoom| {
        let x = left.max(min.x - dx);
        let y = top.max(min.y - dy);
        region(
            path,
            x,
            y,
            right.min(max.x + dx) - x,
            bottom.min(max.y + dy) - y,
            zoom,
        )
    };
    let normal = grab(180, 42, true)?;
    let wide = if max.y - min.y <= 45 && max.x - min.x <= 2200 {
        crate::display_text::candidate(&normal)
            .and_then(|ink| grab(800, 96, false).ok().map(|image| (image, ink)))
    } else {
        None
    };
    Ok(Capture { normal, wide })
}
unsafe fn region(
    path: &[POINT],
    x: i32,
    y: i32,
    cw: i32,
    ch: i32,
    zoom: bool,
) -> Result<Crop, &'static str> {
    if cw < 2 || ch < 2 {
        return Err("Sweep through the text.");
    }
    let scale = (if zoom && ch < 130 { 3.0_f32 } else { 1.0 })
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
        stroke: Stroke {
            path: path
                .iter()
                .map(|p| {
                    (
                        (p.x - x) as f32 * w as f32 / cw as f32,
                        (p.y - y) as f32 * h as f32 / ch as f32,
                    )
                })
                .collect(),
            radius: 3.0 * scale,
        },
    })
}
fn bitmap(crop: &Crop) -> WinResult<SoftwareBitmap> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(&crop.pixels)?;
    let buf = writer.DetachBuffer()?;
    SoftwareBitmap::CreateCopyFromBuffer(&buf, BitmapPixelFormat::Bgra8, crop.w, crop.h)
}

fn read(engine: &OcrEngine, image: &SoftwareBitmap, stroke: &Stroke) -> WinResult<String> {
    let result = engine.RecognizeAsync(image)?.get()?;
    let mut words = Vec::new();
    for item in result.Lines()? {
        for w in item.Words()? {
            let r = w.BoundingRect()?;
            words.push(Word {
                text: w.Text()?.to_string_lossy(),
                bounds: [r.X, r.Y, r.X + r.Width, r.Y + r.Height],
                confidence: 0.,
            });
        }
    }
    Ok(stroke.select(&words).0)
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
// An uppercase Cyrillic glyph can look like several Latin letters. A
// longer reading alone is a poor tie-breaker for these headlines.
fn confirm_headline(crop: &Crop, readings: &[String; 2]) -> Option<String> {
    if readings.iter().any(|s| !s.chars().any(char::is_alphabetic))
        || !readings.iter().any(|s| {
            s.chars().filter(|c| c.is_uppercase()).count() >= 3
                && !s.chars().any(char::is_lowercase)
        })
    {
        return None;
    }
    let longest = readings
        .iter()
        .map(|s| s.split_whitespace().count())
        .max()?;
    let mut confidence = 85.;
    let mut result = None;
    for (id, text) in readings.iter().enumerate() {
        if text.split_whitespace().count() < longest
            || !text.chars().any(|c| {
                if id == 0 {
                    c.is_ascii_uppercase()
                } else {
                    matches!(c, 'А'..='Я' | 'Ё')
                }
            })
        {
            continue;
        }
        if let Some((alt, score)) = crate::packs::read(crop, id) {
            if score >= confidence && alt == *text {
                confidence = score;
                result = Some(alt);
            }
        }
    }
    result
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
// Light text on a dark screen is easy to merge at UI font sizes. Normalize
// it to dark ink on a light background, retaining anti-aliased edges.
fn normalize(crop: &mut Crop) {
    // Use the same channel rule for contrast estimation and conversion.
    // A saturated link may have almost no red even beside white punctuation.
    let intensity = |p: &[u8]| {
        let [b, g, r] = [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])];
        let peak = b.max(g).max(r);
        let chroma = peak - b.min(g).min(r);
        // Preserve the previous response to translucent mint highlights
        // while fading in the strongest channel for saturated glyphs.
        let base = if g > r + 18 && b > r + 8 {
            r
        } else {
            (r + 2 * g + b) / 4
        };
        // Keep red annotations at their normal luminance.
        if r == peak {
            return base as u8;
        }
        (base + (peak - base) * (chroma - 48).clamp(0, 40) / 40) as u8
    };
    let mut histogram = [0usize; 256];
    for p in crop.pixels.chunks_exact(4) {
        histogram[intensity(p) as usize] += 1;
    }
    let total = crop.pixels.len() / 4;
    if histogram[..85].iter().sum::<usize>() * 2 <= total {
        return;
    }
    let mut count = 0;
    let high = (0..256)
        .rev()
        .find(|i| {
            count += histogram[*i];
            count > total / 250
        })
        .unwrap_or(0);
    if high < 110 {
        return;
    }
    let midpoint = (high as i32 * 2 / 3).clamp(80, 140);
    for px in crop.pixels.chunks_exact_mut(4) {
        let value = (128 + (midpoint - i32::from(intensity(px))) * 4).clamp(0, 255) as u8;
        px[..3].fill(value);
    }
}
pub fn recognize(mut crop: Crop, source: Option<usize>) -> Result<String, &'static str> {
    normalize(&mut crop);
    let image = bitmap(&crop).map_err(|_| "Could not prepare this selection.")?;

    let langs = engines();
    let requested = source.map(|idx| LANG[idx].0.split('-').next().unwrap());
    let missing = |id: usize| !langs.iter().any(|(tag, _)| LANG[id].0.starts_with(tag));
    if let Some(id) = source.filter(|id| missing(*id)) {
        if let Some((text, _)) = crate::packs::read(&crop, id) {
            return if text.is_empty() {
                Err("No words touched. Try sweeping through the middle.")
            } else {
                Ok(text)
            };
        }
    }
    let mut best = String::new();
    let mut readings = [String::new(), String::new()];
    let mut found = false;
    let mut rank = i32::MIN;
    for (code, lang) in &langs {
        if let Some(want) = requested {
            let exact = code == want;
            let similar = matches!(want, "fr" | "de" | "es" | "en") && code == "en"
                || matches!(want, "uk" | "kk") && code == "ru";
            if !exact && !similar {
                continue;
            }
        }
        if let Ok(engine) = OcrEngine::TryCreateFromLanguage(lang) {
            found = true;
            if let Ok(text) = read(&engine, &image, &crop.stroke) {
                let n = score(&text, code);
                if source.is_none() && matches!(code.as_str(), "en" | "ru") {
                    readings[usize::from(code == "ru")] = text.clone();
                }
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
    if readings.contains(&best) {
        if let Some(confirmed) = confirm_headline(&crop, &readings) {
            return Ok(confirmed);
        }
    }
    // Recheck small Latin glyphs with the English model. In particular,
    // compare m with rn without performing a blanket text substitution.
    if (source.is_none() || source == Some(0))
        && best.is_ascii()
        && (best.contains("rn") || best.split_whitespace().count() >= 3)
    {
        if let Some((alt, conf)) = crate::packs::read(&crop, 0) {
            let similar =
                alt.to_lowercase().replace("rn", "m") == best.to_lowercase().replace("rn", "m");
            if conf >= 89. && similar && alt != best && best.contains("rn") && alt.contains('m') {
                best = alt;
            } else if conf >= 92.
                && alt.split_whitespace().count() > best.split_whitespace().count()
            {
                best = alt;
            }
        }
    }
    if source.is_none() {
        best = crate::packs::supplement(&crop, best, missing);
    }
    if !found && best.is_empty() {
        Err("OCR pack missing. Use Alt+T on selected text or install the Windows language pack.")
    } else if best.is_empty() {
        Err("No words touched. Try another stroke or change the language.")
    } else {
        Ok(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colored_ink_and_light_punctuation_survive_together() {
        // BGRA samples for a dark panel, colored links and pale punctuation.
        let mut crop = Crop {
            w: 10,
            h: 1,
            stroke: Stroke::default(),
            pixels: [
                [23, 24, 26, 255].repeat(6),
                vec![
                    255, 156, 51, 255, 60, 232, 55, 255, 242, 95, 24, 255, 217, 217, 217, 255,
                ],
            ]
            .concat(),
        };
        normalize(&mut crop);
        for (i, p) in crop.pixels.chunks_exact(4).enumerate() {
            let shade = if i < 6 { 255 } else { 0 };
            assert_eq!(p, [shade, shade, shade, 255]);
        }
    }
}
