//! Built-in sRGB palettes. Extended xterm colours and explicit RGB stay unchanged.
#[derive(Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub bg: u32,
    pub fg: u32,
    pub bar: u32,
    pub surface: u32,
    pub muted: u32,
    pub accent: u32,
    pub ansi: [u32; 16],
}

pub static THEMES: &[Theme] = &[
    Theme {
        name: "midnight",
        bg: 0x10141c,
        fg: 0xd6deef,
        bar: 0x0a0e16,
        surface: 0x202c40,
        muted: 0x95a6c1,
        accent: 0x79e2cf,
        ansi: [
            0x181c25, 0xf7768e, 0x9ece6a, 0xe0af68, 0x7aa2f7, 0xbb9af7, 0x7dcfff, 0xc0caf5,
            0x565f89, 0xff899d, 0xb6e888, 0xffce87, 0x95baff, 0xd4b5ff, 0x98ecff, 0xffffff,
        ],
    },
    Theme {
        name: "iris",
        bg: 0x201d30,
        fg: 0xeee7ff,
        bar: 0x161422,
        surface: 0x39324f,
        muted: 0xb5a9ce,
        accent: 0xd4b1ff,
        ansi: [
            0x15131f, 0xff859b, 0x9be4b6, 0xffd495, 0x93baff, 0xd9a3ff, 0x86e1ed, 0xe0d9ed,
            0x877fa1, 0xffa2be, 0xb5f4d3, 0xffe4b9, 0xb4cdff, 0xeac1ff, 0xbafaff, 0xffffff,
        ],
    },
    Theme {
        name: "pine",
        bg: 0x10201e,
        fg: 0xd4e6dc,
        bar: 0x091613,
        surface: 0x213d38,
        muted: 0x96b9ac,
        accent: 0xb7df86,
        ansi: [
            0x0b1615, 0xf08e80, 0xaedb88, 0xedc780, 0x86bddd, 0xd8a3d5, 0x75d6be, 0xd4e6dc,
            0x70968b, 0xffa399, 0xc5f5a5, 0xffdf9d, 0xa9d8ff, 0xf3beed, 0x98fbe3, 0xf8fff9,
        ],
    },
    Theme {
        name: "ember",
        bg: 0x211b1a,
        fg: 0xf2dfcf,
        bar: 0x171211,
        surface: 0x42302b,
        muted: 0xc0a599,
        accent: 0xffb272,
        ansi: [
            0x161110, 0xff826e, 0xb9d485, 0xf3c675, 0x97bde1, 0xe4a0cb, 0x87d2c4, 0xead5bd,
            0x997f73, 0xffa18b, 0xd4ed9f, 0xffdc94, 0xb9d8fa, 0xfbbfe1, 0xabefdb, 0xfff7ed,
        ],
    },
    Theme {
        name: "paper",
        bg: 0xfaf7ef,
        fg: 0x302f39,
        bar: 0xebe7dc,
        surface: 0xd8e2ee,
        muted: 0x5b6271,
        accent: 0x21579b,
        ansi: [
            0x292933, 0xb12938, 0x286c43, 0x905205, 0x2254a2, 0x844197, 0x006e78, 0xd7d4cc,
            0x696874, 0xc73942, 0x357848, 0x9b6009, 0x3169b9, 0x9655a4, 0x007e84, 0xffffff,
        ],
    },
];

impl Default for &'static Theme {
    fn default() -> Self {
        &THEMES[0]
    }
}

impl Theme {
    pub fn find(name: &str) -> Option<&'static Self> {
        THEMES.iter().find(|t| t.name.eq_ignore_ascii_case(name))
    }
}
