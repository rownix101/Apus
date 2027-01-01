use std::process::Command;

fn cli(home: &tempfile::TempDir) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_apus"));
    cmd.env("XDG_CONFIG_HOME", home.path())
        .env_remove("LC_ALL")
        .env_remove("LC_MESSAGES")
        .env("LANG", "ja_JP.UTF-8")
        .env_remove("APUS_SOCKET");
    cmd
}

#[test]
fn explicit_language_overrides_locale_for_help_and_errors() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("apus");
    std::fs::create_dir(&dir).unwrap();
    for (code, title) in [
        ("en", "Apus commands:"),
        ("zh-CN", "Apus 命令"),
        ("zh-TW", "Apus 指令"),
        ("ja", "Apus コマンド"),
        ("ko", "Apus 명령"),
        ("es", "Comandos de Apus"),
        ("fr", "Commandes Apus"),
        ("de", "Apus-Befehle"),
        ("pt-BR", "Comandos do Apus"),
        ("ru", "Команды Apus"),
    ] {
        std::fs::write(dir.join("config.toml"), format!("language='{code}'")).unwrap();
        let help = cli(&home).arg("help").output().unwrap();
        assert!(help.status.success());
        let text = String::from_utf8(help.stdout).unwrap();
        assert_eq!(text.lines().next(), Some(title));
        assert!(text.contains("apus split <left|right|top|bottom>"));
        let err = cli(&home).args(["split", "bad"]).output().unwrap();
        assert!(!err.status.success());
        assert!(String::from_utf8(err.stderr).unwrap().contains(&text));
    }
}

#[test]
fn auto_uses_first_nonempty_locale_and_falls_back_to_english() {
    let home = tempfile::tempdir().unwrap();
    for (all, messages, expected) in [
        ("", "", "Apus コマンド"),
        ("", "zh_HK.UTF-8", "Apus 指令"),
        ("zh-Hans-TW", "zh_TW", "Apus 命令"),
        ("zh_Hant_CN", "", "Apus 指令"),
        ("pt_PT.UTF-8@euro", "", "Comandos do Apus"),
        ("es-419", "", "Comandos de Apus"),
        ("C", "fr", "Apus commands:"),
        ("xx_YY", "", "Apus commands:"),
    ] {
        let result = cli(&home)
            .env("LC_ALL", all)
            .env("LC_MESSAGES", messages)
            .arg("--help")
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(
            String::from_utf8(result.stdout).unwrap().lines().next(),
            Some(expected)
        );
    }
}

#[test]
fn reloading_language_keeps_last_valid_setting_on_error() {
    use apus::config::{Language, Loader};
    let dir = tempfile::tempdir().unwrap();
    let mut loader = Loader::default();
    let mut config = (*apus::config::get()).clone();
    for (tag, expected, invalid) in [
        ("zh_TW", Language::TraditionalChinese, false),
        ("fr-CA", Language::French, false),
        ("fr-invalid", Language::French, true),
        ("de", Language::German, false),
    ] {
        std::fs::write(dir.path().join("config.toml"), format!("language='{tag}'")).unwrap();
        loader.invalidate_main();
        config = loader.load(dir.path(), &config);
        assert_eq!(config.language, expected);
        assert_eq!(!config.errors.is_empty(), invalid);
    }
}

#[test]
fn cached_theme_errors_follow_the_selected_language() {
    use apus::config::{Loader, get};
    let dir = tempfile::tempdir().unwrap();
    let themes = dir.path().join("themes");
    std::fs::create_dir(&themes).unwrap();
    std::fs::write(themes.join("bad.toml"), "[colors]\nbar = 'oops'").unwrap();
    std::fs::write(themes.join("wide.toml"), "cell_width=25").unwrap();
    let mut loader = Loader::default();
    let mut config = (*get()).clone();
    for tag in [
        "en", "zh-CN", "zh-TW", "ja", "ko", "es", "fr", "de", "pt-BR", "ru",
    ] {
        std::fs::write(dir.path().join("config.toml"), format!("language='{tag}'")).unwrap();
        loader.invalidate_main();
        config = loader.load(dir.path(), &config);
        let m = config.language.messages();
        assert_eq!(config.errors.len(), 2);
        assert!(config.errors[0].contains(m.color), "{:?}", config.errors);
        assert!(config.errors[0].contains(&format!("{} 2", m.line)));
        assert!(config.errors[1].contains(m.width));
    }
}

#[test]
fn invalid_settings_use_one_language_for_details_and_summary() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("apus");
    std::fs::create_dir(&dir).unwrap();
    for setting in ["show_tabs=0", "show_tabs=", "show_tab=true"] {
        std::fs::write(dir.join("config.toml"), format!("language='de'\n{setting}")).unwrap();
        let result = cli(&home).arg("--check-config").output().unwrap();
        assert_eq!(result.status.code(), Some(1));
        let errors = String::from_utf8(result.stderr).unwrap();
        assert!(errors.contains("Zeile 2"), "{errors}");
        assert!(errors.contains("Konfigurationsfehler: 1"), "{errors}");
    }
}

#[test]
fn translated_readmes_keep_the_same_sections_examples_and_measurements() {
    use std::{fs, path::Path};
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let english = fs::read_to_string(root.join("README.md")).unwrap();
    fn structure(doc: &str) -> Vec<&str> {
        let mut code = false;
        doc.lines()
            .filter_map(|line| {
                if line.starts_with("```") {
                    code = !code;
                    return Some(line);
                }
                if code {
                    return (!line.starts_with('#')).then_some(line);
                }
                if line.starts_with("##") {
                    return line.split_whitespace().next();
                }
                // Measurement rows are identified by their two numeric results.
                if let Some(rest) = line.strip_prefix("| ")
                    && let Some((_, results)) = rest.split_once(" | ")
                    && results.starts_with(|ch: char| ch.is_ascii_digit())
                    && results
                        .split_once(" | ")
                        .is_some_and(|(_, last)| last.starts_with(|ch: char| ch.is_ascii_digit()))
                {
                    return Some(results);
                }
                None
            })
            .collect()
    }
    for tag in [
        "zh-CN", "zh-TW", "ja", "ko", "es", "fr", "de", "pt-BR", "ru",
    ] {
        let file = format!("docs/i18n/README.{tag}.md");
        assert!(english.contains(&format!("]({file})")));
        let translated = fs::read_to_string(root.join(&file)).unwrap();
        assert!(translated.contains("](../../README.md)"));
        assert_eq!(structure(&translated), structure(&english), "{file}");
    }
}
