use super::*;
use std::cell::RefCell;

pub const W: i32 = 420;
pub const H: i32 = 340;
pub const SEARCH_H: i32 = 126;
#[derive(Default)]
pub struct Card {
    pub destination: Option<Target>,
    pub labels: [String; 2],
    pub input: Option<usize>,
    pub status: String,
    pub ready: bool,

    pub scale: f32,
    pub error: bool,
}
#[derive(Default)]
pub enum Scene {
    #[default]
    None,
    Select(Vec<POINT>),
    Result(Card),
    Notice {
        text: &'static str,
        error: bool,
        scale: f32,
    },
}
thread_local! { static SCENE:RefCell<Scene>=RefCell::new(Scene::None); }
pub fn scene(s: Scene) {
    SCENE.with(|v| *v.borrow_mut() = s)
}
pub fn update(f: impl FnOnce(&mut Card)) {
    SCENE.with(|v| {
        if let Scene::Result(c) = &mut *v.borrow_mut() {
            f(c)
        }
    })
}
pub fn showing() -> bool {
    SCENE.with(|v| matches!(*v.borrow(), Scene::Result(_)))
}
pub fn typing_search() -> bool {
    SCENE.with(|v| matches!(&*v.borrow(),Scene::Result(c) if c.destination.is_some()))
}
pub fn scale() -> f32 {
    SCENE.with(|v| match &*v.borrow() {
        Scene::Result(c) => c.scale,
        _ => 1.,
    })
}
pub fn push(p: POINT) {
    SCENE.with(|v| {
        if let Scene::Select(points) = &mut *v.borrow_mut() {
            points.push(p);
        }
    })
}
thread_local! {static SETTING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn setting() -> bool {
    SETTING.get()
}
pub unsafe fn field(h: HWND, i: usize) -> HWND {
    GetDlgItem(h, 100 + i as i32)
}
pub unsafe fn value(h: HWND, i: usize) -> String {
    let e = field(h, i);
    let n = GetWindowTextLengthW(e).max(0) + 1;
    let mut buf = vec![0u16; n as usize];
    let got = GetWindowTextW(e, buf.as_mut_ptr(), n);
    String::from_utf16_lossy(&buf[..got as usize]).replace("\r\n", "\n")
}
pub unsafe fn set(h: HWND, i: usize, s: &str) {
    SETTING.set(true);
    SetWindowTextW(
        field(h, i),
        wide(&s.replace("\r\n", "\n").replace('\n', "\r\n")).as_ptr(),
    );
    SETTING.set(false);
}
pub unsafe fn editors(h: HWND, scale: f32) -> HFONT {
    let px = |n: i32| (n as f32 * scale).round() as i32;
    let font = CreateFontW(
        -px(18),
        0,
        0,
        0,
        450,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        CLEARTYPE_QUALITY as u32,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let search = typing_search();
    for i in 0..if search { 1 } else { 2 } {
        let e = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            null(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | if search {
                    ES_AUTOHSCROLL as u32
                } else {
                    (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32
                },
            px(28),
            px(if search { 54 } else { 73 + i * 108 }),
            px(if search { 266 } else { 364 }),
            px(if search { 25 } else { 55 }),
            h,
            (100 + i) as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(e, WM_SETFONT, font as usize, 1);
        SendMessageW(e, 197, 4096, 0); // EM_SETLIMITTEXT
    }
    font
}
pub unsafe fn destroy_editors(h: HWND, font: HFONT) {
    for i in 0..2 {
        let e = field(h, i);
        if !e.is_null() {
            DestroyWindow(e);
        }
    }
    if !font.is_null() {
        DeleteObject(font);
    }
}
pub(super) unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}
pub(super) struct Canvas {
    pub(super) dc: HDC,
    pub(super) scale: f32,
}
impl Canvas {
    pub(super) fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        let px = |n: i32| (n as f32 * self.scale).round() as i32;
        RECT {
            left: px(x),
            top: px(y),
            right: px(x + w),
            bottom: px(y + h),
        }
    }
    pub(super) unsafe fn label(
        &self,
        s: &str,
        mut r: RECT,
        size: i32,
        weight: i32,
        color: u32,
        flags: u32,
    ) {
        let font = CreateFontW(
            -(size as f32 * self.scale).round() as i32,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let prev = SelectObject(self.dc, font);
        SetTextColor(self.dc, color);
        let mut text = wide(s);
        DrawTextW(
            self.dc,
            text.as_mut_ptr(),
            -1,
            &mut r,
            flags | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(self.dc, prev);
        DeleteObject(font);
    }
    unsafe fn button(&self, r: RECT, label: &str, active: bool) {
        let palette = theme::colors();
        let brush = CreateSolidBrush(if active {
            palette.accent
        } else {
            palette.panel
        });
        let old = SelectObject(self.dc, brush);
        let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
        let radius = (16. * self.scale) as i32;
        RoundRect(self.dc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(self.dc, pen);
        SelectObject(self.dc, old);
        DeleteObject(brush);
        self.label(
            label,
            r,
            14,
            600,
            if active { palette.bg } else { palette.text },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
    unsafe fn paint(&self, c: &Card) {
        let palette = theme::colors();
        let dc = self.dc;
        SetBkMode(dc, TRANSPARENT as i32);
        fill(dc, self.rect(0, 0, W + 1, H + 1), palette.bg);
        let single = DT_SINGLELINE | DT_VCENTER;
        self.label(
            if c.destination.is_some() {
                "Quick search"
            } else {
                "SnapLingua"
            },
            self.rect(19, 6, 130, 28),
            16,
            700,
            palette.accent,
            single,
        );
        self.label(
            c.destination.map(Target::name).unwrap_or("MyMemory"),
            self.rect(180, 7, 184, 27),
            if c.destination.is_some() { 15 } else { 12 },
            600,
            palette.soft,
            single | DT_RIGHT,
        );
        self.label(
            "×",
            self.rect(373, 2, 34, 34),
            22,
            400,
            palette.soft,
            single | DT_CENTER,
        );
        if c.destination.is_some() {
            self.button(self.rect(16, 42, 290, 46), "", false);
            self.button(self.rect(314, 42, 90, 46), "Search", true);
            self.label(
                if c.status.is_empty() {
                    "Tab to switch   ·   Hold Alt+G for the wheel   ·   Enter to search"
                } else {
                    &c.status
                },
                self.rect(18, 92, 384, 27),
                13,
                400,
                if c.error { palette.error } else { palette.soft },
                single,
            );
            return;
        }
        for i in 0..2 {
            let y = 39 + 108 * i;
            let r = self.rect(16, y, 388, 99);
            let brush = CreateSolidBrush(palette.panel);
            let old = SelectObject(dc, brush);
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            let curve = (19. * self.scale) as i32;
            RoundRect(dc, r.left, r.top, r.right, r.bottom, curve, curve);
            SelectObject(dc, pen);
            SelectObject(dc, old);
            DeleteObject(brush);
            self.label(
                &c.labels[i as usize],
                self.rect(28, y + 4, 254, 26),
                14,
                600,
                palette.accent,
                single,
            );
            self.label(
                if let Some(input) = c.input {
                    if i as usize == input {
                        "Original"
                    } else {
                        "Translation"
                    }
                } else if i == 0 {
                    "Second"
                } else {
                    "Primary"
                },
                self.rect(285, y + 4, 106, 26),
                12,
                400,
                palette.soft,
                single | DT_RIGHT,
            );
        }
        self.label(
            &c.status,
            self.rect(20, 251, 382, 28),
            13,
            400,
            if c.error { palette.error } else { palette.soft },
            single,
        );
        self.button(self.rect(16, 284, 185, 39), "Copy original", false);
        self.button(self.rect(209, 284, 195, 39), "Copy translation", c.ready);
    }
}
pub unsafe fn paint(hwnd: HWND) {
    let palette = theme::colors();
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    SCENE.with(|v| match &*v.borrow() {
        Scene::Select(points) => {
            fill(dc, ps.rcPaint, 0x1c1007);
            if points.len() > 1 {
                let pen = CreatePen(PS_SOLID, 7, palette.accent);
                let old = SelectObject(dc, pen);
                Polyline(dc, points.as_ptr(), points.len() as i32);
                SelectObject(dc, old);
                DeleteObject(pen);
            }
        }
        Scene::Notice { text, error, scale } => {
            let mut r = zeroed();
            GetClientRect(hwnd, &mut r);
            fill(dc, r, if *error { 0x3432b6 } else { palette.accent });
            SetBkMode(dc, TRANSPARENT as i32);
            Canvas { dc, scale: *scale }.label(
                text,
                r,
                14,
                600,
                if *error { 0xffffff } else { palette.bg },
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
            );
        }
        Scene::Result(c) => {
            let mut r = zeroed();
            GetClientRect(hwnd, &mut r);
            let buffer = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, r.right, r.bottom);
            let old = SelectObject(buffer, bitmap);
            Canvas {
                dc: buffer,
                scale: c.scale,
            }
            .paint(c);
            BitBlt(dc, 0, 0, r.right, r.bottom, buffer, 0, 0, SRCCOPY);
            SelectObject(buffer, old);
            DeleteObject(bitmap);
            DeleteDC(buffer);
        }
        _ => {}
    });
    EndPaint(hwnd, &ps);
}

pub unsafe fn icon() -> HICON {
    // A pair of opposing arrows on a mint tile, in BGRA order.
    let mut pixels = [0u32; 32 * 32];
    for (i, p) in pixels.iter_mut().enumerate() {
        let x = i as i32 % 32;
        let y = i as i32 / 32;
        let u = (x - 8).min(23 - x).min(0);
        let v = (y - 8).min(23 - y).min(0);
        if u * u + v * v > 58 {
            continue;
        }
        let (a, b) = if y > 15 { (31 - x, 31 - y) } else { (x, y) };
        let ink = (6..=24).contains(&a) && (9..=11).contains(&b)
            || (17..=25).contains(&a) && ((a - 19 - (b - 10).abs()).abs() <= 2);
        *p = if ink { 0xff131b26 } else { 0xff75edcd };
    }
    CreateIcon(
        GetModuleHandleW(null()),
        32,
        32,
        1,
        32,
        [0u8; 128].as_ptr(),
        pixels.as_ptr().cast(),
    )
}
