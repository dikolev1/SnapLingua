//! Hit testing uses all segments, including those between sparse mouse samples.
pub type Point = (f32, f32);

#[derive(Clone, Default)]
pub struct Stroke {
    pub path: Vec<Point>,
    pub radius: f32,
}

pub struct Word {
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
        // Engines split the same visual baseline into multiple blocks and
        // sometimes return them in column order. Rebuild rows from geometry.
        let center = |w: &Word| (w.bounds[1] + w.bounds[3]) * 0.5;
        let height = |w: &Word| (w.bounds[3] - w.bounds[1]).max(1.);
        let mut ordered: Vec<_> = words.iter().filter(|w| !w.text.trim().is_empty()).collect();
        ordered.sort_by(|a, b| center(a).total_cmp(&center(b)));
        let mut rows: Vec<Vec<&Word>> = Vec::new();
        for word in ordered {
            if let Some(row) = rows.last_mut() {
                let reference = row[row.len() / 2];
                if (center(word) - center(reference)).abs()
                    <= 0.55 * height(reference).max(height(word))
                {
                    row.push(word);
                    continue;
                }
            }
            rows.push(vec![word]);
        }
        let mut out = String::new();
        let (mut conf, mut count) = (0., 0usize);
        for mut row in rows {
            row.sort_by(|a, b| a.bounds[0].total_cmp(&b.bounds[0]));
            let touched = |w: &Word, pad: f32| {
                self.path.is_empty()
                    || self
                        .path
                        .windows(2)
                        .any(|p| intersects(p[0], p[1], w.bounds, pad))
            };
            let hits: Vec<_> = row.iter().map(|w| touched(w, self.radius)).collect();
            let mut previous: Option<&Word> = None;
            for (i, w) in row.iter().copied().enumerate() {
                if !hits[i] {
                    // A short upward arc can graze an ascender between two direct hits.
                    // Allow that near miss but never fill an entire bounding rectangle.
                    if i == 0
                        || i + 1 == row.len()
                        || !hits[i - 1]
                        || !hits[i + 1]
                        || !touched(w, self.radius + 0.4 * height(w))
                    {
                        continue;
                    }
                }
                if let Some(prev) = previous {
                    if prev.text == w.text
                        && (prev.bounds[0] - w.bounds[0]).abs() < height(w) * 0.25
                    {
                        continue;
                    }
                    if !(out.ends_with(ideograph) && w.text.starts_with(ideograph)) {
                        out.push(' ');
                    }
                } else if !out.is_empty() {
                    out.push('\n')
                }
                previous = Some(w);
                out.push_str(&w.text);
                conf += w.confidence;
                count += 1;
            }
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

    #[test]
    fn visual_order_overrides_engine_blocks() {
        let mut words = sample();
        words[1].bounds[1] -= 3.;
        words[2].bounds[3] += 4.;
        words.swap(0, 5);
        words.swap(2, 4);
        let stroke = Stroke {
            path: vec![(103., 6.), (65., 5.), (14., 7.)],
            radius: 2.,
        };
        assert_eq!(stroke.select(&words).0, "one two three");
    }
    #[test]
    fn short_arc_near_middle_word() {
        assert_eq!(
            select(&[(10., 8.), (34., -4.), (74., -4.), (98., 8.)]),
            "one two three"
        );
        assert_eq!(
            select(&[(10., 8.), (34., -24.), (74., -24.), (98., 8.)]),
            "one three"
        );
    }
}
