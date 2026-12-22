//! Hit testing uses all segments, including those between sparse mouse samples.
pub type Point = (f32, f32);

#[derive(Clone, Default)]
pub struct Stroke {
    pub path: Vec<Point>,
    pub radius: f32,
}

pub struct Word {
    pub line: usize,
    pub text: String,
    pub bounds: [f32; 4],
    pub confidence: f32,
}

fn intersects(a: Point, b: Point, [x, y, r, d]: [f32; 4], pad: f32) -> bool {
    let (mut enter, mut leave) = (0f32, 1f32);
    for (start, delta, lo, hi) in [
        (a.0, b.0 - a.0, x - pad, r + pad),
        (a.1, b.1 - a.1, y - pad, d + pad),
    ] {
        if delta.abs() < 0.00001 {
            if start < lo || start > hi {
                return false;
            }
        } else {
            let t0 = (lo - start) / delta;
            let t1 = (hi - start) / delta;
            enter = enter.max(t0.min(t1));
            leave = leave.min(t0.max(t1));
            if enter > leave {
                return false;
            }
        }
    }
    true
}

fn ideograph(c: char) -> bool {
    matches!(c,'\u{3000}'..='\u{30ff}'|'\u{3400}'..='\u{9fff}'|'\u{ff00}'..='\u{ffef}')
}
impl Stroke {
    pub fn select(&self, words: &[Word]) -> (String, f32) {
        if let [p] = self.path.as_slice() {
            let mut closest = 0.65;
            let mut result = (String::new(), 0.);
            for w in words {
                let [x, y, r, d] = w.bounds;
                let dx = (x - p.0).max(p.0 - r).max(0.);
                let dy = (y - p.1).max(p.1 - d).max(0.);
                let distance = dx.hypot(dy) / (d - y).max(1.);
                if distance < closest {
                    closest = distance;
                    result = (w.text.clone(), w.confidence)
                }
            }
            return result;
        }
        let mut out = String::new();
        let mut last = None;
        let (mut conf, mut count) = (0., 0usize);
        for w in words {
            if !self.path.is_empty()
                && !self
                    .path
                    .windows(2)
                    .any(|p| intersects(p[0], p[1], w.bounds, self.radius))
            {
                continue;
            }
            if let Some(line) = last {
                if line != w.line {
                    out.push('\n')
                } else if !(out.ends_with(ideograph) && w.text.starts_with(ideograph)) {
                    out.push(' ')
                }
            }
            last = Some(w.line);
            out.push_str(&w.text);
            conf += w.confidence;
            count += 1;
        }
        (out, conf / count.max(1) as f32)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Vec<Word> {
        ["one", "two", "three", "four", "five", "six"]
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let (x, y) = ((i % 3) as f32 * 40., (i / 3) as f32 * 30.);
                Word {
                    line: i / 3,
                    text: t.to_string(),
                    bounds: [x, y, x + 28., y + 15.],
                    confidence: 95.,
                }
            })
            .collect()
    }
    fn select(path: &[Point]) -> String {
        Stroke {
            path: path.to_vec(),
            radius: 2.,
        }
        .select(&sample())
        .0
    }
    #[test]
    fn curve_excludes_inside_words() {
        assert_eq!(
            select(&[(1., 6.), (100., 6.), (100., 38.), (90., 38.)]),
            "one two three\nsix"
        );
    }
    #[test]
    fn sparse_reverse_and_repeated() {
        assert_eq!(
            select(&[(102., 40.), (0., 40.), (50., 40.)]),
            "four five six"
        );
    }
    #[test]
    fn closed_loop_is_not_click() {
        assert_eq!(select(&[(10., 8.), (50., 8.), (10., 8.)]), "one two");
    }
    #[test]
    fn point_and_miss() {
        assert_eq!(select(&[(55., 8.)]), "two");
        assert_eq!(select(&[(0., 21.), (104., 21.)]), "");
    }
}
