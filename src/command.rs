use apus::{config, theme::Theme};
use std::{fs, io};
use winit::keyboard::{Key, NamedKey};

pub fn saved() -> Option<String> {
    config::directory()
        .ok()
        .and_then(|p| fs::read_to_string(p.join("theme")).ok())
}

pub fn save(theme: &Theme) -> io::Result<()> {
    let file = config::directory()?.join("theme");
    fs::create_dir_all(file.parent().unwrap())?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, format!("{}\n", theme.name))?;
    fs::rename(tmp, file)
}

pub struct Command {
    pub input: String,
    pub selected: Theme,
    pub error: bool,
}

pub enum Action {
    Edit,
    Cancel,
    Apply(Theme),
}

impl Command {
    pub fn new(theme: Theme) -> Self {
        Self {
            input: String::new(),
            selected: theme,
            error: false,
        }
    }

    fn argument(&self) -> Option<&str> {
        let mut words = self.input.trim_start_matches(':').split_whitespace();
        match (words.next(), words.next(), words.next()) {
            (Some("theme"), Some(name), None) => Some(name),
            _ => None,
        }
    }

    pub fn insert(&mut self, text: &str) {
        let remaining = 64 - self.input.len();
        self.input.extend(
            text.chars()
                .filter(|c| c.is_ascii_graphic() || *c == ' ')
                .take(remaining)
                .map(|c| c.to_ascii_lowercase()),
        );
        self.error = false;
        if let Some(theme) = self
            .argument()
            .and_then(|name| config::get().find(name).cloned())
        {
            self.selected = theme;
        }
    }

    pub fn visible<'a>(&self, themes: &'a [Theme], height: u32) -> &'a [Theme] {
        let count = (height / apus::CELL_HEIGHT).saturating_sub(2).max(1) as usize;
        let selected = themes
            .iter()
            .position(|t| t.name == self.selected.name)
            .unwrap_or(0);
        let start = selected / count * count;
        &themes[start..(start + count).min(themes.len())]
    }

    pub fn cycle(&mut self, reverse: bool) {
        let config = config::get();
        let n = config.themes.len();
        let i = config
            .themes
            .iter()
            .position(|t| t.name == self.selected.name)
            .unwrap_or(0);
        self.selected = config.themes[(i + if reverse { n - 1 } else { 1 }) % n].clone();
        self.input = format!("theme {}", self.selected.name);
        self.error = false;
    }

    pub fn key(&mut self, key: Key<&str>) -> Action {
        use NamedKey::*;
        match key {
            Key::Named(Escape) => return Action::Cancel,
            Key::Named(ArrowUp) => self.cycle(true),
            Key::Named(ArrowDown) => self.cycle(false),
            Key::Named(Tab) => {
                if let Some(theme) = self.argument().and_then(|prefix| {
                    config::get()
                        .themes
                        .iter()
                        .find(|t| t.name.starts_with(prefix))
                        .cloned()
                }) {
                    self.selected = theme;
                }
                self.input = format!("theme {}", self.selected.name);
                self.error = false;
            }
            Key::Named(Enter) => {
                let cmd = self.input.trim().trim_start_matches(':').trim();
                if cmd.is_empty() {
                    return Action::Apply(self.selected.clone());
                }
                if matches!(cmd, "theme" | "theme list") {
                    self.input.clear();
                    self.error = false;
                } else if let Some(theme) = self
                    .argument()
                    .and_then(|name| config::get().find(name).cloned())
                {
                    return Action::Apply(theme);
                } else {
                    self.error = true;
                }
            }
            Key::Named(Backspace) => {
                self.input.pop();
                self.insert("");
            }
            Key::Named(Space) => self.insert(" "),
            Key::Character(s) => self.insert(s),
            _ => {}
        }
        Action::Edit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_panel_follows_selected_theme() {
        let config = config::get();
        let mut cmd = Command::new(Default::default());
        cmd.cycle(true);
        let visible = cmd.visible(&config.themes, 4 * apus::CELL_HEIGHT);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0], cmd.selected);
        cmd.cycle(false);
        assert_eq!(cmd.visible(&config.themes, 0)[0], cmd.selected);
    }

    #[test]
    fn preview_complete_and_apply() {
        let mut cmd = Command::new(Default::default());
        cmd.insert(":THEME pa");
        cmd.key(Key::Named(NamedKey::Tab));
        assert_eq!(cmd.input, "theme paper");
        assert!(matches!(cmd.key(Key::Named(NamedKey::Enter)),Action::Apply(t) if t.name=="paper"));
        cmd.cycle(false);
        assert_eq!(cmd.selected.name, "midnight");
        cmd.cycle(true);
        assert_eq!(cmd.selected.name, "paper");
        assert!(matches!(
            cmd.key(Key::Named(NamedKey::Escape)),
            Action::Cancel
        ));
    }

    #[test]
    fn list_and_invalid_commands_do_not_apply() {
        let mut cmd = Command::new(Default::default());
        cmd.insert("theme list");
        assert!(matches!(cmd.key(Key::Named(NamedKey::Enter)), Action::Edit));
        assert!(cmd.input.is_empty() && !cmd.error);
        for invalid in ["theme unknown", "theme pine extra", "other"] {
            cmd.input.clear();
            cmd.insert(invalid);
            assert!(matches!(cmd.key(Key::Named(NamedKey::Enter)), Action::Edit));
            assert!(cmd.error);
        }
    }
}
