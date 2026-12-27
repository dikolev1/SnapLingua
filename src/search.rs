use crate::translate;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Google,
    YouTube,
    ChatGPT,
    Claude,
}

impl Target {
    pub const ALL: [Self; 4] = [Self::Google, Self::YouTube, Self::ChatGPT, Self::Claude];

    pub fn name(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::YouTube => "YouTube",
            Self::ChatGPT => "ChatGPT",
            Self::Claude => "Claude",
        }
    }

    pub fn parse(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|t| t.name().eq_ignore_ascii_case(name))
            .unwrap_or_default()
    }

    pub fn url(self, text: &str) -> Result<String, &'static str> {
        let text = text.trim();
        if text.is_empty() {
            return Err("No text found");
        }
        // The accessibility reader caps a range at 501 UTF-16 units.
        if text.encode_utf16().count() > 500 {
            return Err("Select less text");
        }
        let query = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let q = translate::encode(&query);
        let url = match self {
            Self::Google => format!("https://www.google.com/search?q={q}"),
            Self::YouTube => format!("https://www.youtube.com/results?search_query={q}"),
            Self::ChatGPT => format!("https://chatgpt.com/?q={q}&hints=search"),
            Self::Claude => format!("https://claude.ai/new?q={q}"),
        };
        if url.len() > 2000 {
            return Err("Select less text");
        }
        Ok(url)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intent {
    Cancel,
    Quick,
    Wheel,
    Confirm,
}

// Read the selection while the original window still has focus. Key release
// and selection retrieval may finish in either order. Never launch on keydown.
pub struct Press {
    pub window: HWND,
    pub started: Instant,
    pub query: Option<String>,
    pub wheel: Option<crate::wheel::Wheel>,
    released: bool,
}
impl Press {
    pub fn new(window: HWND, query: Option<String>) -> Self {
        Self {
            window,
            started: Instant::now(),
            query,
            wheel: None,
            released: false,
        }
    }
    pub fn poll(&mut self, elapsed: Duration, held: bool) -> Option<Intent> {
        const HOLD: Duration = Duration::from_millis(1200);
        // If the timer missed the threshold, a long press is still never a tap.
        // A previously released tap can keep waiting for its selection.
        if !held && !self.released && self.wheel.is_none() && elapsed >= HOLD {
            return Some(Intent::Cancel);
        }
        self.released |= !held;
        if self.wheel.is_some() {
            Some(if self.released {
                Intent::Confirm
            } else {
                Intent::Wheel
            })
        } else if self.released {
            // A slow selection provider falls back to a sweep after two seconds.
            (self.query.is_some() || elapsed >= Duration::from_secs(2)).then_some(Intent::Quick)
        } else {
            (elapsed >= HOLD).then_some(Intent::Wheel)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_tick_does_not_submit_after_a_hold() {
        let mut held = Press::new(std::ptr::null_mut(), Some("selected".into()));
        assert_eq!(held.poll(Duration::from_millis(1198), true), None);
        assert_eq!(
            held.poll(Duration::from_millis(1205), false),
            Some(Intent::Cancel)
        );
        let mut tap = Press::new(std::ptr::null_mut(), None);
        assert_eq!(tap.poll(Duration::from_millis(90), false), None);
        tap.query = Some("selected".into());
        assert_eq!(
            tap.poll(Duration::from_millis(1300), false),
            Some(Intent::Quick)
        );
    }
    #[test]
    fn tap_and_hold_are_exclusive() {
        let mut press = Press::new(std::ptr::null_mut(), Some("text".into()));
        assert_eq!(press.poll(Duration::from_millis(1199), true), None);
        assert_eq!(
            press.poll(Duration::from_millis(1200), true),
            Some(Intent::Wheel)
        );
        assert_eq!(
            press.poll(Duration::from_secs(4), true),
            Some(Intent::Wheel)
        );
        let mut tap = Press::new(std::ptr::null_mut(), None);
        assert_eq!(tap.poll(Duration::from_millis(70), false), None);
        tap.query = Some("text".into());
        assert_eq!(tap.poll(Duration::from_secs(3), true), Some(Intent::Quick));
    }
    #[test]
    fn routes_and_encoding() {
        let input = " C++\n& 요트 ";
        let q = "C%2B%2B%20%26%20%EC%9A%94%ED%8A%B8";
        for (target, expected) in Target::ALL.into_iter().zip([
            format!("https://www.google.com/search?q={q}"),
            format!("https://www.youtube.com/results?search_query={q}"),
            format!("https://chatgpt.com/?q={q}&hints=search"),
            format!("https://claude.ai/new?q={q}"),
        ]) {
            assert_eq!(target.url(input).unwrap(), expected);
            assert!(target.url("   \n").is_err());
            assert!(target.url(&"a".repeat(501)).is_err());
            assert!(target.url(&"字".repeat(250)).is_err());
        }
    }
}
