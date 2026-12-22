use super::*;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub struct Settings {
    pub from: Option<usize>,
    pub to: usize,
}
fn path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("SnapLingua")
            .join("languages.txt"),
    )
}
impl Settings {
    pub fn load() -> Self {
        let s = path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        let mut vals = s.split_whitespace();
        let mut next = || {
            let tag = vals.next()?;
            LANG.iter().position(|l| l.0 == tag)
        };
        Self {
            from: next(),
            to: next().unwrap_or(1),
        }
    }
    pub fn save(self) -> std::io::Result<()> {
        let p = path().ok_or_else(|| std::io::Error::other("No local directory"))?;
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(
            p,
            format!(
                "{} {}",
                self.from.map(|i| LANG[i].0).unwrap_or("auto"),
                LANG[self.to].0
            ),
        )
    }
    pub fn pair(self) -> String {
        format!(
            "{}   →   {}",
            self.from.map(|i| LANG[i].0).unwrap_or("auto"),
            LANG[self.to].0
        )
        .to_uppercase()
    }
}

pub unsafe fn notify(hwnd: HWND, icon: HICON, op: u32, info: &str) -> bool {
    let mut d: NOTIFYICONDATAW = zeroed();
    d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d.hIcon = icon;
    d.uCallbackMessage = TRAY;
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    fn put(dst: &mut [u16], src: &str) {
        for (a, b) in dst.iter_mut().zip(src.encode_utf16()) {
            *a = b
        }
    }
    put(&mut d.szTip, "SnapLingua  •  Alt+Q to translate");
    if !info.is_empty() {
        d.uFlags |= NIF_INFO;
        d.dwInfoFlags = NIIF_INFO;
        put(&mut d.szInfoTitle, "SnapLingua");
        put(&mut d.szInfo, info);
    }
    Shell_NotifyIconW(op, &d) != 0
}
unsafe fn item(menu: HMENU, id: usize, label: &str, flags: u32) {
    AppendMenuW(menu, flags, id, wide(label).as_ptr());
}
unsafe fn languages(parent: HMENU, title: &str, base: usize, selected: Option<usize>) {
    let sub = CreatePopupMenu();
    let check = |v| if selected == v { MF_CHECKED } else { 0 };
    if base == 100 {
        item(sub, 99, "Detect automatically", check(None));
        item(sub, 0, "", MF_SEPARATOR);
    }
    for (i, (code, name)) in LANG.iter().enumerate() {
        item(
            sub,
            base + i,
            &format!("{name}     {}", code.to_uppercase()),
            check(Some(i)),
        );
    }
    let label = selected.map(|i| LANG[i].1).unwrap_or("Auto");
    item(
        parent,
        sub as usize,
        &format!("{title}     {label}"),
        MF_POPUP,
    );
}
pub unsafe fn menu(hwnd: HWND, s: Settings) -> usize {
    let m = CreatePopupMenu();
    item(m, 1, "Translate screen\tAlt+Q", 0);
    item(m, 2, "Copy from screen\tAlt+C", 0);
    item(m, 4, "Translate clipboard", 0);
    item(m, 0, "Translate selection\tAlt+T", MF_GRAYED);
    item(m, 0, "", MF_SEPARATOR);
    languages(m, "From", 100, s.from);
    languages(m, "Translate to", 200, Some(s.to));
    item(m, 5, "Clear translation cache", 0);
    item(m, 0, "", MF_SEPARATOR);
    item(m, 0, "Online translation via MyMemory", MF_GRAYED);
    item(m, 6, "Help and privacy", 0);
    item(m, 7, "Exit SnapLingua", 0);
    let p = cursor();
    SetForegroundWindow(hwnd);
    let id = TrackPopupMenu(
        m,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
        p.x,
        p.y,
        0,
        hwnd,
        null(),
    ) as usize;
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(m);
    id
}
pub unsafe fn help(hwnd: HWND) {
    MessageBoxW(hwnd,wide("Alt+Q   Click a word or drag around text to translate.\nAlt+C   Capture and copy locally.\nAlt+T   Translate selected text in accessible apps.\nEsc       Close or cancel.\n\nChoose From and Translate to in the tray menu. Click the language pair on a result to change the target. For pictures, recognition depends on installed Windows OCR packs. If the text is selectable, Alt+T works without OCR.\n\nTranslation sends text to MyMemory over HTTPS (500 UTF-8 bytes per request). Avoid sensitive text. Screenshots stay on this PC. Up to 96 recent translations are cached in RAM for reuse for 15 minutes. You can clear them from the tray.").as_ptr(),wide("SnapLingua  •  Help and privacy").as_ptr(),MB_OK|MB_ICONINFORMATION);
}
