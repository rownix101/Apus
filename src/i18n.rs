//! Embedded translations. Each language must supply every message at compile time.
use std::env;

mod de;
mod en;
mod es;
mod fr;
mod ja;
mod ko;
mod pt_br;
mod ru;
mod zh_cn;
mod zh_tw;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Chinese,
    TraditionalChinese,
    Japanese,
    Korean,
    Spanish,
    French,
    German,
    Portuguese,
    Russian,
}

pub struct Messages {
    pub bad_language: &'static str,
    pub no_config: &'static str,
    pub line: &'static str,
    pub column: &'static str,
    pub syntax: &'static str,
    pub field: &'static str,
    pub duplicate: &'static str,
    pub value: &'static str,
    pub color: &'static str,
    pub appearance: &'static str,
    pub reserved: &'static str,
    pub base_missing: &'static str,
    pub family: &'static str,
    pub width: &'static str,
    pub duration: &'static str,
    pub missing: &'static str,
    pub unavailable: &'static str,
    pub fc_init: &'static str,
    pub pattern: &'static str,
    pub substitute: &'static str,
    pub no_match: &'static str,
    pub fc_format: &'static str,
    pub fonts: &'static str,
    pub watcher: &'static str,
    pub runtime: &'static str,
    pub path: &'static str,
    pub cursor: &'static str,
    pub integration: &'static str,
    pub icon: &'static str,
    pub vulkan: &'static str,
    pub gpu_lost: &'static str,
    pub recover: &'static str,
    pub surface: &'static str,
    pub worker: &'static str,
    pub stopped: &'static str,
    pub terminal: &'static str,
    pub tab: &'static str,
    pub window: &'static str,
    pub detach: &'static str,
    pub copy_error: &'static str,
    pub paste_error: &'static str,
    pub socket: &'static str,
    pub timeout: &'static str,
    pub link_error: &'static str,
    pub event_loop: &'static str,
    pub io: &'static str,
    pub denied: &'static str,
    pub not_found: &'static str,

    pub shell: &'static str,
    pub left: &'static str,
    pub right: &'static str,
    pub above: &'static str,
    pub below: &'static str,
    pub config_error: &'static str,
    pub dismiss: &'static str,
    pub placeholder: &'static str,
    pub bad_command: &'static str,
    pub hint: &'static str,
    pub title: &'static str,
    pub short_title: &'static str,
    pub warning: &'static str,
    pub short_warning: &'static str,
    pub jobs: &'static str,
    pub close: &'static str,
    pub cancel: &'static str,
    pub errors: &'static str,
    pub valid: &'static str,
    pub themes: &'static str,
    pub bad_args: &'static str,
    pub inside: &'static str,
    pub no_reply: &'static str,
    pub invalid: &'static str,
    pub unknown: &'static str,
    pub closed: &'static str,
    pub pane_closed: &'static str,
    pub save_error: &'static str,
    pub commands: &'static str,
    pub help: &'static str,
    pub check: &'static str,
    pub list: &'static str,
    pub apply: &'static str,
    pub split: &'static str,
    pub new: &'static str,
    pub shortcuts: &'static str,
    pub select: &'static str,
    pub cycle: &'static str,
    pub close_pane: &'static str,
    pub move_pane: &'static str,
    pub panel: &'static str,
    pub maximize: &'static str,
    pub link: &'static str,
    pub wheel: &'static str,
    pub resize: &'static str,
    pub copy: &'static str,
    pub zoom: &'static str,
    pub reset: &'static str,
    pub scroll: &'static str,
}

impl Language {
    pub fn messages(self) -> &'static Messages {
        match self {
            Self::English => &en::MESSAGES,
            Self::Chinese => &zh_cn::MESSAGES,
            Self::TraditionalChinese => &zh_tw::MESSAGES,
            Self::Japanese => &ja::MESSAGES,
            Self::Korean => &ko::MESSAGES,
            Self::Spanish => &es::MESSAGES,
            Self::French => &fr::MESSAGES,
            Self::German => &de::MESSAGES,
            Self::Portuguese => &pt_br::MESSAGES,
            Self::Russian => &ru::MESSAGES,
        }
    }

    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        if value.eq_ignore_ascii_case("auto") {
            let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
                .into_iter()
                .filter_map(|key| env::var(key).ok())
                .find(|s| !s.is_empty())
                .unwrap_or_default();
            return Ok(Self::locale(&locale).unwrap_or(Self::English));
        }
        Self::locale(value).ok_or_else(|| value.to_owned())
    }

    fn locale(value: &str) -> Option<Self> {
        let tag = value.split(['.', '@']).next()?.to_ascii_lowercase();
        let parts: Vec<_> = tag.split(['-', '_']).collect();
        let region = |s: &str| {
            (s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic()))
                || (s.len() == 3 && s.bytes().all(|b| b.is_ascii_digit()))
        };
        let (base, script, territory) = match parts.as_slice() {
            [base] => (*base, "", ""),
            [base, r] if region(r) => (*base, "", *r),
            ["zh", script @ ("hans" | "hant")] => ("zh", *script, ""),
            ["zh", script @ ("hans" | "hant"), r] if region(r) => ("zh", *script, *r),
            _ => return None,
        };
        Some(match base {
            "zh" if script == "hant"
                || (script.is_empty() && matches!(territory, "tw" | "hk" | "mo")) =>
            {
                Self::TraditionalChinese
            }
            "zh" => Self::Chinese,
            "en" => Self::English,
            "ja" => Self::Japanese,
            "ko" => Self::Korean,
            "es" => Self::Spanish,
            "fr" => Self::French,
            "de" => Self::German,
            "pt" => Self::Portuguese,
            "ru" => Self::Russian,
            _ => return None,
        })
    }
}

impl Messages {
    pub fn io_error(&self, kind: std::io::ErrorKind, code: Option<i32>) -> String {
        use std::io::ErrorKind;
        let reason = match kind {
            ErrorKind::PermissionDenied => self.denied,
            ErrorKind::NotFound => self.not_found,
            ErrorKind::TimedOut => self.timeout,
            _ => self.io,
        };
        match code {
            Some(code) => format!("{reason} (errno {code})"),
            None => reason.to_owned(),
        }
    }

    pub fn help_text(&self) -> String {
        use std::fmt::Write;
        let mut out = String::from(self.commands);
        for (key, description) in [
            ("apus help", self.help),
            ("apus --check-config", self.check),
            ("apus theme list", self.list),
            ("apus theme <name>", self.apply),
            ("apus split <left|right|top|bottom>", self.split),
            ("apus tab new", self.new),
        ] {
            write!(out, "\n  {key:<35}{description}").unwrap();
        }
        write!(out, "\n\n{}", self.shortcuts).unwrap();
        for (key, description) in [
            ("Alt+1 … Alt+9", self.select),
            ("Ctrl+Tab / Ctrl+Shift+Tab", self.cycle),
            ("Ctrl+Shift+T", self.new),
            ("Ctrl+Shift+W", self.close_pane),
            ("Ctrl+Shift+M", self.move_pane),
            ("Ctrl+Shift+P", self.panel),
            ("Ctrl+Shift+Z", self.maximize),
            ("Ctrl+Shift+C / Ctrl+Shift+V", self.copy),
            ("Ctrl++ (Ctrl+=) / Ctrl+-", self.zoom),
            ("Ctrl+0", self.reset),
            ("Shift+PageUp / Shift+PageDown", self.scroll),
        ] {
            write!(out, "\n  {key:<35}{description}").unwrap();
        }
        for line in [self.link, self.wheel, self.resize] {
            write!(out, "\n  {line}").unwrap();
        }
        out
    }
}
