use super::*;
use std::cell::RefCell;

pub const W: i32 = 394;
pub const H: i32 = 238;
const BG: u32 = 0x261b13;
const PANEL: u32 = 0x3c2e23;
const MINT: u32 = 0xcded75;
const TEXT: u32 = 0xfffaf4;
const SOFT: u32 = 0xdbc2ac;

#[derive(Default)]
pub struct Card {
    pub title: String,
    pub original: String,
    pub output: String,
    pub status: String,
    pub ready: bool,
    pub local: bool,
    pub scroll: i32,
    pub max_scroll: i32,
    pub scale: f32,
    pub error: bool,
}
#[derive(Default)]
pub enum Scene {
    #[default]
    None,
    Select(Option<RECT>),
    Result(Card),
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
pub fn scale() -> f32 {
    SCENE.with(|v| match &*v.borrow() {
        Scene::Result(c) => c.scale,
        _ => 1.,
    })
}
pub fn copy_text(translated: bool) -> String {
    SCENE.with(|v| match &*v.borrow() {
        Scene::Result(c) if translated && c.ready => c.output.clone(),
        Scene::Result(c) if !translated => c.original.clone(),
        _ => String::new(),
    })
}
unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}
struct Canvas {
    dc: HDC,
    scale: f32,
}
impl Canvas {
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        let px = |n: i32| (n as f32 * self.scale).round() as i32;
        RECT {
            left: px(x),
            top: px(y),
            right: px(x + w),
            bottom: px(y + h),
        }
    }
    unsafe fn label(&self, s: &str, mut r: RECT, size: i32, weight: i32, color: u32, flags: u32) {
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
        let brush = CreateSolidBrush(if active { MINT } else { PANEL });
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
            if active { BG } else { TEXT },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
    unsafe fn paint(&self, c: &mut Card) {
        let dc = self.dc;
        SetBkMode(dc, TRANSPARENT as i32);
        fill(dc, self.rect(0, 0, W + 1, H + 1), BG);
        let single = DT_SINGLELINE | DT_VCENTER;
        self.label(
            "SnapLingua",
            self.rect(19, 10, 105, 26),
            15,
            700,
            MINT,
            single,
        );
        self.label(
            &c.title,
            self.rect(128, 10, 200, 26),
            13,
            600,
            SOFT,
            single | DT_RIGHT,
        );
        self.label(
            "×",
            self.rect(346, 5, 40, 33),
            22,
            400,
            SOFT,
            single | DT_CENTER,
        );
        fill(dc, self.rect(20, 44, 354, 1), PANEL);
        self.label(
            &c.original,
            self.rect(20, 54, 354, 41),
            15,
            400,
            SOFT,
            DT_WORDBREAK | DT_EDITCONTROL,
        );
        let size = if c.output.chars().count() > 45 {
            16
        } else {
            22
        };
        let mut bounds = self.rect(19, 96, 356, 62);
        let font = CreateFontW(
            -(size as f32 * self.scale).round() as i32,
            0,
            0,
            0,
            600,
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
        let prev = SelectObject(dc, font);
        let mut text = wide(&c.output);
        let flags = DT_WORDBREAK | DT_NOPREFIX;
        let mut measure = bounds;
        DrawTextW(dc, text.as_mut_ptr(), -1, &mut measure, flags | DT_CALCRECT);
        let height = measure.bottom - measure.top;
        let limit = (height - (bounds.bottom - bounds.top)).max(0);
        c.max_scroll = (limit as f32 / self.scale).ceil() as i32;
        c.scroll = c.scroll.min(c.max_scroll);
        let saved = SaveDC(dc);
        IntersectClipRect(dc, bounds.left, bounds.top, bounds.right, bounds.bottom);
        bounds.top -= (c.scroll as f32 * self.scale) as i32;
        bounds.bottom = bounds.top + height + 2;
        SetTextColor(dc, if c.error { 0xaac1ff } else { TEXT });
        DrawTextW(dc, text.as_mut_ptr(), -1, &mut bounds, flags);
        RestoreDC(dc, saved);
        SelectObject(dc, prev);
        DeleteObject(font);
        if limit > 0 {
            self.label(
                "Scroll ↕",
                self.rect(294, 160, 80, 21),
                12,
                400,
                SOFT,
                single | DT_RIGHT,
            );
        }
        self.label(
            &c.status,
            self.rect(20, 160, 354, 21),
            12,
            400,
            MINT,
            single,
        );
        self.button(self.rect(18, 186, 160, 36), "Copy original", false);
        self.button(
            self.rect(185, 186, 191, 36),
            if c.local { "Done" } else { "Copy translation" },
            c.ready || c.local,
        );
    }
}
pub unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(hwnd, &mut ps);
    SCENE.with(|v| match &mut *v.borrow_mut() {
        Scene::Select(r) => {
            fill(dc, ps.rcPaint, 0x1c1007);
            if let Some(r) = r {
                let b = CreateSolidBrush(MINT);
                FrameRect(dc, r, b);
                DeleteObject(b);
                let mut inner = *r;
                InflateRect(&mut inner, -2, -2);
                fill(dc, inner, 0xffffff);
            }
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
