#![windows_subsystem = "windows"]
mod ocr;
#[cfg(test)]
mod tests;
mod translate;
mod tray;
mod view;
use std::{
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};
use translate::{Translation, LANG};
use tray::Settings;
use view::{Card, Scene};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        DataExchange::*, LibraryLoader::GetModuleHandleW, Memory::*, Threading::CreateMutexW,
    },
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

const TRAY: u32 = WM_APP + 1;
const MENU: u32 = WM_APP + 2;
const DONE: u32 = WM_APP + 3;
const BLUR: u32 = WM_APP + 4;
const QUIT: u32 = WM_APP + 5;
const UNICODE: u32 = 13;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
unsafe fn cursor() -> POINT {
    let mut p = zeroed();
    GetCursorPos(&mut p);
    p
}
unsafe fn redraw(hwnd: HWND) {
    InvalidateRect(hwnd, null(), 0);
    UpdateWindow(hwnd);
}
unsafe fn clipboard() -> Option<String> {
    if OpenClipboard(null_mut()) == 0 {
        return None;
    }
    let data = GetClipboardData(UNICODE);
    let mut result = None;
    if !data.is_null() {
        let len = (GlobalSize(data) / 2).min(501);
        let p = GlobalLock(data) as *const u16;
        if !p.is_null() {
            let wide = std::slice::from_raw_parts(p, len);
            let end = wide.iter().position(|c| *c == 0).unwrap_or(len);
            result = Some(String::from_utf16_lossy(&wide[..end]).trim().to_owned());
            GlobalUnlock(data);
        }
    }
    CloseClipboard();
    result
}
unsafe fn copy(hwnd: HWND, s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let w = wide(s);
    let data = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
    if data.is_null() {
        return false;
    }
    let p = GlobalLock(data) as *mut u16;
    if p.is_null() {
        GlobalFree(data);
        return false;
    }
    p.copy_from_nonoverlapping(w.as_ptr(), w.len());
    GlobalUnlock(data);
    let ok = if OpenClipboard(hwnd) != 0 {
        let ok = EmptyClipboard() != 0 && !SetClipboardData(UNICODE, data).is_null();
        CloseClipboard();
        ok
    } else {
        false
    };
    if !ok {
        GlobalFree(data);
    }
    ok
}
unsafe extern "system" fn procedure(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => view::paint(h),
        WM_ERASEBKGND => return 1,
        WM_CLOSE => {
            PostMessageW(h, QUIT, 0, 0);
        }
        WM_ACTIVATE if w & 0xffff == 0 => {
            PostMessageW(h, BLUR, 0, 0);
        }
        WM_SETCURSOR => {
            let id = if !view::showing() {
                IDC_CROSS
            } else {
                let mut p = cursor();
                ScreenToClient(h, &mut p);
                let y = p.y as f32 / view::scale();
                if y >= 185. || (y < 44. && p.x as f32 > 128. * view::scale()) {
                    IDC_HAND
                } else {
                    IDC_ARROW
                }
            };
            SetCursor(LoadCursorW(null_mut(), id));
            return 1;
        }
        TRAY => {
            if matches!(l as u32, WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU) {
                PostMessageW(h, MENU, 0, 0);
            }
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

enum Event {
    Read(Result<String, &'static str>),
    Translated(Result<Translation, &'static str>),
}
struct App {
    h: HWND,
    icon: HICON,
    settings: Settings,
    selecting: bool,
    copy_only: bool,
    anchor: Option<POINT>,
    position: POINT,
    request: usize,
    start: Instant,
    active: Arc<AtomicUsize>,
    tx: mpsc::Sender<(usize, Event)>,
    rx: mpsc::Receiver<(usize, Event)>,
}
impl App {
    unsafe fn hide(&mut self) {
        self.request = self.request.wrapping_add(1);
        self.anchor = None;
        ReleaseCapture();
        KillTimer(self.h, 1);
        ShowWindow(self.h, SW_HIDE);
        if self.selecting {
            // Release the large surface when the user cancels a selection.
            SetWindowPos(
                self.h,
                null_mut(),
                0,
                0,
                1,
                1,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOMOVE,
            );
        }
        self.selecting = false;
        view::scene(Scene::None);
    }
    unsafe fn select(&mut self, copy_only: bool) {
        self.hide();
        self.selecting = true;
        self.copy_only = copy_only;
        view::scene(Scene::Select(None));
        SetWindowRgn(self.h, null_mut(), 0);
        SetLayeredWindowAttributes(self.h, 0xffffff, 68, LWA_ALPHA | LWA_COLORKEY);
        SetWindowPos(
            self.h,
            HWND_TOPMOST,
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
            SWP_SHOWWINDOW,
        );
        SetForegroundWindow(self.h);
        SetFocus(self.h);
        redraw(self.h);
        SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
    }
    unsafe fn show(&self, msg: &str) {
        let p = self.position;
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let r = info.rcWork;
        let mut dpi = 96;
        let mut dy = 96;
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        let scale = (dpi as f32 / 96.)
            .min((r.right - r.left - 10) as f32 / view::W as f32)
            .max(0.5);
        let w = (view::W as f32 * scale).round() as i32;
        let h = (view::H as f32 * scale).round() as i32;
        let x = (p.x + 12).min(r.right - w - 5).max(r.left + 5);
        let y = if p.y + 20 + h < r.bottom {
            p.y + 14
        } else {
            (p.y - h - 16).max(r.top + 5)
        };
        view::scene(Scene::Result(Card {
            title: if self.copy_only {
                "LOCAL".into()
            } else {
                self.settings.pair() + "   ▾"
            },
            output: msg.into(),
            scale,
            local: self.copy_only,
            ..Default::default()
        }));
        SetLayeredWindowAttributes(self.h, 0, 240, LWA_ALPHA);
        let arc = (28. * scale) as i32;
        SetWindowRgn(self.h, CreateRoundRectRgn(0, 0, w + 1, h + 1, arc, arc), 0);
        SetWindowPos(self.h, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
        SetForegroundWindow(self.h);
        SetFocus(self.h);
        redraw(self.h);
    }
    unsafe fn error(&self, msg: &str) {
        if !view::showing() {
            self.show("")
        }
        view::update(|c| {
            c.output = msg.into();
            c.error = true;
            c.ready = false;
            c.status = "Esc to dismiss".into()
        });
        redraw(self.h);
    }
    unsafe fn work(&self, f: impl FnOnce(Settings) -> Event + Send + 'static) {
        if self.active.fetch_add(1, Ordering::Relaxed) >= 3 {
            self.active.fetch_sub(1, Ordering::Relaxed);
            self.error("Still busy. Please try again in a moment.");
            return;
        }
        let (tx, id, h, settings, active) = (
            self.tx.clone(),
            self.request,
            self.h as usize,
            self.settings,
            self.active.clone(),
        );
        std::thread::spawn(move || {
            let event = f(settings);
            active.fetch_sub(1, Ordering::Relaxed);
            if tx.send((id, event)).is_ok() {
                PostMessageW(h as HWND, DONE, 0, 0);
            }
        });
    }
    unsafe fn capture(&mut self) {
        let Some(start) = self.anchor.take() else {
            return;
        };
        self.start = Instant::now();
        self.position = cursor();
        self.hide();
        let crop = ocr::capture(start, self.position);
        self.show("Reading text…");
        match crop {
            Ok(crop) => self.work(move |s| {
                let _ap = ocr::Apartment::open();
                Event::Read(ocr::recognize(crop, s.from))
            }),
            Err(e) => self.error(e),
        }
    }
    unsafe fn event(&mut self, ev: Event) {
        match ev {
            Event::Read(Ok(text)) if !text.is_empty() => {
                if !view::showing() {
                    self.show("")
                }
                view::update(|c| {
                    c.original = text.clone();
                    c.output = "Translating…".into();
                    c.status = "MyMemory".into()
                });
                if self.copy_only {
                    if copy(self.h, &text) {
                        view::update(|c| {
                            c.output = "Copied".into();
                            c.status = "Saved to clipboard".into()
                        });
                        SetTimer(self.h, 1, 950, None);
                    } else {
                        self.error("Clipboard is busy. Try Copy original.")
                    }
                } else {
                    self.work(move |s| {
                        Event::Translated(translate::translate(&text, s.from, s.to))
                    });
                }
            }
            Event::Read(Ok(_)) => {
                self.error("No selection found. Try Alt+Q or translate from the clipboard.")
            }
            Event::Read(Err(e)) | Event::Translated(Err(e)) => self.error(e),
            Event::Translated(Ok(t)) => {
                view::update(|c| {
                    c.title =
                        format!("{}   →   {}   ▾", t.from, LANG[self.settings.to].0).to_uppercase();
                    c.output = t.text;
                    c.ready = true;
                    c.status = format!(
                        "{}   ·   {} ms",
                        if t.cached { "Cached" } else { "MyMemory" },
                        self.start.elapsed().as_millis()
                    );
                });
            }
        }
        redraw(self.h);
    }
    unsafe fn command(&mut self, id: usize) {
        match id {
            1 | 2 => self.select(id == 2),
            3 | 4 => {
                self.hide();
                self.start = Instant::now();
                self.copy_only = false;
                self.position = cursor();
                if id == 3 {
                    self.work(|_| {
                        let _ap = ocr::Apartment::open();
                        Event::Read(ocr::selected().map_err(|_| {
                            "Selection inaccessible. Try Alt+Q or translate from the clipboard."
                        }))
                    });
                } else {
                    self.event(Event::Read(clipboard().ok_or("Clipboard has no text.")))
                }
            }
            5 => translate::clear(),
            6 => tray::help(self.h),
            7 => PostQuitMessage(0),
            99..=109 | 200..=209 => {
                if id >= 200 {
                    self.settings.to = id - 200
                } else {
                    self.settings.from = id.checked_sub(100)
                }
                if self.settings.save().is_err() {
                    tray::notify(
                        self.h,
                        self.icon,
                        NIM_MODIFY,
                        "Could not save your language preferences.",
                    );
                }
            }
            _ => {}
        }
    }
    unsafe fn copy_result(&self, translated: bool) {
        let s = view::copy_text(translated);
        if !s.is_empty() {
            let ok = copy(self.h, &s);
            view::update(|c| {
                c.status = if ok {
                    "Copied to clipboard"
                } else {
                    "Clipboard is busy"
                }
                .into()
            });
            redraw(self.h);
        }
    }
    unsafe fn action(&mut self, l: LPARAM) {
        let x = (l as i16 as f32 / view::scale()) as i32;
        let y = ((l >> 16) as i16 as f32 / view::scale()) as i32;
        if y < 43 && x >= 340 {
            self.hide();
            return;
        }
        if y < 43 && x > 125 && !self.copy_only {
            let m = CreatePopupMenu();
            for (i, (_, name)) in LANG.iter().enumerate() {
                AppendMenuW(
                    m,
                    if self.settings.to == i { MF_CHECKED } else { 0 },
                    200 + i,
                    wide(name).as_ptr(),
                );
            }
            let p = cursor();
            let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, self.h, null())
                as usize;
            DestroyMenu(m);
            if id != 0 {
                self.command(id);
                let text = view::copy_text(false);
                if !text.is_empty() {
                    self.request += 1;
                    self.start = Instant::now();
                    self.show("");
                    self.event(Event::Read(Ok(text)));
                }
            }
        } else if (185..=223).contains(&y) && (18..377).contains(&x) {
            if x >= 182 && self.copy_only {
                self.hide()
            } else {
                self.copy_result(x >= 182)
            }
        }
    }
    unsafe fn run(&mut self) {
        let restart = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                WM_HOTKEY => self.command(msg.wParam),
                WM_KEYDOWN | WM_SYSKEYDOWN if msg.wParam == VK_ESCAPE as usize => self.hide(),
                WM_RBUTTONDOWN => self.hide(),
                WM_TIMER if msg.wParam == 1 && self.copy_only && view::showing() => self.hide(),
                WM_MOUSEWHEEL if view::showing() => {
                    let delta = (msg.wParam >> 16) as i16;
                    view::update(|c| {
                        c.scroll =
                            (c.scroll - if delta > 0 { 36 } else { -36 }).clamp(0, c.max_scroll)
                    });
                    redraw(self.h);
                }
                WM_KEYDOWN if msg.wParam == VK_C as usize && GetKeyState(VK_CONTROL as i32) < 0 => {
                    self.copy_result(!self.copy_only && GetKeyState(VK_SHIFT as i32) >= 0);
                }
                WM_LBUTTONDOWN if self.selecting => {
                    self.anchor = Some(cursor());
                    SetCapture(self.h);
                }
                WM_MOUSEMOVE if self.selecting && self.anchor.is_some() => {
                    let mut a = self.anchor.unwrap();
                    let mut b = cursor();
                    ScreenToClient(self.h, &mut a);
                    ScreenToClient(self.h, &mut b);
                    let rect = RECT {
                        left: a.x.min(b.x),
                        right: a.x.max(b.x),
                        top: a.y.min(b.y),
                        bottom: a.y.max(b.y),
                    };
                    view::scene(Scene::Select(Some(rect)));
                    InvalidateRect(self.h, null(), 0);
                }
                WM_LBUTTONUP if self.selecting => self.capture(),
                WM_LBUTTONUP if view::showing() => self.action(msg.lParam),
                BLUR if GetForegroundWindow() != self.h && IsWindowVisible(self.h) != 0 => {
                    self.hide()
                }
                MENU => {
                    self.hide();
                    let id = tray::menu(self.h, self.settings);
                    self.command(id);
                }
                DONE => {
                    while let Ok((id, event)) = self.rx.try_recv() {
                        if id == self.request {
                            self.event(event)
                        }
                    }
                }
                QUIT => break,
                m if m == restart => {
                    tray::notify(self.h, self.icon, NIM_ADD, "");
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = wide("SnapLingua");
        let lock = CreateMutexW(null(), 0, wide("Local\\SnapLingua.Tray").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let hwnd = FindWindowW(name.as_ptr(), name.as_ptr());
            if !hwnd.is_null() {
                PostMessageW(hwnd, MENU, 0, 0);
            }
            return;
        }
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&class);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            name.as_ptr(),
            name.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return;
        }
        let icon = view::icon();
        let mut unavailable = Vec::new();
        for (i, key) in ['Q', 'C', 'T'].iter().enumerate() {
            if RegisterHotKey(h, i as i32 + 1, MOD_ALT | MOD_NOREPEAT, *key as u32) == 0 {
                unavailable.push(format!("Alt+{key}"))
            }
        }
        let info = if unavailable.is_empty() {
            "Alt+Q to translate, Alt+C to copy. Translation sends text to MyMemory. Click the tray icon for settings.".into()
        } else {
            format!(
                "Shortcut unavailable: {}. Click the tray icon for options.",
                unavailable.join(", ")
            )
        };
        if !tray::notify(h, icon, NIM_ADD, &info) {
            MessageBoxW(
                h,
                wide("Could not add the tray icon. Please restart SnapLingua.").as_ptr(),
                name.as_ptr(),
                MB_OK,
            );
            return;
        }
        let (tx, rx) = mpsc::channel();
        App {
            h,
            icon,
            settings: Settings::load(),
            selecting: false,
            copy_only: false,
            anchor: None,
            position: zeroed(),
            start: Instant::now(),
            request: 0,
            active: Arc::new(AtomicUsize::new(0)),
            tx,
            rx,
        }
        .run();
        tray::notify(h, icon, NIM_DELETE, "");
        for i in 1..=3 {
            UnregisterHotKey(h, i);
        }
        DestroyIcon(icon);
        DestroyWindow(h);
        CloseHandle(lock);
    }
}
