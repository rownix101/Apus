//! Session-local shell startup hooks inherited by nested interactive shells.
use std::{
    collections::HashMap,
    env, fs,
    io::{self, Read},
    path::PathBuf,
};
use unicode_segmentation::UnicodeSegmentation;

pub fn install(vars: &mut HashMap<String, String>) -> io::Result<tempfile::TempDir> {
    // Keep the parent private too: a detached child may outlive our tempdir.
    let parent = env::var_os("XDG_RUNTIME_DIR")
        .or_else(|| env::var_os("HOME"))
        .ok_or_else(|| io::Error::other(apus::config::messages().runtime))?;
    let dir = tempfile::Builder::new()
        .prefix(".apus-")
        .tempdir_in(parent)?;
    let root = dir.path();
    let vendor = root.join("fish/vendor_conf.d");
    fs::create_dir_all(&vendor)?;
    fs::write(vendor.join("apus-emoji.fish"), include_str!("emoji.fish"))?;
    fs::write(root.join(".zshenv"), include_str!("emoji.zsh"))?;
    fs::write(root.join("emoji.bash"), include_str!("emoji.bash"))?;
    let utf8 = |p: PathBuf| {
        p.into_os_string()
            .into_string()
            .map_err(|_| io::Error::other(apus::config::messages().path))
    };
    let path = utf8(root.to_owned())?;
    vars.insert("APUS_EXE".into(), utf8(env::current_exe()?)?);
    vars.insert("APUS_HOOKS".into(), path.clone());
    let data = env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    vars.insert("XDG_DATA_DIRS".into(), format!("{data}:{path}"));
    // An Apus launched from another Apus must not source the outer hook
    // as the user's .zshenv (that would recurse).
    let mut original = env::var("ZDOTDIR").unwrap_or_default();
    if env::var("APUS_HOOKS").as_ref() == Ok(&original) {
        original = env::var("APUS_ZDOTDIR").unwrap_or_default();
    }
    vars.insert("APUS_ZDOTDIR".into(), original);
    vars.insert("ZDOTDIR".into(), path);
    let mut prompt = env::var("PROMPT_COMMAND").unwrap_or_default();
    prompt.push_str("\n[[ -n ${__apus_bound-} || ! -r $APUS_HOOKS/emoji.bash ]] || source \"$APUS_HOOKS/emoji.bash\"");
    vars.insert("PROMPT_COMMAND".into(), prompt);
    Ok(dir)
}

// Bash and ZLE index by characters. Keep the command itself off argv.
fn span(text: &str, pos: usize) -> Option<(usize, usize)> {
    let mut first = 0;
    for cluster in text.graphemes(true) {
        let end = first + cluster.chars().count();
        if pos < end {
            return Some((first, end));
        }
        first = end;
    }
    None
}

pub fn print_span() -> io::Result<()> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text)?;
    let (first, end) = env::args()
        .nth(2)
        .and_then(|s| s.parse().ok())
        .and_then(|pos| span(&text, pos))
        .ok_or_else(|| io::Error::other(apus::config::messages().cursor))?;
    println!("{first} {end}");
    Ok(())
}

#[test]
fn adjacent_clusters() {
    let text = "中👩🏽‍💻🇨🇳❤️1️⃣";
    for (start, end) in [(0, 1), (1, 5), (5, 7), (7, 9), (9, 12)] {
        for pos in start..end {
            assert_eq!(span(text, pos), Some((start, end)));
        }
    }
    assert_eq!(span(text, 12), None);
}
