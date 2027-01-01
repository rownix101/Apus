//! Reloadable settings shared by all windows and font caches.
use crate::theme::{THEMES, Theme};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
    env, fs, io,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, RwLock},
};

static CONFIG: LazyLock<RwLock<Arc<Config>>> =
    LazyLock::new(|| RwLock::new(Arc::new(Config::parse("").unwrap())));

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub errors: Vec<String>,
    pub show_tabs: bool,
    pub themes: Vec<Theme>,
    startup: Option<String>,
}

static ACTIVE: LazyLock<RwLock<Arc<Theme>>> = LazyLock::new(Default::default);

pub fn active() -> Arc<Theme> {
    ACTIVE.read().unwrap().clone()
}

pub fn activate(theme: Theme) {
    *ACTIVE.write().unwrap() = Arc::new(theme);
}

pub fn get() -> Arc<Config> {
    CONFIG.read().unwrap().clone()
}

pub fn install(config: Arc<Config>) {
    *CONFIG.write().unwrap() = config;
}

pub fn directory() -> io::Result<PathBuf> {
    let root = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .ok_or_else(|| io::Error::other("No config directory"))?;
    Ok(root.join("apus"))
}

pub fn init() {
    let config = match directory() {
        Ok(dir) => Config::load(&dir, &get()),
        Err(e) => get().with_error(e.to_string()),
    };
    config.report();
    install(Arc::new(config));
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    theme: Option<String>,
    show_tabs: Option<bool>,
}

pub(crate) fn decode<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    toml::from_str(text).map_err(|e| {
        let line = e
            .span()
            .map(|r| {
                text.as_bytes()[..r.start]
                    .iter()
                    .filter(|&&b| b == b'\n')
                    .count()
                    + 1
            })
            .unwrap_or(1);
        format!("line {line}: {}", e.message())
    })
}

fn validate_font(font: &str) -> Result<(), String> {
    let matched = crate::fontconfig::query(font, c"%{family}")?;
    if matched
        .split(',')
        .any(|s| s.trim().eq_ignore_ascii_case(font))
    {
        Ok(())
    } else {
        Err(format!(
            "font '{font}' unavailable (Fontconfig matched '{matched}')"
        ))
    }
}

fn read_theme(
    path: &Path,
    name: String,
    fonts: &mut HashMap<String, Result<(), String>>,
) -> Result<Theme, String> {
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let theme = Theme::parse(name, &text, &THEMES)?;
    if theme.font != "monospace" {
        fonts
            .entry(theme.font.clone())
            .or_insert_with(|| validate_font(&theme.font))
            .clone()?;
    }
    Ok(theme)
}

/// Owned by the inotify reader. Cache parse errors too, so an unrelated
/// save neither retries a broken file nor loses its last-good fallback.
#[derive(Default)]
pub struct Loader {
    main: Option<Result<Config, String>>,
    files: BTreeMap<PathBuf, Option<Result<Theme, String>>>,
    indexed: bool,
}

impl Loader {
    pub fn invalidate_main(&mut self) {
        self.main = None;
    }

    pub fn invalidate_theme(&mut self, path: PathBuf) {
        if path.extension().is_some_and(|ext| ext == "toml") && path.is_file() {
            self.files.insert(path, None);
        } else {
            self.files.remove(&path);
        }
    }

    pub fn load(&mut self, dir: &Path, previous: &Config) -> Config {
        self.read(dir, previous)
            .unwrap_or_else(|e| previous.with_error(e))
    }

    fn read(&mut self, dir: &Path, previous: &Config) -> Result<Config, String> {
        let path = dir.join("config.toml");
        if self.main.is_none() {
            let text = match fs::read_to_string(&path) {
                Ok(text) => text,
                Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
                Err(e) => return Err(format!("{}: {e}", path.display())),
            };
            self.main = Some(Config::parse(&text));
        }
        let mut config = self.main.as_ref().unwrap().clone().unwrap_or_else(|e| {
            let mut old = previous.with_error(format!("{}: {e}", path.display()));
            old.themes.truncate(THEMES.len());
            old
        });
        if !self.indexed {
            let folder = dir.join("themes");
            self.files.clear();
            match fs::read_dir(&folder) {
                Ok(entries) => {
                    for entry in entries {
                        self.invalidate_theme(entry.map_err(|e| e.to_string())?.path());
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(format!("{}: {e}", folder.display())),
            }
            self.indexed = true;
        }
        let mut invalid_selection = false;
        // Only changed files need font validation.
        let mut fonts = HashMap::new();
        for (file, cached) in &mut self.files {
            let Some(stem) = file.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem.starts_with('.') {
                continue;
            }
            let name = stem.to_ascii_lowercase();
            if name.len() > 58
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                || name == "list"
                || config.find(&name).is_some()
            {
                config.errors.push(format!(
                    "{}: invalid or reserved theme name",
                    file.display()
                ));
                continue;
            }
            match cached.get_or_insert_with(|| read_theme(file, name.clone(), &mut fonts)) {
                Ok(theme) => config.themes.push(theme.clone()),
                Err(e) => {
                    invalid_selection |= config
                        .startup
                        .as_deref()
                        .is_some_and(|selected| selected.eq_ignore_ascii_case(&name));
                    config.errors.push(format!("{}: {e}", file.display()));
                    if let Some(t) = previous.find(&name) {
                        config.themes.push(t.clone());
                    }
                }
            }
        }
        if let Some(name) = &config.startup
            && !invalid_selection
            && config.find(name).is_none()
        {
            config
                .errors
                .push(format!("{}: unknown theme {name}", path.display()));
        }
        Ok(config)
    }
}

impl Config {
    pub fn report(&self) {
        for e in &self.errors {
            eprintln!("Apus: {e}");
        }
    }

    pub fn with_error(&self, error: String) -> Self {
        let mut config = self.clone();
        config.errors = vec![error];
        config
    }

    pub fn load(dir: &Path, previous: &Self) -> Self {
        Self::read(dir, previous).unwrap_or_else(|e| previous.with_error(e))
    }

    fn read(dir: &Path, previous: &Self) -> Result<Self, String> {
        Loader::default().read(dir, previous)
    }

    pub fn reloaded_theme(&self, previous: &Self, current: &Theme, saved: Option<&str>) -> Theme {
        self.reloaded_theme_with(previous, current, || saved.map(str::to_owned))
    }

    pub fn reloaded_theme_with(
        &self,
        previous: &Self,
        current: &Theme,
        saved: impl FnOnce() -> Option<String>,
    ) -> Theme {
        let newly_available = self
            .startup
            .as_deref()
            .is_some_and(|name| previous.find(name).is_none() && self.find(name).is_some());
        let unavailable = self
            .startup
            .as_deref()
            .is_some_and(|name| self.find(name).is_none());
        if (self.startup == previous.startup || unavailable)
            && !newly_available
            && let Some(t) = self.find(&current.name)
        {
            return t.clone();
        }
        self.initial_theme_with(saved).clone()
    }

    fn parse(text: &str) -> Result<Self, String> {
        let s: Settings = decode(text).map_err(|e| {
            if e.contains("unknown field") {
                format!("{e} (appearance belongs in themes/<name>.toml)")
            } else {
                e
            }
        })?;
        Ok(Self {
            errors: vec![],
            themes: THEMES.to_vec(),
            show_tabs: s.show_tabs.unwrap_or(true),
            startup: s.theme,
        })
    }

    pub fn find(&self, name: &str) -> Option<&Theme> {
        self.themes
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
    }

    pub fn initial_theme(&self, saved: Option<&str>) -> &Theme {
        self.initial_theme_with(|| saved.map(str::to_owned))
    }

    pub fn initial_theme_with(&self, saved: impl FnOnce() -> Option<String>) -> &Theme {
        self.startup
            .as_deref()
            .and_then(|name| self.find(name))
            .or_else(|| saved().and_then(|name| self.find(name.trim())))
            .unwrap_or(&self.themes[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_preserve_saved_theme_and_geometry() {
        let c = Config::parse("").unwrap();
        assert_eq!(c.initial_theme(None).name, "midnight");
        assert_eq!(c.initial_theme(Some("PAPER\n")).name, "paper");
        assert_eq!(c.initial_theme(Some("unknown")).name, "midnight");
        assert!(c.show_tabs);
        assert_eq!(c.initial_theme(None).cell, crate::CellSize::default());
        assert_eq!(c.initial_theme(None).font, "monospace");
    }

    #[test]
    fn reload_keeps_last_good_files_and_switches_by_name() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let main = dir.join("config.toml");
        let folder = dir.join("themes");
        let dusk = folder.join("dusk.toml");
        fs::create_dir(&folder).unwrap();
        fs::write(&main, "theme='dusk'\nshow_tabs=false").unwrap();
        fs::write(&dusk, include_str!("../docs/themes/dusk.toml")).unwrap();
        fs::write(folder.join("iris.toml"), "background='#000000'").unwrap();
        let a = Config::read(dir, &Config::parse("").unwrap()).unwrap();
        let active = a.initial_theme(None);
        assert_eq!(active.name, "dusk");
        assert_eq!(active.bg, 0x161421);
        assert_eq!(a.find("iris"), Theme::find("iris"));
        fs::write(&dusk, "[colors]\nbackground='bad'").unwrap();
        fs::write(&main, "show_tabs = ").unwrap();
        let invalid = Config::read(dir, &a).unwrap();
        assert_eq!(invalid.themes, a.themes);
        assert!(
            invalid
                .errors
                .iter()
                .any(|e| e.contains("dusk.toml: line 2"))
        );
        assert!(invalid.errors.iter().any(|e| e.contains("config.toml")));
        fs::write(&dusk, "[colors]\nbackground='#112233'").unwrap();
        let b = Config::read(dir, &a).unwrap();
        assert!(!b.show_tabs);
        assert_eq!(b.reloaded_theme(&a, active, None).bg, 0x112233);
        let manual = a.find("pine").unwrap();
        assert_eq!(b.reloaded_theme(&a, manual, None), *manual);
        fs::remove_file(&dusk).unwrap();
        let c = Config::read(dir, &b).unwrap();
        assert!(c.find("dusk").is_none());
        assert_eq!(c.reloaded_theme(&b, active, None).name, "midnight");
        fs::write(&main, "theme='paper'").unwrap();
        let d = Config::read(dir, &c).unwrap();
        assert_eq!(d.reloaded_theme(&c, manual, None).name, "paper");
        fs::remove_file(folder.join("iris.toml")).unwrap();
        assert!(Config::load(dir, &d).errors.is_empty());
    }

    #[test]
    fn incremental_load_only_reads_invalidated_files() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let main = dir.join("config.toml");
        let themes = dir.join("themes");
        fs::create_dir(&themes).unwrap();
        let a = themes.join("a.toml");
        let b = themes.join("b.toml");
        fs::write(&main, "theme='a'").unwrap();
        fs::write(&a, "base='iris'").unwrap();
        fs::write(&b, "base='pine'").unwrap();
        let mut loader = Loader::default();
        let first = loader.load(dir, &Config::parse("").unwrap());
        let current = first.initial_theme_with(|| panic!("unexpected saved theme read"));
        assert_eq!(current.name, "a");

        // Only notify the loader about b. A rescan would lose a and the main setting.
        fs::remove_file(&main).unwrap();
        fs::remove_file(&a).unwrap();
        fs::write(&b, "base='missing'").unwrap();
        loader.invalidate_theme(b.clone());
        let bad = loader.load(dir, &first);
        assert_eq!(bad.errors.len(), 1);
        assert_eq!(bad.themes, first.themes);
        assert_eq!(
            bad.reloaded_theme_with(&first, current, || panic!()),
            *current
        );

        fs::write(&b, "base='paper'").unwrap();
        loader.invalidate_theme(b);
        let fixed = loader.load(dir, &bad);
        assert!(fixed.errors.is_empty());
        assert_eq!(
            fixed.find("b").unwrap().bg,
            Theme::find("paper").unwrap().bg
        );
        assert_eq!(fixed.initial_theme(None), current);
        loader.invalidate_main();
        loader.invalidate_theme(a);
        let removed = loader.load(dir, &fixed);
        assert!(removed.find("a").is_none());
        assert_eq!(
            removed
                .reloaded_theme_with(&fixed, current, || Some("b".into()))
                .name,
            "b"
        );
    }

    #[test]
    fn invalid_settings_are_reported() {
        for text in [
            "cell_width=25",
            "font=' '",
            "show_tabs=0",
            "show_tab=true",
            "[colors]\nbase='unknown'",
            "[colors]\nbar='#123'",
            "[colors]\nansi=['#ffffff']",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }
}
