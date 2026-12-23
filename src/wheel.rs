//! A non-activating, click-through surface. The Alt+G timer owns its lifetime.
use super::*;

const HALF: f32 = 146.;
const RADIUS: f32 = 131.;
const DEAD: f32 = 19.;
const TOP: Target = Target::Google;
const RIGHT: Target = Target::YouTube;
const BOTTOM: Target = Target::Claude;
const LEFT: Target = Target::ChatGPT;

pub struct Wheel {
    h: HWND,
    origin: POINT,
    center: POINT,
    scale: f32,
    pub selected: Target,
}

impl Drop for Wheel {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.h);
        }
    }
}

fn direction(x: f32, y: f32, current: Target) -> Target {
    // A little hysteresis avoids flickering on the diagonals.
    if x * x + y * y < DEAD * DEAD {
        return current;
    }
    let horizontal = if x > 0. { RIGHT } else { LEFT };
    let vertical = if y > 0. { BOTTOM } else { TOP };
    if (x.abs() - y.abs()).abs() < 3. && (current == horizontal || current == vertical) {
        return current;
    }
    if x.abs() > y.abs() {
        horizontal
    } else {
        vertical
    }
}

impl Wheel {
    pub unsafe fn open(origin: POINT, selected: Target) -> Option<Self> {
        let (bounds, scale) = monitor_layout(origin);
        let scale = scale
            .min((bounds.bottom - bounds.top) as f32 / (2. * HALF))
            .max(0.5);
        let half = (HALF * scale).round() as i32;
        let center = POINT {
            x: origin.x.min(bounds.right - half).max(bounds.left + half),
            y: origin.y.min(bounds.bottom - half).max(bounds.top + half),
        };
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return None;
        }
        let wheel = Self {
            h,
            origin,
            center,
            scale,
            selected,
        };
        if !wheel.paint() {
            return None;
        }
        ShowWindow(h, SW_SHOWNOACTIVATE);
        Some(wheel)
    }

    pub unsafe fn point(&mut self, p: POINT) -> bool {
        // At a monitor edge the wheel shifts inward. Keep the original
        // choice until the pointer actually moves.
        let s = self.scale;
        if ((p.x - self.origin.x) as f32).hypot((p.y - self.origin.y) as f32) < 3. * s {
            return true;
        }
        let next = direction(
            (p.x - self.center.x) as f32 / s,
            (p.y - self.center.y) as f32 / s,
            self.selected,
        );
        if next == self.selected {
            return true;
        }
        self.selected = next;
        self.paint()
    }

    unsafe fn paint(&self) -> bool {
        let half = (HALF * self.scale).round() as i32;
        let n = half * 2;
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = n;
        info.bmiHeader.biHeight = -n;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return false;
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            DeleteDC(dc);
            return false;
        }
        let old = SelectObject(dc, bitmap);
        let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (n * n) as usize);
        draw(dc, pixels, n, self.scale, self.selected);
        let pos = POINT {
            x: self.center.x - half,
            y: self.center.y - half,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            self.h,
            null_mut(),
            &pos,
            &SIZE { cx: n, cy: n },
            dc,
            &POINT { x: 0, y: 0 },
            0,
            &blend,
            ULW_ALPHA,
        );
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ok != 0
    }
}

// RGB values for the 32-bit DIB. Only the shadow and outer edge use alpha.
fn rgb(color: u32) -> u32 {
    color.swap_bytes() >> 8
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let t = (t.clamp(0., 1.) * 256.) as u32;
    let channel =
        |shift: u32| ((((a >> shift) & 255) * (256 - t) + ((b >> shift) & 255) * t) >> 8) << shift;
    channel(16) | channel(8) | channel(0)
}
fn segment(x: f32, y: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
    ((x - ax - dx * t).powi(2) + (y - ay - dy * t).powi(2)).sqrt()
}
fn icon(service: Target, x: f32, y: f32, bg: u32, chosen: bool, s: f32, theme: Theme) -> u32 {
    let accent = rgb(theme.palette().accent);
    let fg = if chosen {
        if theme == Theme::Light {
            0xffffff
        } else {
            0x10202b
        }
    } else {
        match service {
            Target::Google if theme == Theme::Light => 0x246ad9,
            Target::Claude if theme == Theme::Light => 0xbc4a27,
            Target::Google => 0x94c5ff,
            Target::YouTube => 0xff5967,
            Target::ChatGPT => accent,
            Target::Claude => 0xff9b75,
        }
    };
    let tint = |d: f32| mix(bg, fg, 0.5 - d * s);
    match service {
        Target::Google => {
            let circle = (((x + 2.).powi(2) + (y + 2.).powi(2)).sqrt() - 8.).abs();
            tint(circle.min(segment(x, y, 4., 4., 11., 11.)) - 1.6)
        }
        Target::YouTube => {
            let d = ((x.abs() - 9.).max(0.).powi(2) + (y.abs() - 4.).max(0.).powi(2)).sqrt() - 5.;
            let triangle = (-3.5 - x).max(y.abs() + 0.58 * x - 3.);
            mix(
                tint(d),
                if chosen { accent } else { 0xffffff },
                0.5 - triangle * s,
            )
        }
        Target::ChatGPT => {
            let r = ((x.abs() - 6.).max(0.).powi(2) + ((y + 1.).abs() - 3.).max(0.).powi(2)).sqrt();
            let bubble = (r - 5.5).abs() - 1.3;
            let tail = segment(x, y, -8., 6., -9., 10.).min(segment(x, y, -9., 10., -3., 6.)) - 1.1;
            let dot = (x.abs().min((x.abs() - 5.).abs()).powi(2) + (y + 1.).powi(2)).sqrt() - 1.45;
            tint(bubble.min(tail).min(dot))
        }
        Target::Claude => {
            let angle = y.atan2(x);
            let length = (x * x + y * y).sqrt();
            let distance = (angle * 6.).sin().abs() * length / 6.;
            tint((distance - 1.25).max(length - 12.))
        }
    }
}

unsafe fn draw(dc: HDC, pixels: &mut [u32], n: i32, s: f32, chosen: Target) {
    let theme = theme::current();
    let palette = theme.palette();
    let accent = rgb(palette.accent);
    let (top, bottom, border, hub, edge_color) = match theme {
        Theme::Default => (0x253748, 0x172332, 0x0b141f, 0x283a4b, 0x506274),
        Theme::Light => (0xffffff, 0xe8f1f5, 0xc4d4dd, 0xffffff, 0x91a6b2),
        Theme::Dark => (0x29292d, 0x161619, 0x070709, 0x302e32, 0x46444c),
    };
    let coord = |v: i32| (v as f32 + 0.5 - n as f32 * 0.5) / s;
    for (row, line) in pixels.chunks_exact_mut(n as usize).enumerate() {
        let y = coord(row as i32);
        for (col, pixel) in line.iter_mut().enumerate() {
            let x = coord(col as i32);
            let r = (x * x + y * y).sqrt();
            let edge = RADIUS - r;
            if edge * s < -0.5 {
                *pixel = ((100. * (1. + edge / 14.).max(0.).powi(2)) as u32) << 24;
                continue;
            }
            let (service, ix, iy) = if x.abs() > y.abs() {
                if x > 0. {
                    (RIGHT, 82., -11.)
                } else {
                    (LEFT, -82., -11.)
                }
            } else if y > 0. {
                (BOTTOM, 0., 69.)
            } else {
                (TOP, 0., -94.)
            };
            let active = service == chosen;
            let mut rgb = if active {
                accent
            } else {
                mix(top, bottom, (y + RADIUS) / (2. * RADIUS))
            };
            let gap = (x.abs() - y.abs()).abs() * 0.7071;
            rgb = mix(rgb, border, 0.5 + (1.3 - gap) * s);
            rgb = mix(rgb, border, 0.5 + (28. - r) * s);
            if r < 25. {
                rgb = mix(rgb, hub, 0.5 + (24. - r) * s);
                let (u, v) = match chosen {
                    TOP => (x, -y),
                    BOTTOM => (x, y),
                    RIGHT => (y, x),
                    LEFT => (y, -x),
                };
                rgb = mix(
                    rgb,
                    accent,
                    0.5 + (1.75 - segment(u.abs(), v, 0., 6., 8., -2.)) * s,
                );
            }
            if (x - ix).abs() < 16. && (y - iy).abs() < 16. {
                rgb = icon(service, x - ix, y - iy, rgb, active, s, theme);
            }
            rgb = mix(rgb, edge_color, 0.5 + (1. - edge) * s);
            let coverage = (0.5 + edge * s).clamp(0., 1.);
            *pixel = mix(0, rgb, coverage) | (((100. + 155. * coverage) as u32) << 24);
        }
    }
    let px = |v: i32| n / 2 + (v as f32 * s).round() as i32;
    SetBkMode(dc, TRANSPARENT as i32);
    let font = CreateFontW(
        -(15. * s).round() as i32,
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
        ANTIALIASED_QUALITY as u32,
        0,
        wide("Segoe UI").as_ptr(),
    );
    let prev = SelectObject(dc, font);
    for (target, x, y) in [
        (TOP, 0, -68),
        (RIGHT, 82, 14),
        (BOTTOM, 0, 94),
        (LEFT, -82, 14),
    ] {
        let mut rect = RECT {
            left: px(x - 43),
            top: px(y - 12),
            right: px(x + 43),
            bottom: px(y + 12),
        };
        SetTextColor(
            dc,
            if target == chosen {
                palette.bg
            } else {
                palette.text
            },
        );
        DrawTextW(
            dc,
            wide(target.name()).as_mut_ptr(),
            -1,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }
    SelectObject(dc, prev);
    DeleteObject(font);
    GdiFlush();
    // GDI text writes zero alpha. Restore opacity inside the rim only.
    for (row, line) in pixels.chunks_exact_mut(n as usize).enumerate() {
        let y = coord(row as i32);
        for (col, pixel) in line.iter_mut().enumerate() {
            let x = coord(col as i32);
            if x * x + y * y < (RADIUS - 2.).powi(2) {
                *pixel |= 0xff000000;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directions_and_center() {
        for target in Target::ALL {
            assert_eq!(direction(0., 1., target), target);
            assert_eq!(direction(5., -70., target), Target::Google);
            assert_eq!(direction(88., 14., target), Target::YouTube);
            assert_eq!(direction(21., 50., target), Target::Claude);
            assert_eq!(direction(-70., 34., target), Target::ChatGPT);
        }
        assert_eq!(direction(90., 89., Target::Claude), Target::Claude);
        assert_eq!(direction(90., 89., Target::YouTube), Target::YouTube);
    }
}
