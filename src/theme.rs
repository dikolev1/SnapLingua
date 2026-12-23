use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Theme {
    #[default]
    Default,
    Light,
    Dark,
}

thread_local! {static CURRENT: Cell<Theme> = const { Cell::new(Theme::Default) };}

pub fn current() -> Theme {
    CURRENT.get()
}
pub fn colors() -> Palette {
    current().palette()
}

// Windows COLORREF values, in BGR order.
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: u32,
    pub card: u32,
    pub panel: u32,
    pub field: u32,
    pub pressed: u32,
    pub line: u32,
    pub text: u32,
    pub soft: u32,
    pub accent: u32,
    pub error: u32,
    pub off: u32,
}
impl Theme {
    pub const ALL: [Self; 3] = [Self::Default, Self::Light, Self::Dark];
    pub fn from_id(id: usize) -> Option<Self> {
        Self::ALL.get(id.checked_sub(500)?).copied()
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
    pub fn apply(self) {
        CURRENT.set(self);
    }
    pub fn palette(self) -> Palette {
        match self {
            Self::Default => Palette {
                bg: 0x261b13,
                card: 0x35291e,
                panel: 0x3c2e23,
                field: 0x49392b,
                pressed: 0x62503b,
                line: 0x453628,
                text: 0xfffaf4,
                soft: 0xdbc2ac,
                accent: 0xcded75,
                error: 0xb8baff,
                off: 0x796955,
            },
            Self::Light => Palette {
                bg: 0xf8f5f1,
                card: 0xffffff,
                panel: 0xffffff,
                field: 0xf5f0eb,
                pressed: 0xe6ded4,
                line: 0xeee6df,
                text: 0x35261a,
                soft: 0x70604e,
                accent: 0x605e00,
                error: 0x3935ae,
                off: 0xc9bbae,
            },
            Self::Dark => Palette {
                bg: 0x100e0d,
                card: 0x201d1b,
                panel: 0x24201e,
                field: 0x35302d,
                pressed: 0x48423f,
                line: 0x393432,
                text: 0xfaf9f8,
                soft: 0xc7bdb8,
                accent: 0xd8df88,
                error: 0xaaa6ff,
                off: 0x69625f,
            },
        }
    }
}
