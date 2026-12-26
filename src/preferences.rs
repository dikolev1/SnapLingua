//! Modeless preferences. Native buttons keep keyboard navigation and accessible names.
use super::*;
use std::cell::Cell;
use view::Canvas;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED};
const W: i32 = 520;
const H: i32 = 732;
const MID: u32 = DT_VCENTER | DT_SINGLELINE;
const CENTER: u32 = MID | DT_CENTER;
pub const OPEN: usize = 13;
pub const CHANGE: u32 = WM_APP + 7;
pub const STARTUP: usize = 19;
const CLOSE: usize = 14;
const SWAP: usize = 15;
const PRIMARY: usize = 16;
const SECOND: usize = 17;
const OCR: usize = 18;
// id, left, top, width, height, accessible name
const BUTTONS: &[(usize, i32, i32, i32, i32, &str)] = &[
    (PRIMARY, 42, 137, 194, 38, "Primary language"),
    (SWAP, 241, 137, 38, 38, "Swap languages"),
    (SECOND, 284, 137, 194, 38, "Second language"),
    (OCR, 284, 220, 194, 36, "Screen OCR"),
    (400, 42, 335, 103, 38, "Google"),
    (401, 153, 335, 103, 38, "YouTube"),
    (402, 264, 335, 103, 38, "ChatGPT"),
    (403, 375, 335, 103, 38, "Claude"),
    (500, 155, 418, 103, 38, "Default"),
    (501, 266, 418, 103, 38, "Light"),
    (502, 377, 418, 101, 38, "Dark"),
    (STARTUP, 428, 492, 50, 32, "Start with Windows"),
    (9, 428, 538, 50, 32, "Automatic updates"),
    (10, 322, 584, 156, 32, "Check for updates"),
    (5, 366, 630, 112, 32, "Clear cache"),
    (6, 20, 685, 134, 34, "Help and privacy"),
    (CLOSE, 456, 20, 40, 36, "Close settings"),
];
#[derive(Clone, Copy)]
struct Panel {
    main: HWND,
    icon: HICON,
    s: Settings,
    scale: f32,
    startup: bool,
    status: &'static str,
}
thread_local! {static STATE:Cell<Option<Panel>>=const{Cell::new(None)};}
impl Canvas {
    unsafe fn tile(&self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        let r = self.rect(x, y, w, h);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        let brush = SelectObject(self.dc, GetStockObject(DC_BRUSH));
        SetDCBrushColor(self.dc, color);
        let d = (radius as f32 * 2. * self.scale).round() as i32;
        RoundRect(self.dc, r.left, r.top, r.right, r.bottom, d, d);
        SelectObject(self.dc, brush);
        SelectObject(self.dc, pen);
    }
}
impl Panel {
    unsafe fn paint(self, dc: HDC) {
        let palette = self.s.theme.palette();
        let c = Canvas {
            dc,
            scale: self.scale,
        };
        SetBkMode(dc, TRANSPARENT as i32);
        view::fill(dc, c.rect(0, 0, W, H), palette.bg);
        let icon = c.rect(25, 20, 36, 36);
        DrawIconEx(
            dc,
            icon.left,
            icon.top,
            self.icon,
            icon.right - icon.left,
            icon.bottom - icon.top,
            0,
            null_mut(),
            DI_NORMAL,
        );
        let text = |s: &str, x, y, w, h, size, weight, color| {
            c.label(s, c.rect(x, y, w, h), size, weight, color, MID)
        };
        text("Settings", 74, 15, 180, 42, 26, 650, palette.text);
        text("SnapLingua", 184, 22, 160, 34, 14, 500, palette.soft);
        for (y, h) in [(76, 196), (286, 104), (404, 66), (484, 194)] {
            c.tile(24, y, 472, h, 14, palette.card);
        }
        for (t, y) in [("Languages", 86), ("Search destination", 297)] {
            text(t, 42, y, 206, 26, 17, 600, palette.accent);
        }
        text("Primary language", 42, 111, 194, 23, 13, 500, palette.soft);
        text("Second language", 284, 111, 194, 23, 13, 500, palette.soft);
        text(
            &format!(
                "{}  →  {}      •      Other languages  →  {}",
                LANG[self.s.to].1, LANG[self.s.second].1, LANG[self.s.to].1
            ),
            42,
            179,
            438,
            27,
            13,
            400,
            palette.soft,
        );
        text("Screen OCR", 42, 217, 215, 22, 15, 600, palette.text);
        text(
            "Language of text in images",
            42,
            238,
            222,
            19,
            13,
            400,
            palette.soft,
        );
        for y in [210, 530, 577, 623] {
            view::fill(dc, c.rect(42, y, 436, 1), palette.line);
        }
        c.label(
            "Hold Alt+G for 1.2 s to switch",
            c.rect(243, 297, 235, 26),
            13,
            400,
            palette.soft,
            MID | DT_RIGHT,
        );
        text("Theme", 42, 418, 105, 38, 17, 600, palette.accent);
        text(
            "Start with Windows",
            42,
            490,
            330,
            34,
            15,
            600,
            palette.text,
        );
        text("Automatic updates", 42, 536, 330, 34, 15, 600, palette.text);
        text(
            concat!("SnapLingua  v", env!("CARGO_PKG_VERSION")),
            42,
            584,
            284,
            33,
            14,
            500,
            palette.text,
        );
        text("Translation cache", 42, 629, 318, 34, 14, 500, palette.text);
        c.label(
            if self.status.is_empty() {
                "Translation by MyMemory"
            } else {
                self.status
            },
            c.rect(160, 683, 336, 38),
            13,
            400,
            if self.status.is_empty() {
                palette.soft
            } else {
                palette.accent
            },
            MID | DT_RIGHT,
        );
    }
    fn on(self, id: usize) -> bool {
        if id == STARTUP {
            self.startup
        } else {
            self.s.updates
        }
    }
    fn value(self, id: usize) -> &'static str {
        match id {
            PRIMARY => LANG[self.s.to].1,
            SECOND => LANG[self.s.second].1,
            OCR => self.s.from.map(|i| LANG[i].1).unwrap_or("Auto detect"),
            STARTUP | 9 => {
                if self.on(id) {
                    "On"
                } else {
                    "Off"
                }
            }
            _ => "",
        }
    }
    unsafe fn draw(self, d: &DRAWITEMSTRUCT) {
        let id = d.CtlID as usize;
        let Some(&(_, _, _, w, h, name)) = BUTTONS.iter().find(|b| b.0 == id) else {
            return;
        };
        let palette = self.s.theme.palette();
        // Composite the whole button before displaying a different palette.
        let width = d.rcItem.right - d.rcItem.left;
        let height = d.rcItem.bottom - d.rcItem.top;
        let buffer = CreateCompatibleDC(d.hDC);
        let bitmap = CreateCompatibleBitmap(d.hDC, width, height);
        let old = SelectObject(buffer, bitmap);
        let c = Canvas {
            dc: buffer,
            scale: self.scale,
        };
        SetBkMode(c.dc, TRANSPARENT as i32);
        view::fill(
            c.dc,
            d.rcItem,
            if matches!(id, 6 | CLOSE) {
                palette.bg
            } else {
                palette.card
            },
        );
        let field = if d.itemState & ODS_SELECTED != 0 {
            palette.pressed
        } else {
            palette.field
        };
        match id {
            PRIMARY | SECOND | OCR => {
                c.tile(0, 0, w, h, 8, field);
                c.label(
                    self.value(id),
                    c.rect(13, 0, w - 42, h),
                    15,
                    600,
                    palette.text,
                    MID,
                );
                c.label(
                    "▾",
                    c.rect(w - 32, 0, 26, h),
                    16,
                    600,
                    palette.accent,
                    CENTER,
                );
            }
            STARTUP | 9 => {
                let on = self.on(id);
                c.tile(
                    3,
                    4,
                    44,
                    24,
                    12,
                    if on { palette.accent } else { palette.off },
                );
                c.tile(
                    if on { 26 } else { 6 },
                    7,
                    18,
                    18,
                    9,
                    if on { palette.bg } else { palette.text },
                );
            }
            500..=502 => {
                let option = Theme::from_id(id).unwrap();
                let active = option == self.s.theme;
                c.tile(0, 0, w, h, 8, if active { palette.accent } else { field });
                let sample = option.palette();
                c.tile(11, 11, 16, 16, 8, sample.bg);
                c.tile(15, 15, 8, 8, 4, sample.accent);
                c.label(
                    name,
                    c.rect(30, 0, w - 36, h),
                    14,
                    600,
                    if active { palette.bg } else { palette.text },
                    CENTER,
                );
            }
            SWAP | 6 | CLOSE => {
                let (label, size) = match id {
                    SWAP => ("⇄", 23),
                    6 => (name, 14),
                    _ => ("×", 24),
                };
                c.label(
                    label,
                    d.rcItem,
                    size,
                    500,
                    if id == CLOSE {
                        palette.soft
                    } else {
                        palette.accent
                    },
                    CENTER,
                );
            }
            _ => {
                let active = tray::target_for_id(id) == Some(self.s.target);
                c.tile(0, 0, w, h, 8, if active { palette.accent } else { field });
                c.label(
                    name,
                    d.rcItem,
                    14,
                    600,
                    if active { palette.bg } else { palette.text },
                    CENTER,
                );
            }
        }
        if d.itemState & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS {
            DrawFocusRect(c.dc, &d.rcItem);
        }
        BitBlt(d.hDC, 0, 0, width, height, buffer, 0, 0, SRCCOPY);
        SelectObject(buffer, old);
        DeleteObject(bitmap);
        DeleteDC(buffer);
    }
}
unsafe extern "system" fn procedure(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let Some(panel) = STATE.get() else {
        return DefWindowProcW(h, msg, w, l);
    };
    match msg {
        WM_PAINT => {
            let mut ps = zeroed();
            let dc = BeginPaint(h, &mut ps);
            panel.paint(dc);
            EndPaint(h, &ps);
        }
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR if w as HWND != h => {
            SetCursor(LoadCursorW(null_mut(), IDC_HAND));
            return 1;
        }
        WM_DRAWITEM => {
            panel.draw(&*(l as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_NCHITTEST => {
            let mut p = POINT {
                x: l as i16 as i32,
                y: (l >> 16) as i16 as i32,
            };
            ScreenToClient(h, &mut p);
            if p.y < (72. * panel.scale) as i32 && p.x < (448. * panel.scale) as i32 {
                return HTCAPTION as _;
            }
            return HTCLIENT as _;
        }
        WM_COMMAND if w >> 16 == 0 => {
            let id = w & 0xffff;
            match id {
                CLOSE | 2 => {
                    DestroyWindow(h);
                }
                6 => tray::help(h),
                _ => {
                    let cmd = match id {
                        SWAP => 200 + panel.s.second,
                        PRIMARY | SECOND | OCR => {
                            let (base, choice) = match id {
                                PRIMARY => (200, Some(panel.s.to)),
                                SECOND => (300, Some(panel.s.second)),
                                _ => (100, panel.s.from),
                            };
                            let mut rect = zeroed();
                            GetWindowRect(GetDlgItem(h, id as i32), &mut rect);
                            let menu = tray::languages(base, choice);
                            let picked = TrackPopupMenu(
                                menu,
                                TPM_RETURNCMD | TPM_NONOTIFY,
                                rect.left,
                                rect.bottom,
                                0,
                                h,
                                null(),
                            ) as usize;
                            DestroyMenu(menu);
                            picked
                        }
                        _ => id,
                    };
                    if cmd != 0 {
                        PostMessageW(panel.main, CHANGE, cmd, h as _);
                    }
                }
            }
        }
        WM_DESTROY => STATE.set(None),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    0
}
pub unsafe fn refresh(h: HWND, s: Settings, status: &'static str) {
    let Some(mut panel) = STATE.get() else { return };
    panel.s = s;
    panel.startup = startup::enabled();
    panel.status = status;
    STATE.set(Some(panel));
    for &(id, _, _, _, _, name) in BUTTONS {
        let value = panel.value(id);
        let title = if !value.is_empty() {
            format!("{name}, {value}")
        } else if tray::target_for_id(id) == Some(s.target) || Theme::from_id(id) == Some(s.theme) {
            format!("{name}, selected")
        } else {
            name.into()
        };
        SetWindowTextW(GetDlgItem(h, id as i32), wide(&title).as_ptr());
    }
    RedrawWindow(
        h,
        null(),
        null_mut(),
        RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
}
pub unsafe fn open(main: HWND, icon: HICON, s: Settings) -> HWND {
    let (area, dpi) = monitor_layout(cursor());
    let scale = dpi
        .min((area.right - area.left - 12) as f32 / W as f32)
        .min((area.bottom - area.top - 12) as f32 / H as f32);
    let c = Canvas {
        dc: null_mut(),
        scale,
    };
    let rect = c.rect(0, 0, W, H);
    let instance = GetModuleHandleW(null());
    let class = wide("SnapLinguaPreferences");
    RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        hIcon: icon,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..zeroed()
    });
    STATE.set(Some(Panel {
        main,
        icon,
        s,
        scale,
        startup: startup::enabled(),
        status: "",
    }));
    let h = CreateWindowExW(
        WS_EX_CONTROLPARENT,
        class.as_ptr(),
        wide("SnapLingua Settings").as_ptr(),
        WS_POPUP | WS_SYSMENU | WS_CLIPCHILDREN,
        (area.left + area.right - rect.right) / 2,
        (area.top + area.bottom - rect.bottom) / 2,
        rect.right,
        rect.bottom,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if h.is_null() {
        STATE.set(None);
        return h;
    }
    let d = c.rect(0, 0, 32, 32).right;
    SetWindowRgn(
        h,
        CreateRoundRectRgn(0, 0, rect.right + 1, rect.bottom + 1, d, d),
        1,
    );
    for &(id, x, y, w, height, name) in BUTTONS {
        let r = c.rect(x, y, w, height);
        CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide(name).as_ptr(),
            WS_VISIBLE | WS_CHILD | WS_TABSTOP | BS_OWNERDRAW as u32,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            h,
            id as _,
            instance,
            null(),
        );
    }
    refresh(h, s, "");
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    SetFocus(h);
    h
}
pub unsafe fn dispatch(h: HWND, msg: &MSG) -> bool {
    if msg.hwnd != h && IsChild(h, msg.hwnd) == 0 {
        return false;
    }
    if msg.message == WM_KEYDOWN {
        match msg.wParam as u16 {
            VK_ESCAPE => {
                DestroyWindow(h);
                return true;
            }
            VK_RETURN => {
                SendMessageW(GetFocus(), BM_CLICK, 0, 0);
                return true;
            }
            VK_TAB => {
                let next = GetNextDlgTabItem(
                    h,
                    if GetFocus() == h {
                        null_mut()
                    } else {
                        GetFocus()
                    },
                    (GetKeyState(VK_SHIFT as i32) < 0) as i32,
                );
                SetFocus(next);
                return true;
            }
            _ => {}
        }
    }
    false
}

pub fn active() -> bool {
    STATE.get().is_some()
}

#[test]
#[ignore = "requires an interactive Windows desktop"]
fn settings_controls() {
    unsafe {
        let icon = view::icon();
        let mut s = Settings::parse("auto ru en auto ChatGPT");
        let h = open(null_mut(), icon, s);
        assert!(!h.is_null() && active());
        for &(id, _, _, _, _, _) in BUTTONS {
            assert!(!GetDlgItem(h, id as i32).is_null());
        }
        let mut msg: MSG = zeroed();
        msg.hwnd = h;
        msg.message = WM_KEYDOWN;
        msg.wParam = VK_TAB as usize;
        assert!(dispatch(h, &msg));
        assert_eq!(GetFocus(), GetDlgItem(h, PRIMARY as i32));
        for (id, expected) in [
            (500, 500),
            (501, 501),
            (502, 502),
            (SWAP, 200 + s.second),
            (STARTUP, STARTUP),
            (9, 9),
            (403, 403),
            (5, 5),
            (10, 10),
        ] {
            SendMessageW(GetDlgItem(h, id as i32), BM_CLICK, 0, 0);
            assert_ne!(
                PeekMessageW(&mut msg, null_mut(), CHANGE, CHANGE, PM_REMOVE),
                0
            );
            assert_eq!(msg.wParam, expected);
            assert_eq!(msg.lParam as HWND, h);
        }
        s.choose(200 + s.second);
        refresh(h, s, "");
        assert_eq!(STATE.get().unwrap().value(PRIMARY), "English");
        SendMessageW(GetDlgItem(h, CLOSE as i32), BM_CLICK, 0, 0);
        assert!(!active());
        DestroyIcon(icon);
    }
}
