#![windows_subsystem = "windows"]
mod display_text;
mod http;
mod ocr;
mod packs;
mod preferences;
mod search;
mod startup;
mod stroke;
#[cfg(test)]
mod tests;
mod theme;
use theme::Theme;
mod translate;
mod tray;
mod update;
mod view;
mod wheel;
use search::{Intent, Press, Target};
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
const EDITED: u32 = WM_APP + 6;
const FADE: usize = 1;
const TYPING: usize = 2;
const CHORD: usize = 3;
const COPY_RETRY: usize = 4;
const UPDATE_CHECK: usize = 5;
const UPDATE_POLL: usize = 6;
const DAY_MS: u32 = 24 * 60 * 60 * 1000;
const UNICODE: u32 = 13;
const SEARCH: usize = 11;
const SEARCH_TIMER: usize = 7;
const SEARCH_SCREEN: usize = 12;
const TYPE_SEARCH: usize = 20;
const HOTKEYS: [(usize, char); 5] = [
    (TYPE_SEARCH, 'S'),
    (1, 'Q'),
    (2, 'C'),
    (3, 'T'),
    (SEARCH, 'G'),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Translate,
    Copy,
    Search,
    TypedSearch,
}

#[cfg(not(test))]
fn open_search(url: &str) -> bool {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let result = ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
        if com.is_ok() {
            CoUninitialize();
        }
        result as isize > 32
    }
}

#[cfg(test)]
thread_local! {static TEST_SEARCH:std::cell::RefCell<Vec<String>>=const{std::cell::RefCell::new(Vec::new())};}
#[cfg(test)]
fn open_search(url: &str) -> bool {
    TEST_SEARCH.with(|v| v.borrow_mut().push(url.to_owned()));
    true
}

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
#[cfg(test)]
thread_local! {static TEST_COPY:std::cell::RefCell<String>=std::cell::RefCell::new(String::new());}
unsafe fn copy(hwnd: HWND, s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let w = wide(&s.replace("\r\n", "\n").replace('\n', "\r\n"));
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
    if OpenClipboard(hwnd) == 0 {
        GlobalFree(data);
        return false;
    }
    let sent = publish(data);
    CloseClipboard();
    if !sent {
        GlobalFree(data);
    }
    sent
}
#[cfg(not(test))]
unsafe fn publish(data: HGLOBAL) -> bool {
    // Ownership passes to Windows only on successful publication.
    EmptyClipboard() != 0 && !SetClipboardData(UNICODE, data).is_null()
}
#[cfg(test)]
unsafe fn publish(data: HGLOBAL) -> bool {
    // Exercise the real allocation, UTF-16 payload and clipboard lock.
    // Never replace the interactive clipboard during tests.
    let ptr = GlobalLock(data) as *const u16;
    if ptr.is_null() {
        return false;
    }
    let units = std::slice::from_raw_parts(ptr, GlobalSize(data) / 2);
    let end = units.iter().position(|c| *c == 0).unwrap();
    TEST_COPY.with(|v| *v.borrow_mut() = String::from_utf16_lossy(&units[..end]));
    GlobalUnlock(data);
    GlobalFree(data);
    true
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
        WM_CTLCOLOREDIT => {
            let dc = w as HDC;
            SetTextColor(dc, theme::colors().text);
            SetBkColor(dc, theme::colors().panel);
            SetDCBrushColor(dc, theme::colors().panel);
            return GetStockObject(DC_BRUSH) as LRESULT;
        }
        WM_COMMAND
            if (w >> 16) as u32 == EN_CHANGE
                && !view::setting()
                && (100..=101).contains(&(w & 0xffff)) =>
        {
            PostMessageW(h, EDITED, (w & 0xffff) - 100, l);
        }
        WM_SETCURSOR if w == h as usize => {
            let id = if !view::showing() {
                IDC_CROSS
            } else {
                let mut p = cursor();
                ScreenToClient(h, &mut p);
                let y = p.y as f32 / view::scale();
                let x = p.x as f32 / view::scale();
                let clickable = if view::typing_search() {
                    (314. ..404.).contains(&x) && (42. ..88.).contains(&y)
                } else {
                    y >= 284. || (39. ..=70.).contains(&y) || (147. ..=178.).contains(&y)
                };
                if clickable || (y < 36. && x > 366.) {
                    IDC_HAND
                } else {
                    IDC_ARROW
                }
            };
            SetCursor(LoadCursorW(null_mut(), id));
            return 1;
        }
        TRAY => {
            if l as u32 == WM_LBUTTONUP {
                PostMessageW(h, MENU, preferences::OPEN, 0);
            } else if matches!(l as u32, WM_RBUTTONUP | WM_CONTEXTMENU) {
                PostMessageW(h, MENU, 0, 0);
            }
        }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}

enum Event {
    Cancelled,
    Selection(String),
    SearchText(String),
    Read(Result<String, &'static str>),
    Translated(Result<(Translation, usize), &'static str>),
}
#[derive(Default)]
struct Editor {
    font: HFONT,
    input: usize,
    detected: Option<usize>,
    source: Option<usize>,
    target: Option<usize>,
    resolved: Option<usize>,
    has_input: bool,
    first: Option<Instant>,
    copy_when_ready: bool,
    busy: bool,
    retry: Option<(String, Instant, bool)>,
    notice: Option<Notice>,
}
unsafe fn monitor_layout(p: POINT) -> (RECT, f32) {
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
    (r, scale)
}

struct Notice {
    start: Instant,
    duration: f32,
    x: i32,
    y: i32,
    rise: f32,
    style: isize,
}

struct App {
    h: HWND,
    icon: HICON,
    settings: Settings,
    selecting: bool,
    action: Action,
    press: Option<Press>,
    path: Vec<POINT>,
    editor: Editor,
    position: POINT,
    request: usize,
    start: Instant,
    active: Arc<AtomicUsize>,
    tx: mpsc::Sender<(usize, Event)>,
    rx: mpsc::Receiver<(usize, Event)>,
}
impl App {
    unsafe fn cancel_press(&mut self) {
        KillTimer(self.h, SEARCH_TIMER);
        self.press = None;
    }
    unsafe fn hide(&mut self) {
        self.cancel_press();
        self.request = self.request.wrapping_add(1);
        self.path.clear();
        KillTimer(self.h, TYPING);
        KillTimer(self.h, CHORD);
        view::destroy_editors(self.h, self.editor.font);
        ReleaseCapture();
        KillTimer(self.h, FADE);
        KillTimer(self.h, COPY_RETRY);
        ShowWindow(self.h, SW_HIDE);
        if let Some(notice) = &self.editor.notice {
            SetWindowLongPtrW(self.h, GWL_EXSTYLE, notice.style);
        }
        self.editor = Editor::default();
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
    unsafe fn select(&mut self, action: Action) {
        self.hide();
        self.selecting = true;
        self.action = action;
        view::scene(Scene::Select(Vec::new()));
        SetWindowRgn(self.h, null_mut(), 0);
        SetLayeredWindowAttributes(self.h, 0, 90, LWA_ALPHA);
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
    unsafe fn notice(&mut self, text: &'static str, error: bool) {
        let p = cursor();
        let (r, scale) = monitor_layout(p);
        let px = |n: f32| (scale * n).round() as i32;
        let w = px(if error { 162. } else { 80. });
        let h = px(32.);
        let x = (p.x - w / 2).min(r.right - w - 4).max(r.left + 4);
        let rise = px(23.);
        let above = p.y - h - px(14.);
        let y = if above - rise >= r.top + 4 {
            above
        } else {
            p.y + px(24.) + rise
        };
        let style = GetWindowLongPtrW(self.h, GWL_EXSTYLE);
        SetWindowLongPtrW(
            self.h,
            GWL_EXSTYLE,
            style | (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) as isize,
        );
        self.editor.notice = Some(Notice {
            start: Instant::now(),
            duration: if error { 1.5 } else { 0.9 },
            x,
            y,
            rise: rise as f32,
            style,
        });
        view::scene(Scene::Notice { text, error, scale });
        SetWindowRgn(self.h, CreateRoundRectRgn(0, 0, w + 1, h + 1, h, h), 0);
        SetLayeredWindowAttributes(self.h, 0, 250, LWA_ALPHA);
        SetWindowPos(
            self.h,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
        redraw(self.h);
        if SetTimer(self.h, FADE, 16, None) == 0 {
            self.hide();
        }
    }
    unsafe fn animate_notice(&mut self) {
        let Some(n) = &self.editor.notice else { return };
        let t = n.start.elapsed().as_secs_f32() / n.duration;
        if t >= 1. {
            self.hide();
            return;
        }
        let y = n.y - (n.rise * t * (2. - t)).round() as i32;
        let alpha = (250. * ((1. - t) / 0.4).min(1.)) as u8;
        SetWindowPos(
            self.h,
            null_mut(),
            n.x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
        );
        SetLayeredWindowAttributes(self.h, 0, alpha, LWA_ALPHA);
    }
    unsafe fn show(&mut self, msg: &str) {
        let p = self.position;
        let (r, scale) = monitor_layout(p);
        let w = (view::W as f32 * scale).round() as i32;
        let typed = self.action == Action::TypedSearch;
        let height = if typed { view::SEARCH_H } else { view::H };
        let h = (height as f32 * scale).round() as i32;
        let x = (p.x + 12).min(r.right - w - 5).max(r.left + 5);
        let y = if p.y + 20 + h < r.bottom {
            p.y + 14
        } else {
            (p.y - h - 16).max(r.top + 5)
        };
        let (x, y) = if typed {
            (
                (r.left + r.right - w) / 2,
                r.top + (r.bottom - r.top - h) / 3,
            )
        } else {
            (x, y)
        };
        view::scene(Scene::Result(Card {
            destination: typed.then_some(self.settings.target),
            status: msg.into(),
            scale,
            ..Default::default()
        }));
        self.labels();
        SetLayeredWindowAttributes(self.h, 0, 240, LWA_ALPHA);
        let arc = (28. * scale) as i32;
        SetWindowRgn(self.h, CreateRoundRectRgn(0, 0, w + 1, h + 1, arc, arc), 0);
        self.editor.font = view::editors(self.h, scale);
        SetWindowPos(self.h, HWND_TOPMOST, x, y, w, h, SWP_SHOWWINDOW);
        SetForegroundWindow(self.h);
        SetFocus(self.h);
        redraw(self.h);
    }
    fn labels(&self) {
        let e = &self.editor;
        let name = |id: usize| format!("{}   ▾", LANG[id].1);
        let mut labels = [name(self.settings.second), name(self.settings.to)];
        if e.has_input {
            labels[e.input] = if let Some(id) = e.source {
                name(id)
            } else if let Some(id) = e.detected {
                format!("Auto · {}", name(id))
            } else {
                "Detect automatically   ▾".into()
            };
            labels[1 - e.input] = e
                .resolved
                .or(e.target)
                .map(name)
                .unwrap_or("Automatic target   ▾".into());
        }
        view::update(|c| {
            c.labels = labels;
            c.input = e.has_input.then_some(e.input)
        });
    }
    unsafe fn status(&self, s: &str) {
        view::update(|c| {
            c.status = s.into();
            c.error = false;
        });
        redraw(self.h);
    }
    unsafe fn error(&mut self, msg: &str) {
        if view::typing_search() {
            view::update(|c| {
                c.status = msg.into();
                c.error = true;
            });
            redraw(self.h);
            return;
        }
        if self.action != Action::Translate {
            let label = if msg.starts_with("No ") {
                "No text found"
            } else if msg.starts_with("OCR pack") {
                "Missing OCR pack"
            } else if self.action == Action::Search {
                "Search failed"
            } else {
                "Copy failed"
            };
            self.notice(label, true);
            return;
        }
        self.editor.busy = false;
        self.editor.copy_when_ready = false;
        if !view::showing() {
            self.show("")
        }
        view::update(|c| {
            c.error = true;
            c.ready = false;
            c.status = msg.into()
        });
        redraw(self.h);
    }
    unsafe fn work(&mut self, f: impl FnOnce(Settings) -> Event + Send + 'static) {
        if self.active.fetch_add(1, Ordering::Relaxed) >= 3 {
            self.active.fetch_sub(1, Ordering::Relaxed);
            self.cancel_press();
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
        if self.path.is_empty() {
            return;
        }
        self.start = Instant::now();
        self.position = *self.path.last().unwrap();
        let path = std::mem::take(&mut self.path);
        self.hide();
        let crop = ocr::capture(&path);
        // Copy and search run independently of focus, without an editor.
        if self.action == Action::Translate {
            self.show("Reading text…");
        }
        match crop {
            Ok(crop) => self.work(move |s| {
                let _ap = ocr::Apartment::open();
                Event::Read(crop.recognize(s.from))
            }),
            Err(e) => self.error(e),
        }
    }
    unsafe fn blank(&mut self) {
        self.editor.input = 1;
        self.show("Type on either side   ·   Enter to translate now");
        SetFocus(view::field(self.h, 1));
    }
    unsafe fn translate(&mut self) {
        KillTimer(self.h, TYPING);
        if !view::showing() {
            return;
        }
        let input = self.editor.input;
        let text = view::value(self.h, input).trim().to_owned();
        if text.is_empty() {
            self.status("Type in either field to translate");
            return;
        }
        self.request += 1;
        self.editor.busy = true;
        self.editor.has_input = true;
        let (from, target) = (self.editor.source, self.editor.target);
        self.labels();
        self.status("Translating…");
        self.work(move |settings| {
            Event::Translated(translate::route(
                &text,
                from,
                target,
                settings.to,
                settings.second,
            ))
        });
    }
    unsafe fn changed(&mut self, i: usize, immediate: bool) {
        self.request += 1;
        self.start = Instant::now();
        if self.editor.input != i || !immediate && !self.editor.has_input {
            self.editor.source = None;
            self.editor.target = None;
        }
        KillTimer(self.h, COPY_RETRY);
        self.editor.retry = None;
        self.editor.input = i;
        self.editor.has_input = !view::value(self.h, i).trim().is_empty();
        self.editor.resolved = None;
        self.editor.busy = false;
        self.editor.copy_when_ready = false;
        KillTimer(self.h, TYPING);
        KillTimer(self.h, CHORD);
        self.editor.first = None;
        self.editor.detected = None;
        view::set(self.h, 1 - i, "");
        view::update(|c| c.ready = false);
        self.labels();
        if view::value(self.h, i).trim().is_empty() {
            self.status("Type on either side   ·   Enter to translate now");
        } else if immediate {
            self.translate();
        } else {
            self.status("Enter to translate now");
            SetTimer(self.h, TYPING, 450, None);
        }
    }
    unsafe fn set_target(&mut self, target: Target) {
        if self.settings.target == target {
            return;
        }
        self.settings.target = target;
        if self.settings.save().is_err() {
            tray::notify(
                self.h,
                self.icon,
                NIM_MODIFY,
                "Could not save the destination. This choice will last until exit.",
            );
        }
    }

    unsafe fn typed_search(&mut self) {
        if !view::typing_search() {
            self.hide();
            self.action = Action::TypedSearch;
            self.position = cursor();
            self.show("");
        }
        SetForegroundWindow(self.h);
        SetFocus(view::field(self.h, 0));
    }
    unsafe fn submit_query(&mut self) {
        self.cancel_press();
        let text = view::value(self.h, 0);
        if text.trim().is_empty() {
            self.status("Type a search or prompt first.");
            SetFocus(view::field(self.h, 0));
        } else {
            self.search(&text);
        }
    }
    unsafe fn switch_destination(&mut self, back: bool) {
        let targets = Target::ALL;
        let index = targets
            .iter()
            .position(|&t| t == self.settings.target)
            .unwrap();
        let delta = if back { targets.len() - 1 } else { 1 };
        self.set_target(targets[(index + delta) % targets.len()]);
        self.refresh_destination();
    }
    unsafe fn refresh_destination(&self) {
        view::update(|c| {
            c.destination = Some(self.settings.target);
            c.status.clear();
            c.error = false;
        });
        redraw(self.h);
        SetFocus(view::field(self.h, 0));
    }

    unsafe fn card_query(&self) -> String {
        ocr::edit_selection(self.h)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| view::value(self.h, self.editor.input))
    }

    unsafe fn start_search(&mut self) {
        if self.press.is_some() {
            return;
        }
        let card = view::showing() && GetForegroundWindow() == self.h;
        let query = if view::typing_search() {
            Some(String::new())
        } else if card {
            Some(self.card_query())
        } else {
            let in_sweep = self.selecting;
            self.hide();
            self.action = Action::Search;
            self.position = cursor();
            in_sweep.then(String::new)
        };
        let window = GetForegroundWindow();
        let read = query.is_none();
        self.press = Some(Press::new(window, query));
        if SetTimer(self.h, SEARCH_TIMER, 16, None) == 0 {
            self.cancel_press();
            self.error("Could not start search.");
            return;
        }
        if read {
            self.read_selection(window, true);
        }
    }

    unsafe fn read_selection(&mut self, window: HWND, search: bool) {
        let active = window as usize;
        let point = self.position;
        self.work(move |_| {
            let _ap = ocr::Apartment::open();
            let text = ocr::selected(active as HWND, point).unwrap_or_default();
            if GetForegroundWindow() as usize != active {
                Event::Cancelled
            } else if search {
                Event::SearchText(text)
            } else {
                Event::Selection(text)
            }
        });
    }

    unsafe fn poll_search(&mut self) {
        let Some(press) = self.press.as_mut() else {
            return;
        };
        if GetForegroundWindow() != press.window || GetAsyncKeyState(VK_ESCAPE as i32) < 0 {
            self.cancel_press();
            return;
        }
        let held = GetAsyncKeyState(VK_MENU as i32) < 0 && GetAsyncKeyState(VK_G as i32) < 0;
        self.update_search(held, cursor());
    }

    unsafe fn update_search(&mut self, held: bool, point: POINT) {
        let Some(press) = self.press.as_mut() else {
            return;
        };
        let Some(intent) = press.poll(press.started.elapsed(), held) else {
            return;
        };
        if intent == Intent::Cancel {
            self.cancel_press();
            return;
        }
        let target = self.settings.target;
        if intent == Intent::Wheel && press.wheel.is_none() {
            press.wheel = wheel::Wheel::open(point, target);
            if press.wheel.is_none() {
                self.cancel_press();
                self.error("Could not open search wheel.");
            }
            return;
        }
        if let Some(wheel) = press.wheel.as_mut() {
            // Sample the release position too, even if the last movement
            // happened between timer ticks.
            if !wheel.point(point) {
                self.cancel_press();
                self.error("Could not display search wheel.");
                return;
            }
            if intent != Intent::Confirm {
                return;
            }
            // Confirming a wheel selection never submits text, even if a
            // selection read completed while the wheel was open.
            let destination = wheel.selected;
            self.cancel_press();
            self.set_target(destination);
            if view::typing_search() {
                self.refresh_destination();
            }
            return;
        }
        let query = press.query.take().unwrap_or_default();
        self.cancel_press();
        if !view::typing_search() {
            self.search_or_select(&query);
        }
    }

    unsafe fn search_or_select(&mut self, query: &str) {
        if query.trim().is_empty() {
            self.select(Action::Search)
        } else {
            self.search(query)
        }
    }

    unsafe fn search(&mut self, text: &str) {
        let message = match self.settings.target.url(text) {
            Ok(url) if open_search(&url) => {
                self.hide();
                return;
            }
            Ok(_) => "Browser unavailable",
            Err(e) => e,
        };
        if view::typing_search() {
            self.error(message);
        } else if view::showing() {
            self.status(message);
        } else {
            self.notice(message, true);
        }
    }

    unsafe fn event(&mut self, ev: Event) {
        let from_selection = matches!(&ev, Event::Selection(_));
        match ev {
            Event::Cancelled => self.hide(),
            Event::SearchText(text) => {
                if let Some(press) = self.press.as_mut() {
                    press.query = Some(text);
                }
            }
            Event::Selection(text) if text.trim().is_empty() => self.blank(),
            Event::Selection(text) | Event::Read(Ok(text)) if !text.is_empty() => {
                if self.action == Action::Search {
                    self.search(&text);
                } else if self.action == Action::Copy {
                    self.deliver(text, Instant::now(), false);
                } else {
                    if !view::showing() {
                        self.show("")
                    }
                    view::set(self.h, 0, &text);
                    if from_selection {
                        SetFocus(view::field(self.h, 1));
                    }
                    self.translate();
                }
            }
            Event::Read(Ok(_)) | Event::Selection(_) => self.error("No text found."),
            Event::Read(Err(e)) | Event::Translated(Err(e)) => self.error(e),
            Event::Translated(Ok((t, to))) => {
                self.editor.busy = false;
                self.editor.detected = translate::language(&t.from);
                self.editor.resolved = Some(to);
                self.labels();
                view::set(self.h, 1 - self.editor.input, &t.text);
                view::update(|c| c.ready = true);
                self.status(&format!(
                    "{}    ·    Ctrl+C translation    ·    Ctrl+C+C original",
                    if t.cached {
                        "Cached".to_string()
                    } else {
                        format!("{} ms", self.start.elapsed().as_millis())
                    }
                ));
                if self.editor.copy_when_ready {
                    self.copy_result(true);
                }
            }
        }
    }
    unsafe fn command(&mut self, id: usize) {
        match id {
            1 => self.select(Action::Translate),
            2 => self.select(Action::Copy),
            TYPE_SEARCH => self.typed_search(),
            SEARCH_SCREEN => self.select(Action::Search),
            SEARCH => self.start_search(),
            3 | 4 | 8 => {
                self.hide();
                self.start = Instant::now();
                self.action = Action::Translate;
                self.position = cursor();
                if id == 8 {
                    self.blank();
                } else if id == 3 {
                    self.read_selection(GetForegroundWindow(), false);
                } else {
                    self.event(Event::Read(clipboard().ok_or("Clipboard has no text.")))
                }
            }
            5 => translate::clear(),
            6 => tray::help(self.h),
            7 => PostQuitMessage(0),
            99..=109 | 200..=209 | 300..=309 => {
                self.settings.choose(id);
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
    unsafe fn deliver(&mut self, text: String, start: Instant, close: bool) {
        KillTimer(self.h, COPY_RETRY);
        self.editor.retry = None;
        let ok = copy(self.h, &text);
        if !ok && start.elapsed().as_millis() < 700 && SetTimer(self.h, COPY_RETRY, 24, None) != 0 {
            self.editor.retry = Some((text, start, close));
            return;
        }
        if !close {
            self.notice(if ok { "Copied" } else { "Clipboard busy" }, !ok);
        } else if ok {
            self.hide();
        } else {
            self.error("Clipboard busy. Text kept here. Try again.");
        }
    }
    unsafe fn retry_copy(&mut self) {
        KillTimer(self.h, COPY_RETRY);
        if let Some((text, start, close)) = self.editor.retry.take() {
            self.deliver(text, start, close);
        }
    }
    unsafe fn copy_result(&mut self, translated: bool) {
        if !view::showing() {
            return;
        }
        KillTimer(self.h, CHORD);
        self.editor.first = None;
        let i = if translated {
            1 - self.editor.input
        } else {
            self.editor.input
        };
        let s = view::value(self.h, i);
        if !s.trim().is_empty() {
            self.deliver(s, Instant::now(), true);
        } else if translated && !view::value(self.h, 1 - i).trim().is_empty() {
            self.editor.copy_when_ready = true;
            if !self.editor.busy {
                self.translate();
            }
            if self.editor.busy {
                self.status("Will copy when the translation is ready…");
            }
        }
    }
    unsafe fn chord(&mut self) {
        if self
            .editor
            .first
            .is_some_and(|t| t.elapsed().as_millis() <= 320)
        {
            self.copy_result(false)
        } else {
            self.editor.first = Some(Instant::now());
            SetTimer(self.h, CHORD, 320, None);
        }
    }
    unsafe fn action(&mut self, l: LPARAM) {
        let x = (l as i16 as f32 / view::scale()) as i32;
        let y = ((l >> 16) as i16 as f32 / view::scale()) as i32;
        if y < 38 && x >= 365 {
            self.hide();
            return;
        }
        if view::typing_search() {
            if (314..404).contains(&x) && (42..88).contains(&y) {
                self.submit_query();
            } else {
                SetFocus(view::field(self.h, 0));
            }
            return;
        }
        if (39..72).contains(&y) || (147..180).contains(&y) {
            let index = usize::from(y >= 100);
            let source = index == self.editor.input;
            let has = self.editor.has_input;
            let selected = if !has {
                Some(if index == 0 {
                    self.settings.second
                } else {
                    self.settings.to
                })
            } else if source {
                self.editor.source
            } else {
                self.editor.target
            };
            let m = CreatePopupMenu();
            if has {
                let label = if source {
                    "Detect automatically"
                } else {
                    "Use my language pair"
                };
                AppendMenuW(
                    m,
                    if selected.is_none() { MF_CHECKED } else { 0 },
                    99,
                    wide(label).as_ptr(),
                );
            }
            for (i, (_, name)) in LANG.iter().enumerate() {
                AppendMenuW(
                    m,
                    if selected == Some(i) { MF_CHECKED } else { 0 },
                    100 + i,
                    wide(name).as_ptr(),
                );
            }
            let p = cursor();
            let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, self.h, null())
                as usize;
            DestroyMenu(m);
            if id != 0 {
                if !has {
                    self.command(if index == 0 { id + 200 } else { id + 100 });
                    self.labels();
                    redraw(self.h);
                    SetFocus(view::field(self.h, self.editor.input));
                } else {
                    if source {
                        self.editor.source = id.checked_sub(100)
                    } else {
                        self.editor.target = id.checked_sub(100)
                    }
                    self.changed(self.editor.input, true);
                }
            }
        } else if (284..324).contains(&y) && (16..404).contains(&x) {
            self.copy_result(x >= 205)
        }
    }
    unsafe fn sample_path(&mut self, l: LPARAM) {
        let local = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        let mut p = local;
        ClientToScreen(self.h, &mut p);
        if let Some(prev) = self.path.last() {
            let (dx, dy) = (prev.x - p.x, prev.y - p.y);
            if dx == 0 && dy == 0 {
                return;
            }
            let area = RECT {
                left: local.x + dx.min(0) - 6,
                top: local.y + dy.min(0) - 6,
                right: local.x + dx.max(0) + 6,
                bottom: local.y + dy.max(0) + 6,
            };
            InvalidateRect(self.h, &area, 0);
        }
        self.path.push(p);
        view::push(local);
    }
    unsafe fn run(&mut self) {
        let mut settings_window: HWND = null_mut();
        let mut updates = update::State::Idle;
        let mut last_use = Instant::now();
        if self.settings.updates {
            SetTimer(self.h, UPDATE_CHECK, 20_000, None);
        }
        let restart = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if !settings_window.is_null() {
                if !preferences::active() {
                    settings_window = null_mut();
                } else if preferences::dispatch(settings_window, &msg) {
                    continue;
                }
            }
            match msg.message {
                WM_HOTKEY => {
                    last_use = Instant::now();
                    self.command(msg.wParam)
                }
                WM_TIMER if msg.wParam == UPDATE_CHECK && self.settings.updates => {
                    SetTimer(self.h, UPDATE_CHECK, DAY_MS, None);
                    updates.start(false);
                    SetTimer(self.h, UPDATE_POLL, 1000, None);
                }
                WM_TIMER if msg.wParam == UPDATE_POLL => {
                    let idle = settings_window.is_null()
                        && self.press.is_none()
                        && IsWindowVisible(self.h) == 0
                        && !self.selecting
                        && self.editor.retry.is_none()
                        && self.active.load(Ordering::Relaxed) == 0
                        && last_use.elapsed().as_secs() >= 5;
                    if let Some(info) = updates.poll(idle) {
                        last_use = Instant::now();
                        tray::notify(self.h, self.icon, NIM_MODIFY, info);
                        preferences::refresh(
                            settings_window,
                            self.settings,
                            match updates {
                                update::State::Ready(_) => {
                                    "Update ready. Close Settings to install."
                                }
                                _ => info,
                            },
                        );
                    }
                    if matches!(updates, update::State::Idle) {
                        KillTimer(self.h, UPDATE_POLL);
                    }
                }
                WM_KEYDOWN | WM_SYSKEYDOWN if msg.wParam == VK_ESCAPE as usize => {
                    if view::showing() && self.press.is_some() {
                        self.cancel_press();
                    } else {
                        self.hide();
                    }
                }
                WM_KEYDOWN
                    if view::typing_search()
                        && msg.hwnd == view::field(self.h, 0)
                        && msg.wParam == VK_RETURN as usize =>
                {
                    if self.press.is_none() && msg.lParam & (1 << 30) == 0 {
                        self.submit_query();
                    }
                }
                WM_KEYDOWN
                    if view::typing_search()
                        && msg.hwnd == view::field(self.h, 0)
                        && msg.wParam == VK_TAB as usize =>
                {
                    if self.press.is_none() && msg.lParam & (1 << 30) == 0 {
                        self.switch_destination(GetKeyState(VK_SHIFT as i32) < 0);
                        preferences::refresh(settings_window, self.settings, "");
                    }
                }
                EDITED if view::typing_search() => {
                    if msg.lParam as HWND == view::field(self.h, 0) {
                        self.status("");
                    }
                }
                WM_RBUTTONDOWN if msg.hwnd == self.h => self.hide(),
                EDITED
                    if view::showing()
                        && msg.wParam < 2
                        && view::field(self.h, msg.wParam) == msg.lParam as HWND =>
                {
                    self.changed(msg.wParam, false)
                }
                WM_TIMER if msg.wParam == SEARCH_TIMER => {
                    let previous = self.settings.target;
                    self.poll_search();
                    if previous != self.settings.target {
                        preferences::refresh(settings_window, self.settings, "");
                    }
                }
                WM_TIMER if msg.wParam == COPY_RETRY => self.retry_copy(),
                WM_TIMER if msg.wParam == FADE => self.animate_notice(),
                WM_TIMER if msg.wParam == TYPING => self.translate(),
                WM_TIMER if msg.wParam == CHORD && self.editor.first.is_some() => {
                    self.copy_result(true)
                }
                WM_KEYDOWN
                    if view::showing()
                        && !view::typing_search()
                        && msg.wParam == VK_C as usize
                        && GetKeyState(VK_CONTROL as i32) < 0 =>
                {
                    if msg.lParam & (1 << 30) == 0 {
                        self.chord();
                    }
                }
                WM_KEYUP if msg.wParam == VK_CONTROL as usize && self.editor.first.is_some() => {
                    self.copy_result(true)
                }
                WM_KEYDOWN
                    if view::showing()
                        && msg.wParam == VK_RETURN as usize
                        && GetKeyState(VK_SHIFT as i32) >= 0 =>
                {
                    self.translate()
                }
                WM_KEYDOWN if view::showing() && msg.wParam == VK_TAB as usize => {
                    SetFocus(view::field(
                        self.h,
                        usize::from(GetFocus() == view::field(self.h, 0)),
                    ));
                }
                WM_KEYDOWN
                    if msg.wParam == VK_A as usize
                        && GetKeyState(VK_CONTROL as i32) < 0
                        && msg.hwnd != self.h =>
                {
                    SendMessageW(msg.hwnd, 177, 0, -1);
                }
                WM_LBUTTONDOWN if self.selecting => {
                    self.path.clear();
                    self.sample_path(msg.lParam);
                    SetCapture(self.h);
                }
                WM_MOUSEMOVE if self.selecting && !self.path.is_empty() => {
                    self.sample_path(msg.lParam)
                }
                WM_LBUTTONUP if self.selecting && !self.path.is_empty() => {
                    self.sample_path(msg.lParam);
                    self.capture();
                }
                WM_LBUTTONUP if msg.hwnd == self.h && view::showing() => self.action(msg.lParam),
                BLUR if (view::showing() || self.selecting)
                    && GetForegroundWindow() != self.h
                    && IsWindowVisible(self.h) != 0 =>
                {
                    self.hide()
                }
                MENU | preferences::CHANGE => {
                    let id = if msg.message == MENU {
                        self.hide();
                        if msg.wParam == preferences::OPEN {
                            preferences::OPEN
                        } else {
                            tray::menu(self.h, self.settings)
                        }
                    } else if msg.lParam as HWND == settings_window && !settings_window.is_null() {
                        msg.wParam
                    } else {
                        continue;
                    };
                    last_use = Instant::now();
                    match id {
                        preferences::OPEN => {
                            if settings_window.is_null() {
                                settings_window =
                                    preferences::open(self.h, self.icon, self.settings);
                            } else {
                                SetForegroundWindow(settings_window);
                            }
                        }
                        preferences::STARTUP => {
                            if let Err(message) = startup::toggle() {
                                preferences::refresh(settings_window, self.settings, message);
                                continue;
                            }
                        }
                        9 => {
                            self.settings.updates = !self.settings.updates;
                            if self.settings.save().is_err() {
                                self.settings.updates = !self.settings.updates;
                                tray::notify(
                                    self.h,
                                    self.icon,
                                    NIM_MODIFY,
                                    "Could not save the update preference.",
                                );
                            } else if self.settings.updates {
                                SetTimer(self.h, UPDATE_CHECK, 1000, None);
                            } else {
                                KillTimer(self.h, UPDATE_CHECK);
                                KillTimer(self.h, UPDATE_POLL);
                                updates = update::State::Idle;
                            }
                        }
                        10 => {
                            updates.start(true);
                            SetTimer(self.h, UPDATE_POLL, 500, None);
                            tray::notify(
                                self.h,
                                self.icon,
                                NIM_MODIFY,
                                if matches!(updates, update::State::Ready(_)) {
                                    "Update ready. SnapLingua will restart when idle."
                                } else {
                                    "Checking GitHub for updates…"
                                },
                            );
                        }
                        _ => {
                            if let Some(theme) = Theme::from_id(id) {
                                let mut next = self.settings;
                                next.theme = theme;
                                if next.save().is_err() {
                                    preferences::refresh(
                                        settings_window,
                                        self.settings,
                                        "Could not save theme",
                                    );
                                    continue;
                                }
                                self.settings = next;
                                theme.apply();
                                RedrawWindow(
                                    self.h,
                                    null(),
                                    null_mut(),
                                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                                );
                            } else if let Some(target) = tray::target_for_id(id) {
                                self.set_target(target)
                            } else {
                                self.command(id)
                            }
                        }
                    }
                    if id != 0 && id != preferences::OPEN {
                        preferences::refresh(
                            settings_window,
                            self.settings,
                            match id {
                                5 => "Translation cache cleared",
                                10 if matches!(updates, update::State::Ready(_)) => {
                                    "Update ready. Close Settings to install."
                                }
                                10 => "Checking for updates…",
                                _ => "",
                            },
                        );
                    }
                }
                DONE => {
                    last_use = Instant::now();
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
        if preferences::active() {
            DestroyWindow(settings_window);
        }
    }
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = wide("SnapLingua");
        let arg = std::env::args_os().nth(1);
        let updated = arg.as_deref() == Some("--updated".as_ref());
        let at_login = arg.as_deref() == Some(startup::FLAG.as_ref());
        let mutex = wide("Local\\SnapLingua.Tray");
        let start = Instant::now();
        let lock = loop {
            let handle = CreateMutexW(null(), 0, mutex.as_ptr());
            if handle.is_null() {
                return;
            }
            if GetLastError() != ERROR_ALREADY_EXISTS {
                break handle;
            }
            CloseHandle(handle);
            if at_login {
                return;
            }
            if !updated {
                let hwnd = FindWindowW(name.as_ptr(), name.as_ptr());
                if !hwnd.is_null() {
                    PostMessageW(hwnd, MENU, 0, 0);
                }
                return;
            }
            // The previous instance owns the tray icon and hotkeys until its
            // message loop exits. Don't register them before it releases both.
            if start.elapsed().as_secs() >= 5 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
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
            WS_POPUP | WS_CLIPCHILDREN,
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
        for (id, key) in HOTKEYS {
            if RegisterHotKey(h, id as i32, MOD_ALT | MOD_NOREPEAT, key as u32) == 0 {
                unavailable.push(format!("Alt+{key}"))
            }
        }
        let info = if at_login && unavailable.is_empty() {
            String::new()
        } else if updated && unavailable.is_empty() {
            format!("Updated to SnapLingua v{}.", update::VERSION)
        } else if unavailable.is_empty() {
            "Alt+Q translates with MyMemory. Alt+C copies locally. Alt+S opens quick search. Hold Alt+G to choose where to search. Click the tray icon for settings.".into()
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
        let settings = Settings::load();
        settings.theme.apply();
        App {
            h,
            icon,
            settings,
            selecting: false,
            action: Action::Translate,
            press: None,
            path: Vec::new(),
            editor: Editor::default(),
            position: zeroed(),
            start: Instant::now(),
            request: 0,
            active: Arc::new(AtomicUsize::new(0)),
            tx,
            rx,
        }
        .run();
        tray::notify(h, icon, NIM_DELETE, "");
        for (id, _) in HOTKEYS {
            UnregisterHotKey(h, id as i32);
        }
        DestroyIcon(icon);
        DestroyWindow(h);
        CloseHandle(lock);
    }
}
