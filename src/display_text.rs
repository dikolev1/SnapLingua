//! Extra pass for oversized, bright lettering on a contrasting background.
use crate::{ocr::Crop, packs, stroke::Stroke};

#[derive(Clone, Copy)]
pub enum Ink {
    White,
    Gold,
}
impl Ink {
    fn matches(self, p: &[u8]) -> bool {
        match self {
            Self::White => p[0].min(p[1]).min(p[2]) > 185,
            Self::Gold => p[2] > 170 && p[2] > p[1] && p[2] - 80 > p[0],
        }
    }
}

// Sample the small capture before paying for a wider one. Skip plain light
// backgrounds and ordinary UI text. Measure in screen pixels before scaling.
pub fn candidate(c: &Crop) -> Option<Ink> {
    let scale = c.stroke.radius / 3.;
    let step = (3. * scale).round().max(1.) as usize;
    for ink in [Ink::Gold, Ink::White] {
        let mut run = 0;
        for row in c.pixels.chunks_exact(c.w as usize * 4).step_by(step) {
            let count = row
                .chunks_exact(4)
                .step_by(step)
                .filter(|p| ink.matches(p))
                .count();
            if count >= 6 && count * step * 10 < c.w as usize * 9 {
                run += step;
                if run as f32 >= 26. * scale {
                    return Some(ink);
                }
            } else {
                run = 0;
            }
        }
    }
    None
}

fn isolate(c: &Crop, ink: Ink) -> Option<Crop> {
    let w = c.w as usize;
    let h = c.h as usize;
    let mut left = w;
    let mut right = 0;
    let mut top = h;
    let mut bottom = 0;
    for &(x, y) in &c.stroke.path {
        left = left.min(x as usize);
        right = right.max(x as usize);
        top = top.min(y as usize);
        bottom = bottom.max(y as usize);
    }
    if right >= w || bottom >= h || c.stroke.path.is_empty() {
        return None;
    }
    let center = (top + bottom) / 2;
    let mask: Vec<_> = c.pixels.chunks_exact(4).map(|p| ink.matches(p)).collect();
    // Find the band crossing the stroke, excluding nearby labels and borders.
    let a = left.saturating_sub(400);
    let b = (right + 400).min(w);
    let row = |y: usize| {
        mask[y * w + a..y * w + b]
            .iter()
            .filter(|&&v| v)
            .take(9)
            .count()
            >= 9
    };
    let mut start = center;
    let mut end = center;
    while start > 0 && row(start - 1) {
        start -= 1;
    }
    while end < h && row(end) {
        end += 1;
    }
    let height = end - start;
    if !(28..=150).contains(&height)
        || start == 0
        || end == h
        || top + 6 < start
        || bottom > end + 6
    {
        return None;
    }
    let mut columns = vec![0; w];
    for line in mask[start * w..end * w].chunks_exact(w) {
        for (n, &on) in columns.iter_mut().zip(line) {
            *n += usize::from(on);
        }
    }
    // Keep nearby glyphs together, then apply the original stroke to OCR word boxes.
    let mut x0 = left;
    let mut x1 = right;
    for x in (0..left).rev() {
        if x0 - x > height {
            break;
        }
        if columns[x] > 2 {
            x0 = x;
        }
    }
    for (x, &n) in columns.iter().enumerate().skip(right) {
        if x - x1 > height {
            break;
        }
        if n > 2 {
            x1 = x;
        }
    }
    let areas = &columns[x0..=x1];
    let filled = areas.iter().sum::<usize>();
    let total = areas.len() * height;
    if areas.len() < height || filled * 10 < total || filled * 100 > total * 84 {
        return None;
    }
    // Wide, heavy glyphs often merge when enlarged uniformly. Stretch vertically
    // and preserve a clean margin, remapping the stroke to the same coordinates.
    let pad = 12;
    let out_w = areas.len() + 2 * pad;
    let factor = 14;
    let out_h = ((height + 2 * pad - 1) * factor).div_ceil(10);
    let mut pixels = vec![255; out_w * out_h * 4];
    for (y, line) in pixels.chunks_exact_mut(out_w * 4).enumerate() {
        let source = y * 10 / factor;
        if !(pad..pad + height).contains(&source) {
            continue;
        }
        let offset = (start + source - pad) * w + x0;
        for (i, &on) in mask[offset..offset + areas.len()].iter().enumerate() {
            if on {
                let p = (i + pad) * 4;
                line[p..p + 3].fill(0);
            }
        }
    }
    // Keep the high-contrast outer frame of an outlined button separate
    // from its lettering. White titles have no such frame.
    if matches!(ink, Ink::Gold) {
        for (y, line) in pixels.chunks_exact_mut(out_w * 4).enumerate() {
            let sy = y * 10 / factor;
            for (x, p) in line.chunks_exact_mut(4).enumerate() {
                if x < pad || x >= out_w - pad || sy < pad || sy >= pad + height {
                    p[..3].fill(0);
                }
            }
        }
    }
    let stroke = Stroke {
        radius: c.stroke.radius,
        path: c
            .stroke
            .path
            .iter()
            .map(|&(x, y)| {
                (
                    x - x0 as f32 + pad as f32,
                    (y - start as f32 + pad as f32) * factor as f32 / 10.,
                )
            })
            .collect(),
    };
    Some(Crop {
        w: out_w as i32,
        h: out_h as i32,
        pixels,
        stroke,
    })
}

pub fn read(c: &Crop, ink: Ink, source: Option<usize>) -> Option<String> {
    let label = isolate(c, ink)?;
    let ids = if let Some(id) = source {
        vec![id]
    } else {
        vec![0, 1]
    };
    let mut best = None;
    let mut rank = 88.;
    for id in ids {
        if let Some((text, score)) = packs::read(&label, id) {
            if score >= rank && text.chars().any(char::is_alphabetic) {
                best = Some(text);
                rank = score;
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolates_wide_letters_and_skips_small_text() {
        for (fg, bg) in [
            ([30, 188, 250, 255], [47, 220, 125, 255]),
            ([250; 4], [32, 10, 12, 255]),
        ] {
            let mut crop = Crop {
                w: 640,
                h: 120,
                pixels: bg.repeat(640 * 120),
                stroke: Stroke {
                    path: vec![(110., 60.)],
                    radius: 3.,
                },
            };
            assert!(candidate(&crop).is_none());
            // Bold block capitals with a shared baseline and separated stems.
            for y in 36..84 {
                for x in 100..540 {
                    let dx = (x - 100) % 55;
                    if dx < 13 || (dx < 42 && (y < 48 || (54..66).contains(&y) || y >= 72)) {
                        let pos = (y * 640 + x) * 4;
                        crop.pixels[pos..pos + 4].copy_from_slice(&fg);
                    }
                }
                if y == 49 {
                    assert!(candidate(&crop).is_none());
                }
            }
            let label = isolate(&crop, candidate(&crop).unwrap()).unwrap();
            assert!(label.w > 420);
            assert_eq!(label.stroke.path[0].0, 22.);
            crop.stroke.path = vec![(100., 16.)];
            assert!(isolate(&crop, candidate(&crop).unwrap()).is_none());
        }
    }
}
