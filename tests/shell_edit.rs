//! Exercise the shell bindings and the terminal parser together on a real PTY.
#[path = "../src/shell.rs"]
pub mod shell;

use alacritty_terminal::{
    Term,
    event::{VoidListener, WindowSize},
    index::{Column, Point, Side},
    selection::{Selection, SelectionType},
    term::test::TermSize,
    tty,
    vte::ansi::Processor,
};
use std::{
    io::{ErrorKind, Read, Write},
    time::{Duration, Instant},
};

#[test]
#[ignore = "requires interactive bash, fish 4.x and zsh"]
fn paste_copy_and_delete_in_nested_shells() {
    for cols in [99, 100, 101] {
        check_shells(cols);
    }
}

fn check_shells(cols: usize) {
    let home = tempfile::tempdir().unwrap();
    if cols == 100 {
        std::fs::write(
            home.path().join(".zshrc"),
            "autoload -Uz compinit; compinit -i -D\n",
        )
        .unwrap();
    }
    let mut options = tty::Options {
        shell: Some(tty::Shell::new("bash".into(), vec!["--norc".into()])),
        ..Default::default()
    };
    let _hooks = shell::install(&mut options.env).unwrap();
    options.env.remove("APUS_ZDOTDIR");
    for (k, v) in [
        ("HOME", home.path().to_str().unwrap()),
        ("XDG_CONFIG_HOME", home.path().to_str().unwrap()),
        ("APUS_EXE", env!("CARGO_BIN_EXE_apus")),
        ("APUS_SOCKET", ""),
        ("LC_ALL", "C.UTF-8"),
        ("TERM", "xterm-256color"),
        ("PS1", "> "),
        ("fish_history", ""),
    ] {
        options.env.insert(k.into(), v.into());
    }
    let pty = tty::new(
        &options,
        WindowSize {
            num_lines: 24,
            num_cols: cols as u16,
            cell_width: 10,
            cell_height: 22,
        },
        0,
    )
    .unwrap();
    let mut fd = pty.file();
    let mut term = Term::new(Default::default(), &TermSize::new(cols, 24), VoidListener);
    term.track_shell(fd.try_clone().unwrap());
    let mut parser: Processor = Default::default();
    let mut interact = |keys: &str, ready: &str| {
        fd.write_all(keys.as_bytes()).unwrap();
        let start = Instant::now();
        let mut last = start;
        let mut output = String::new();
        let mut buf = [0; 8192];
        loop {
            match fd.read(&mut buf) {
                Ok(0) => panic!("PTY closed: {output:?}"),
                Ok(n) => {
                    last = Instant::now();
                    parser.advance(&mut term, &buf[..n]);
                    let chunk = String::from_utf8_lossy(&buf[..n]);
                    if chunk.contains("\x1b[6n") {
                        fd.write_all(b"\x1b[1;1R").unwrap();
                    }
                    if chunk.contains("\x1b[0c") {
                        fd.write_all(b"\x1b[?1;2c").unwrap();
                    }
                    output.push_str(&chunk);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if output.contains(ready) && last.elapsed() > Duration::from_millis(80) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
            assert!(start.elapsed() < Duration::from_secs(5), "{output:?}");
        }
        let layout = term.shell_layout();
        let grid = layout.as_ref().unwrap_or_else(|| term.grid());
        let line = grid.cursor.point.line;
        let mut first = line;
        while first.0 > 0
            && grid[first - 1i32][Column(cols - 1)]
                .flags
                .contains(alacritty_terminal::term::cell::Flags::WRAPLINE)
        {
            first -= 1;
        }
        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(first, Column(0)),
            Side::Left,
        );
        selection.update(Point::new(line, Column(cols - 1)), Side::Right);
        term.selection = Some(selection);
        term.selection_to_string().unwrap()
    };
    for command in ["", "fish\r", "zsh\r", "exit\r"] {
        interact(command, "\x1b[?2004h");
        if cols == 99 || (cols == 100 && command == "zsh\r") {
            interact("apus he\t\r", "Apus commands:");
            interact("apus th\tli\t\r", "midnight");
            for keys in ["apus theme pa\t\r", "apus sp\tri\t\r", "apus ta\tn\t\r"] {
                interact(keys, "run this command inside Apus");
            }
        }
        if command.is_empty() {
            let family = "👨‍👩‍👧‍👦";
            for count in 1..=3 {
                let line = interact(&format!("\x1b[200~{family}\x1b[201~"), family);
                assert_eq!(line.trim_end(), format!("> {}", family.repeat(count)));
            }
            let line = interact("x", "x");
            assert_eq!(line.trim_end(), format!("> {}x", family.repeat(3)));
            let line = interact("\x7f\x7f\x7f\x7f", "");
            assert_eq!(line.trim_end(), ">");
            let burst = format!("\x1b[200~{family}\x1b[201~").repeat(125);
            let line = interact(&burst, family);
            assert_eq!(line.trim_end(), format!("> {}", family.repeat(125)));
            interact("\x15", "");
        }
        if command != "exit\r" {
            let family = "👨‍👩‍👧‍👦";
            let count = 53;
            let pasted = format!("\x1b[200~{}\x1b[201~", family.repeat(count));
            let line = interact(&pasted, family);
            assert!(
                line.trim_end().ends_with(&family.repeat(count)),
                "{command:?}: {line:?}"
            );
            let line = interact("\x7f\x7f\x7f", "");
            assert!(
                line.trim_end().ends_with(&family.repeat(count - 3)),
                "{command:?}: {line:?}"
            );
            interact("\x15", "");
        }
        for key in ["\x7f", "\x01\x1b[C\x1b[3~"] {
            let line = interact("\x1b[200~中👩🏽‍💻\x1b[201~", "👩🏽‍💻");
            assert!(line.trim_end().ends_with("中👩🏽‍💻"), "{command:?} {line:?}");
            let line = interact(key, "");
            assert!(
                line.trim_end().ends_with('中'),
                "{command:?} {key:?} {line:?}"
            );
            interact("\x05\x15", "");
        }
    }
}
