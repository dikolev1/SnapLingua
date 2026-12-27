use super::*;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub struct Settings {
    pub from: Option<usize>,
    pub to: usize,
    pub second: usize,
    pub updates: bool,
    pub target: Target,
    pub theme: Theme,
}
#[cfg(test)]
pub(crate) fn path() -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!(
        "SnapLingua-settings-{}-{:?}.txt",
        std::process::id(),
        std::thread::current().id()
    )))
}
#[cfg(not(test))]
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
        Self::parse(&s)
    }
    pub fn parse(s: &str) -> Self {
        let mut vals = s.split_whitespace();
        let mut next = || {
            let tag = vals.next()?;
            LANG.iter().position(|l| l.0 == tag)
        };
        let from = next();
        let to = next().unwrap_or(1);
        let second = next()
            .filter(|i| *i != to)
            .unwrap_or(if to == 0 { 1 } else { 0 });
        Self {
            from,
            to,
            second,
            updates: vals.next() != Some("manual"),
            target: Target::parse(vals.next().unwrap_or_default()),
            theme: vals
                .next()
                .and_then(|value| {
                    Theme::ALL
                        .into_iter()
                        .find(|t| t.name().eq_ignore_ascii_case(value))
                })
                .unwrap_or_default(),
        }
    }
    pub fn choose(&mut self, id: usize) {
        match id {
            99..=109 => self.from = id.checked_sub(100),
            200..=209 => {
                let new = id - 200;
                if new == self.second {
                    self.second = self.to;
                }
                self.to = new;
            }
            300..=309 => {
                let new = id - 300;
                if new == self.to {
                    self.to = self.second;
                }
                self.second = new;
            }
            _ => {}
        }
    }
    pub fn serialize(self) -> String {
        format!(
            "{} {} {} {} {} {}",
            self.from.map(|i| LANG[i].0).unwrap_or("auto"),
            LANG[self.to].0,
            LANG[self.second].0,
            if self.updates { "auto" } else { "manual" },
            self.target.name(),
            self.theme.name()
        )
    }
    pub fn save(self) -> std::io::Result<()> {
        let p = path().ok_or_else(|| std::io::Error::other("No local directory"))?;
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(p, self.serialize())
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
pub unsafe fn languages(base: usize, selected: Option<usize>) -> HMENU {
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
    sub
}
const FIRST_TARGET: usize = 400;
pub fn target_for_id(id: usize) -> Option<Target> {
    Target::ALL.get(id.checked_sub(FIRST_TARGET)?).copied()
}

pub unsafe fn menu(hwnd: HWND, s: Settings) -> usize {
    let m = CreatePopupMenu();
    item(m, 1, "Translate screen\tAlt+Q", 0);
    item(m, 2, "Copy from screen\tAlt+C", 0);
    item(
        m,
        SEARCH_SCREEN,
        &format!("Search with {}\tAlt+G", s.target.name()),
        0,
    );
    item(m, TYPE_SEARCH, "Quick search\tAlt+S", 0);
    item(m, 4, "Translate clipboard", 0);
    item(m, 8, "Type to translate\tAlt+T", 0);
    item(m, 0, "", MF_SEPARATOR);
    item(m, preferences::OPEN, "Settings…", 0);
    item(m, 7, "Exit SnapLingua", 0);
    popup(hwnd, m)
}
unsafe fn popup(hwnd: HWND, m: HMENU) -> usize {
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
    MessageBoxW(hwnd,wide("Alt+Q   Click a word or sweep across words to translate.\nAlt+C   Sweep to copy locally.\nAlt+T   Translate the active selection or open the editor.\nAlt+S   Type a search or prompt. Tab switches destinations. Enter searches.\nAlt+G   Search highlighted text or sweep across words. In a card, highlight a phrase or search the original.\nHold Alt+G for 0.9 seconds. Move toward a service on the wheel, then release to save your choice without searching. Esc cancels.\n\nType in either field. Both detect the language. Your primary language translates into your second language. Other input translates into your primary language. Choose both in Settings. Click a language label to override this card. Enter translates immediately.\n\nCtrl+C   Copy translation and close.\nCtrl+C+C   Hold Ctrl and tap C twice for the original.\nEsc   Dismiss.\n\nUpdates come from GitHub. When automatic updates are on, SnapLingua checks at startup and daily. It restarts after the overlay closes.\n\nSearch opens the chosen service in your browser with the selected text. AI sites may submit it immediately. Translation sends text to MyMemory after a typing pause (500 UTF-8 bytes per request). Avoid confidential text. Images stay local. You can clear the memory cache in Settings.").as_ptr(),wide("SnapLingua  •  Help and privacy").as_ptr(),MB_OK|MB_ICONINFORMATION);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn theme_persistence() {
        let mut s = Settings::parse("ko fr de manual Claude");
        assert_eq!(s.theme, Theme::Default);
        for t in Theme::ALL {
            s.theme = t;
            s.save().unwrap();
            let stored = Settings::load();
            assert_eq!(
                (
                    stored.theme,
                    stored.target,
                    stored.from,
                    stored.to,
                    stored.second,
                    stored.updates
                ),
                (t, Target::Claude, Some(9), 6, 7, false)
            );
        }
        std::fs::remove_file(path().unwrap()).unwrap();
        assert_eq!(
            Settings::parse("ko fr de manual Google future").theme,
            Theme::Default
        );
    }
    #[test]
    fn targets_and_preferences() {
        assert_eq!(Settings::parse("auto ru en auto").target, Target::Google);
        assert_eq!(
            Settings::parse("auto ru en manual unknown").target,
            Target::Google
        );
        assert_eq!(target_for_id(0), None);
        assert_eq!(target_for_id(FIRST_TARGET + 4), None);
        for target in Target::ALL {
            let mut settings = Settings::parse("ko fr de manual");
            settings.target = target;
            settings.save().unwrap();
            let restored = Settings::load();
            assert_eq!(restored.target, target);
            assert_eq!(
                (
                    restored.from,
                    restored.to,
                    restored.second,
                    restored.updates
                ),
                (Some(9), 6, 7, false)
            );
            let index = Target::ALL.iter().position(|v| *v == target).unwrap();
            assert_eq!(target_for_id(FIRST_TARGET + index), Some(target));
        }
        std::fs::remove_file(path().unwrap()).unwrap();
    }
}
