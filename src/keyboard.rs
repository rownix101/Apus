use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};

pub fn tab_index(key: PhysicalKey, mods: ModifiersState) -> Option<usize> {
    use KeyCode::*;
    if mods != ModifiersState::ALT {
        return None;
    }
    [
        Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
    ]
    .iter()
    .position(|&code| key == PhysicalKey::Code(code))
}

#[test]
fn numbered_tabs_require_alt_only() {
    use KeyCode::*;
    use PhysicalKey::Code;
    let alt = ModifiersState::ALT;
    assert_eq!(tab_index(Code(Digit1), alt), Some(0));
    assert_eq!(tab_index(Code(Digit5), alt), Some(4));
    assert_eq!(tab_index(Code(Digit9), alt), Some(8));
    assert_eq!(tab_index(Code(Digit0), alt), None);
    assert_eq!(tab_index(Code(Digit1), ModifiersState::empty()), None);
    assert_eq!(tab_index(Code(Digit1), alt | ModifiersState::SHIFT), None);
    assert_eq!(tab_index(Code(Digit1), alt | ModifiersState::CONTROL), None);
}

mod codes;
mod kitty;
mod locks;
pub use kitty::{KeyboardState, encode_event, ime_commit, tracks_release};
pub use locks::X11Locks;

// xterm encodes modifiers inside CSI sequences. Prefix ordinary text with
// ESC for Alt, but never prefix a modified CSI a second time.
pub fn encode(
    key: Key<&str>,
    text: Option<&str>,
    mods: ModifiersState,
    app: bool,
) -> Option<String> {
    use NamedKey::*;
    let ctrl = mods.control_key();
    let alt = mods.alt_key();
    let shift = mods.shift_key();
    let modifier = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let final_key = |suffix: char, ss3: bool| {
        if modifier != 1 {
            format!("\x1b[1;{modifier}{suffix}")
        } else {
            format!("\x1b{}{suffix}", if ss3 { 'O' } else { '[' })
        }
    };
    let tilde = |number: u8| {
        if modifier != 1 {
            format!("\x1b[{number};{modifier}~")
        } else {
            format!("\x1b[{number}~")
        }
    };
    let value = match key {
        Key::Named(k) => match k {
            ArrowUp => return Some(final_key('A', app)),
            ArrowDown => return Some(final_key('B', app)),
            ArrowRight => return Some(final_key('C', app)),
            ArrowLeft => return Some(final_key('D', app)),
            Home => return Some(final_key('H', app)),
            End => return Some(final_key('F', app)),
            F1 => return Some(final_key('P', true)),
            F2 => return Some(final_key('Q', true)),
            F3 => return Some(final_key('R', true)),
            F4 => return Some(final_key('S', true)),
            Insert => return Some(tilde(2)),
            Delete => return Some(tilde(3)),
            PageUp => return Some(tilde(5)),
            PageDown => return Some(tilde(6)),
            F5 => return Some(tilde(15)),
            F6 => return Some(tilde(17)),
            F7 => return Some(tilde(18)),
            F8 => return Some(tilde(19)),
            F9 => return Some(tilde(20)),
            F10 => return Some(tilde(21)),
            F11 => return Some(tilde(23)),
            F12 => return Some(tilde(24)),
            Enter => "\r",
            Backspace if ctrl => "\x08",
            Backspace => "\x7f",
            Escape => "\x1b",
            Space if ctrl => "\0",
            Space => " ",
            Tab if shift => "\x1b[Z",
            Tab => "\t",
            _ => return None,
        }
        .to_owned(),
        Key::Character(c) if ctrl && c.len() == 1 => (match c.as_bytes()[0] {
            b'2' | b' ' => 0,
            b'3'..=b'7' => c.as_bytes()[0] - b'3' + 27,
            b'8' | b'?' => 127,
            b'/' => 31,
            b'@'..=b'_' | b'a'..=b'z' => c.as_bytes()[0] & 31,
            other => other,
        } as char)
            .to_string(),
        _ => text?.to_owned(),
    };
    Some(if alt { format!("\x1b{value}") } else { value })
}

#[test]
fn modified_sequences() {
    use ModifiersState as M;
    use NamedKey::*;
    for (key, mods, app, expected) in [
        (ArrowLeft, M::empty(), true, "\x1bOD"),
        (ArrowLeft, M::CONTROL, true, "\x1b[1;5D"),
        (Home, M::ALT | M::SHIFT, false, "\x1b[1;4H"),
        (F1, M::empty(), false, "\x1bOP"),
        (F4, M::SHIFT, false, "\x1b[1;2S"),
        (F12, M::ALT | M::CONTROL, false, "\x1b[24;7~"),
        (Delete, M::CONTROL, false, "\x1b[3;5~"),
        (Tab, M::SHIFT, false, "\x1b[Z"),
    ] {
        assert_eq!(
            encode(Key::Named(key), None, mods, app).as_deref(),
            Some(expected)
        );
    }
    for (key, expected) in [
        ("c", "\x03"),
        ("2", "\0"),
        ("1", "1"),
        ("/", "\x1f"),
        ("?", "\x7f"),
    ] {
        assert_eq!(
            encode(Key::Character(key), None, M::CONTROL, false).as_deref(),
            Some(expected)
        );
    }
}

#[test]
#[ignore = "requires fish 4.x"]
fn fish_deletes_one_emoji_from_the_edit_buffer() {
    let check = r#"
        # Simulate bindings installed after -C, as in an interactive session.
        bind --user delete '_autopair_dispatch set_line' delete-char '_autopair_dispatch deletion'
        bind --preset -M insert backspace backward-delete-char
        emit fish_prompt
        emit fish_prompt
        bind --user delete | string match -q "bind delete '_autopair_dispatch set_line' '__apus_delete_emoji delete-char' '_autopair_dispatch deletion'"; or exit 7
        bind --preset -M insert backspace | string match -q '*__apus_delete_emoji backward-delete-char*'; or exit 8
        for emoji in 👨‍👩‍👧‍👦 👩🏽‍💻 🇨🇳 👍🏽 ❤️ 1️⃣
            for action in backward-delete-char delete-char
                commandline -r -- "a $emoji b"
                set -l pos 2
                if test "$action" = backward-delete-char
                    set pos (math 2 + (string length -- "$emoji"))
                end
                commandline -C $pos
                __apus_delete_emoji $action
                test "$(commandline -b)" = 'a  b'; or exit 1
                test (commandline -C) = 2; or exit 2
            end
        end
        commandline -r -- "🇨🇳👩🏽‍💻❤️"
        commandline -C 4
        __apus_delete_emoji backward-delete-char
        test "$(commandline -b)" = '🇨🇳❤️'; or exit 9
        test (commandline -C) = 2; or exit 10
        commandline -r -- "👨‍👩‍👧‍👦"
        commandline -C 7
        __apus_delete_emoji backward-delete-char
        test -z "$(commandline -b)"; or exit 3
        test (commandline -C) = 0; or exit 4
        bind --user backspace | string match -q '* custom-backspace'; or exit 5
        bind --preset delete | string match -q '*__apus_delete_emoji delete-char*'; or exit 6
    "#;
    let output = std::process::Command::new("fish")
        .args([
            "--no-config",
            "-i",
            "-C",
            "bind backspace custom-backspace",
            "-C",
            include_str!("emoji.fish"),
            "-c",
            check,
        ])
        .env("fish_history", "")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

pub fn paste(text: &str, bracketed: bool) -> String {
    let text = text.replace("\r\n", "\n");
    if bracketed {
        // Clipboard contents must never terminate the paste early.
        format!(
            "\x1b[200~{}\x1b[201~",
            text.replace(['\x1b', '\x03', '\u{9b}'], "")
        )
    } else {
        text.replace('\n', "\r")
    }
}

#[test]
fn paste_keeps_clusters_and_protects_bracketed_input() {
    assert_eq!(
        paste("👩🏽‍💻\r\n🇨🇳\x1b[201~\x03", true),
        "\x1b[200~👩🏽‍💻\n🇨🇳[201~\x1b[201~"
    );
    assert_eq!(paste("a\r\n❤️\nb", false), "a\r❤️\rb");
}
