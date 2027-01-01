//! Shared TOML format for embedded and user themes.
use crate::{CellSize, config::decode};
use serde::{Deserialize, Deserializer, de::Error};
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    pub font: String,
    pub cell: CellSize,
    pub motion: crate::motion::Settings,
    pub bg: u32,
    pub fg: u32,
    pub bar: u32,
    pub surface: u32,
    pub muted: u32,
    pub accent: u32,
    pub ansi: [u32; 16],
}

// File names also define the theme picker order. The first theme is the default.
macro_rules! embedded {
    ($($name:literal),+ $(,)?) => {
        [$(($name, include_str!(concat!("../themes/", $name, ".toml")))),+]
    };
}

const BUILT_INS: &[(&str, &str)] = &embedded!("midnight", "iris", "pine", "ember", "paper");

pub static THEMES: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    BUILT_INS
        .iter()
        .map(|&(name, text)| {
            // Require complete palettes. Looking up a default here would re-enter THEMES.
            Theme::parse(name.into(), text, &[])
                .unwrap_or_else(|e| panic!("themes/{name}.toml: {e}"))
        })
        .collect()
});

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeFile {
    base: Option<String>,
    font: Option<String>,
    cell_width: Option<u32>,
    #[serde(default)]
    colors: Colors,
    #[serde(default)]
    motion: crate::motion::Settings,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Colors {
    background: Option<Color>,
    foreground: Option<Color>,
    bar: Option<Color>,
    surface: Option<Color>,
    muted: Option<Color>,
    accent: Option<Color>,
    ansi: Option<[Color; 16]>,
}

struct Color(u32);

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        s.strip_prefix('#')
            .filter(|hex| hex.len() == 6 && hex.bytes().all(|c| c.is_ascii_hexdigit()))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map(Color)
            .ok_or_else(|| D::Error::custom("expected #RRGGBB"))
    }
}

impl Default for &'static Theme {
    fn default() -> Self {
        &THEMES[0]
    }
}

impl Default for Theme {
    fn default() -> Self {
        THEMES[0].clone()
    }
}

impl Theme {
    pub(crate) fn parse(name: String, text: &str, bases: &[Theme]) -> Result<Self, String> {
        let file: ThemeFile = decode(text)?;
        let base = match file.base.as_deref() {
            Some(name) => Some(
                bases
                    .iter()
                    .find(|t| t.name.eq_ignore_ascii_case(name))
                    .ok_or_else(|| format!("unknown base theme {name}"))?,
            ),
            None => bases.first(),
        };
        let font = file.font.as_deref().unwrap_or("monospace").trim();
        if font.is_empty() || font.chars().any(char::is_control) {
            return Err("font must be a non-empty family name".into());
        }
        let width = file.cell_width.unwrap_or(crate::CELL_WIDTH);
        if !(6..=24).contains(&width) {
            return Err("cell_width must be between 6 and 24".into());
        }
        if file.motion.cursor_max_ms < file.motion.cursor_ms {
            return Err("motion.cursor_max_ms must be at least motion.cursor_ms".into());
        }
        let colors = file.colors;
        let color = |key: &str, value: Option<Color>, inherited: fn(&Theme) -> u32| {
            value
                .map(|v| v.0)
                .or_else(|| base.map(inherited))
                .ok_or_else(|| format!("missing colors.{key}"))
        };
        Ok(Self {
            name,
            font: font.into(),
            cell: CellSize(width),
            motion: file.motion,
            bg: color("background", colors.background, |t| t.bg)?,
            fg: color("foreground", colors.foreground, |t| t.fg)?,
            bar: color("bar", colors.bar, |t| t.bar)?,
            surface: color("surface", colors.surface, |t| t.surface)?,
            muted: color("muted", colors.muted, |t| t.muted)?,
            accent: color("accent", colors.accent, |t| t.accent)?,
            ansi: colors
                .ansi
                .map(|a| a.map(|c| c.0))
                .or_else(|| base.map(|t| t.ansi))
                .ok_or("missing colors.ansi")?,
        })
    }

    pub fn find(name: &str) -> Option<&'static Self> {
        THEMES.iter().find(|t| t.name.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_palettes_are_complete_and_reusable_as_user_themes() {
        let mut names = std::collections::BTreeSet::new();
        for &(name, text) in BUILT_INS {
            assert!(names.insert(name), "duplicate theme {name}");
            let embedded = Theme::find(name).unwrap();
            assert_eq!(&Theme::parse(name.into(), text, &THEMES).unwrap(), embedded);
            let derived =
                Theme::parse("test".into(), &format!("base = '{name}'"), &THEMES).unwrap();
            assert_eq!(derived.ansi, embedded.ansi);
            assert_eq!(derived.bg, embedded.bg);
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "toml") {
                assert!(
                    names.contains(path.file_stem().unwrap().to_str().unwrap()),
                    "{} is missing from BUILT_INS",
                    path.display()
                );
            }
        }
        assert!(Theme::parse("incomplete".into(), "", &[]).is_err());
        assert_eq!(Theme::default().name, "midnight");
    }

    #[test]
    fn user_theme_inherits_palette_and_sets_font_and_motion() {
        let t = Theme::parse(
            "dusk".into(),
            include_str!("../docs/themes/dusk.toml"),
            &THEMES,
        )
        .unwrap();
        assert_eq!(t.cell.width(), 11);
        assert_eq!(t.motion.scroll_ms, 100);
        assert_eq!(t.ansi, Theme::find("iris").unwrap().ansi);
        let t = Theme::parse(
            "example".into(),
            "font='Example Mono'\n[motion]\nenabled=false",
            &THEMES,
        )
        .unwrap();
        assert_eq!(t.font, "Example Mono");
        assert!(!t.motion.enabled);
        assert_eq!(t.bg, Theme::default().bg);
    }

    #[test]
    fn rejects_invalid_theme_fields() {
        for text in [
            "base='unknown'",
            "font=' '",
            "cell_width=25",
            "[motion]\nscroll_ms=-2",
            "[motion]\nscrol_ms=3",
            "[colors]\nbar='#123'",
            "[colors]\nansi=['#ffffff']",
        ] {
            assert!(
                Theme::parse("test".into(), text, &THEMES).is_err(),
                "{text}"
            );
        }
    }
}
