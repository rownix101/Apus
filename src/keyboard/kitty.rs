use super::codes::{extended, keypad, pc101};
use super::*;
use alacritty_terminal::term::TermMode as Mode;
use std::fmt::Write;
use winit::keyboard::NativeKey;
use winit::{event::KeyEvent, platform::modifier_supplement::KeyEventExtModifierSupplement};

use super::locks::{CAPS, NUM};

// winit reports aggregate modifiers separately from key events. Remember both
// sides so releasing one Ctrl while the other is down keeps the Ctrl bit.
#[derive(Default)]
pub struct KeyboardState {
    held: [u8; 2],
    locks: u8,
    synced: bool,
}

fn modifier_key(key: &Key<&str>, physical: PhysicalKey) -> Option<(u32, usize, u8)> {
    use NamedKey::*;
    let right = matches!(
        physical,
        PhysicalKey::Code(
            KeyCode::ShiftRight | KeyCode::ControlRight | KeyCode::AltRight | KeyCode::SuperRight
        )
    );
    let (offset, bit, right) = match key {
        Key::Named(Shift) => (0, 1, right),
        Key::Named(Control) => (1, 4, right),
        Key::Named(Alt) => (2, 2, right),
        Key::Named(Super) => (3, 8, right),
        Key::Named(Hyper) => (4, 16, right),
        Key::Named(Meta) => (5, 32, right),
        Key::Unidentified(NativeKey::Xkb(sym @ (0xffe7 | 0xffe8))) => (5, 32, *sym == 0xffe8),
        _ => return None,
    };
    Some((
        57441 + offset + 6 * u32::from(right),
        usize::from(right),
        bit,
    ))
}

impl KeyboardState {
    pub fn sync_locks(&mut self, mask: u32) {
        self.locks = super::locks::from_xkb(mask);
        self.synced = true;
    }

    pub fn needs_sync(&self) -> bool {
        !self.synced
    }

    pub fn blur(&mut self) {
        self.synced = false;
        self.held = [0; 2];
    }
    pub fn update(&mut self, event: &KeyEvent, mods: ModifiersState) {
        if event.repeat {
            return;
        }
        self.track(
            event.logical_key.as_ref(),
            event.physical_key,
            event.state.is_pressed(),
            mods,
        );
    }
    fn track(&mut self, key: Key<&str>, physical: PhysicalKey, down: bool, mods: ModifiersState) {
        if let Some((_, side, bit)) = modifier_key(&key, physical) {
            if down {
                self.held[side] |= bit;
            } else {
                self.held[side] &= !bit;
            }
        }
        if !down {
            return;
        }
        // Only infer locks from text if native focus synchronization was unavailable.
        match key {
            Key::Named(NamedKey::CapsLock) => self.locks ^= CAPS,
            Key::Named(NamedKey::NumLock) => self.locks ^= NUM,
            _ if self.synced => {}
            Key::Character(c)
                if c.len() == 1
                    && c.as_bytes()[0].is_ascii_alphabetic()
                    && pc101(physical).is_some_and(|p| p.is_ascii_alphabetic()) =>
            {
                let caps = c.as_bytes()[0].is_ascii_uppercase() != mods.shift_key();
                self.locks = (self.locks & !CAPS) | (u8::from(caps) * CAPS);
            }
            _ if !mods.shift_key()
                && keypad(&key, physical)
                    .is_some_and(|(code, _)| matches!(code,57399..=57409|57417..=57427)) =>
            {
                self.locks =
                    (self.locks & !NUM) | (u8::from(matches!(key, Key::Character(_))) * NUM);
            }
            _ => {}
        }
    }
    fn bits(&self) -> u8 {
        self.held[0] | self.held[1] | self.locks
    }
}

fn append_text(out: &mut String, text: &str) {
    for (i, ch) in text.chars().filter(|c| !c.is_control()).enumerate() {
        write!(out, "{}{}", if i == 0 { ';' } else { ':' }, ch as u32).unwrap();
    }
}

pub fn ime_commit(text: String, mode: Mode) -> Option<String> {
    if !mode.contains(Mode::REPORT_ALL_KEYS_AS_ESC) {
        return Some(text);
    }
    if !mode.contains(Mode::REPORT_ASSOCIATED_TEXT) || !text.chars().any(|c| !c.is_control()) {
        return None;
    }
    let mut out = String::from("\x1b[0;");
    append_text(&mut out, &text);
    out.push('u');
    Some(out)
}

// Release events only belong to keys sent as CSI, never to plain text or UI shortcuts.
pub fn tracks_release(text: &str, mode: Mode) -> bool {
    mode.contains(Mode::REPORT_EVENT_TYPES) && text.starts_with("\x1b[")
}

pub fn encode_event(
    event: &KeyEvent,
    mods: ModifiersState,
    mode: Mode,
    state: &KeyboardState,
) -> Option<String> {
    let app = mode.contains(Mode::APP_CURSOR);
    if !mode.intersects(Mode::KITTY_KEYBOARD_PROTOCOL) {
        return event
            .state
            .is_pressed()
            .then(|| encode(event.logical_key.as_ref(), event.text.as_deref(), mods, app))?;
    }
    let kind = if !event.state.is_pressed() {
        3
    } else if event.repeat {
        2
    } else {
        1
    };
    let base = event.key_without_modifiers();
    KittyKey {
        key: event.logical_key.as_ref(),
        base: base.as_ref(),
        physical: event.physical_key,
        extra: state.bits(),
        text: event.text.as_deref(),
        mods,
        kind,
    }
    .encode(mode)
}

struct KittyKey<'a> {
    key: Key<&'a str>,
    base: Key<&'a str>,
    physical: PhysicalKey,
    text: Option<&'a str>,
    mods: ModifiersState,
    kind: u8,
    extra: u8,
}

impl KittyKey<'_> {
    fn encode(self, mode: Mode) -> Option<String> {
        use NamedKey::*;

        let Self {
            key,
            base,
            physical,
            text,
            mods,
            kind,
            extra,
        } = self;
        let all = mode.contains(Mode::REPORT_ALL_KEYS_AS_ESC);
        let disambiguate = all || mode.contains(Mode::DISAMBIGUATE_ESC_CODES);
        let events = mode.contains(Mode::REPORT_EVENT_TYPES);
        if kind == 3 && !events {
            return None;
        }
        let modified = extra & 0x3e != 0
            || mods
                .intersects(ModifiersState::ALT | ModifiersState::CONTROL | ModifiersState::SUPER);
        let legacy = || {
            if kind == 3 {
                None
            } else {
                encode(key.clone(), text, mods, mode.contains(Mode::APP_CURSOR))
            }
        };
        let mut bits = u8::from(mods.shift_key())
            | (2 * u8::from(mods.alt_key()))
            | (4 * u8::from(mods.control_key()))
            | (8 * u8::from(mods.super_key()))
            | extra;
        let mut shifted = None;
        let mut layout = None;
        let pad = keypad(&key, physical);
        let (code, suffix) = if let Some((code, _, bit)) = modifier_key(&key, physical) {
            if !all {
                return None;
            }
            // The aggregate state may still describe the instant before this event.
            bits = (bits & !bit) | if kind == 3 { extra & bit } else { bit };
            (code, 'u')
        } else if disambiguate
            && let Some(pair) = pad
            && (all || modified || kind == 3 || !matches!(key, Key::Character(_)))
        {
            pair
        } else {
            match &key {
                Key::Character(c) if all || (disambiguate && (modified || kind == 3)) => {
                    let unshifted = match base {
                        Key::Character(s) => s,
                        _ => c,
                    };
                    let Some(ch) = unshifted.chars().next() else {
                        return legacy();
                    };
                    if mods.shift_key() && mode.contains(Mode::REPORT_ALTERNATE_KEYS) {
                        shifted = c.chars().next().filter(|v| *v != ch);
                    }
                    if mode.contains(Mode::REPORT_ALTERNATE_KEYS) {
                        layout = pc101(physical).filter(|v| *v != ch);
                    }
                    (ch as u32, 'u')
                }
                Key::Named(Space) if all || (disambiguate && (modified || kind == 3)) => (32, 'u'),
                Key::Named(Escape) if disambiguate => (27, 'u'),
                Key::Named(Enter | Tab | Backspace)
                    if all || (disambiguate && !mods.is_empty() && kind != 3) =>
                {
                    (
                        match key {
                            Key::Named(Enter) => 13,
                            Key::Named(Tab) => 9,
                            _ => 127,
                        },
                        'u',
                    )
                }
                Key::Named(CapsLock) if all => (57358, 'u'),
                Key::Named(NumLock) if all => (57360, 'u'),
                Key::Named(AltGraph) if all => (57453, 'u'),
                Key::Unidentified(NativeKey::Xkb(0xfe11)) if all => (57454, 'u'),
                Key::Unidentified(_) | Key::Dead(_) if all => {
                    if kind == 3 {
                        return None;
                    }
                    return ime_commit(text?.to_owned(), mode);
                }
                Key::Named(k) if disambiguate || events => match k {
                    ArrowUp => (1, 'A'),
                    ArrowDown => (1, 'B'),
                    ArrowRight => (1, 'C'),
                    ArrowLeft => (1, 'D'),
                    Home => (1, 'H'),
                    End => (1, 'F'),
                    F1 => (1, 'P'),
                    F2 => (1, 'Q'),
                    F3 => (13, '~'),
                    F4 => (1, 'S'),
                    Insert => (2, '~'),
                    Delete => (3, '~'),
                    PageUp => (5, '~'),
                    PageDown => (6, '~'),
                    F5 => (15, '~'),
                    F6 => (17, '~'),
                    F7 => (18, '~'),
                    F8 => (19, '~'),
                    F9 => (20, '~'),
                    F10 => (21, '~'),
                    F11 => (23, '~'),
                    F12 => (24, '~'),
                    _ => match extended(*k) {
                        Some(code) => (code, 'u'),
                        None => return legacy(),
                    },
                },
                _ => return legacy(),
            }
        };
        let modifier = 1 + u16::from(bits);
        let mut out = String::from("\x1b[");
        if code != 1 || suffix == 'u' || modifier != 1 || (events && kind != 1) {
            write!(out, "{code}").unwrap();
        }
        if let Some(ch) = shifted {
            write!(out, ":{}", ch as u32).unwrap();
        }
        if let Some(ch) = layout {
            if shifted.is_none() {
                out.push(':');
            }
            write!(out, ":{}", ch as u32).unwrap();
        }
        let associated = text.filter(|s| {
            all && mode.contains(Mode::REPORT_ASSOCIATED_TEXT)
                && kind != 3
                && !modified
                && s.chars().any(|c| !c.is_control())
        });
        if modifier != 1 || (events && kind != 1) || associated.is_some() {
            write!(out, ";{modifier}").unwrap();
            if events && kind != 1 {
                write!(out, ":{kind}").unwrap();
            }
        }
        if let Some(s) = associated {
            append_text(&mut out, s);
        }
        out.push(suffix);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ModifiersState as M;
    use NamedKey::*;
    use alacritty_terminal::vte::ansi::KeyboardModes;
    const ALL: Mode = Mode::KITTY_KEYBOARD_PROTOCOL;

    fn input(key: Key<&str>, code: KeyCode) -> KittyKey<'_> {
        KittyKey {
            base: key.clone(),
            key,
            physical: PhysicalKey::Code(code),
            mods: M::empty(),
            extra: 0,
            kind: 1,
            text: None,
        }
    }

    #[test]
    fn kitty_progressive_encoding() {
        let ctrl_i = |kind| KittyKey {
            key: Key::Character("i"),
            base: Key::Character("i"),
            physical: PhysicalKey::Code(KeyCode::KeyI),
            text: Some("i"),
            mods: M::CONTROL,
            extra: 0,
            kind,
        };
        let dis = Mode::DISAMBIGUATE_ESC_CODES;
        let events = dis | Mode::REPORT_EVENT_TYPES;
        assert_eq!(ctrl_i(1).encode(Mode::empty()).unwrap(), "\t");
        assert_eq!(ctrl_i(1).encode(dis).unwrap(), "\x1b[105;5u");
        assert_eq!(ctrl_i(2).encode(events).unwrap(), "\x1b[105;5:2u");
        assert_eq!(ctrl_i(3).encode(events).unwrap(), "\x1b[105;5:3u");
        assert_eq!(ctrl_i(3).encode(dis), None);
        for (key, expected) in [
            (Escape, "\x1b[27u"),
            (Tab, "\t"),
            (Enter, "\r"),
            (Backspace, "\x7f"),
            (ArrowUp, "\x1b[A"),
            (F3, "\x1b[13~"),
        ] {
            let input = KittyKey {
                key: Key::Named(key),
                mods: M::empty(),
                text: None,
                ..ctrl_i(1)
            };
            assert_eq!(input.encode(dis).unwrap(), expected);
        }
        let shifted = KittyKey {
            key: Key::Character("I"),
            text: Some("I"),
            mods: M::SHIFT,
            ..ctrl_i(1)
        };
        assert_eq!(
            shifted.encode(Mode::KITTY_KEYBOARD_PROTOCOL).unwrap(),
            "\x1b[105:73;2;73u"
        );
    }

    #[test]
    fn all_32_flag_combinations() {
        for flags in 0..32 {
            let mode = Mode::from(KeyboardModes::from_bits_retain(flags));
            let all = flags & 8 != 0;
            let events = flags & 2 != 0;
            let alternate = flags & 4 != 0;
            let associated = flags & 16 != 0;
            let shifted = |kind| KittyKey {
                key: Key::Character("A"),
                mods: M::SHIFT,
                text: Some("A"),
                kind,
                ..input(Key::Character("a"), KeyCode::KeyA)
            };
            let pressed = shifted(1).encode(mode).unwrap();
            for kind in 1..=3 {
                let expected = if kind == 3 && (!events || !all) {
                    None
                } else if !all {
                    Some("A".to_owned())
                } else {
                    let key = if alternate { "97:65" } else { "97" };
                    let event = match (events, kind) {
                        (true, 2) => ":2",
                        (true, 3) => ":3",
                        _ => "",
                    };
                    let text = if associated && kind != 3 { ";65" } else { "" };
                    Some(format!("\x1b[{key};2{event}{text}u"))
                };
                let actual = if kind == 3 && !tracks_release(&pressed, mode) {
                    None
                } else {
                    shifted(kind).encode(mode)
                };
                assert_eq!(actual, expected, "flags {flags}, event {kind}");
            }
            let esc = input(Key::Named(Escape), KeyCode::Escape);
            assert_eq!(
                esc.encode(mode).unwrap(),
                if all || flags & 1 != 0 {
                    "\x1b[27u"
                } else {
                    "\x1b"
                }
            );
        }
    }

    #[test]
    fn alternate_layout_with_and_without_shift() {
        let key = || input(Key::Character("с"), KeyCode::KeyC);
        let ctrl = KittyKey {
            mods: M::CONTROL,
            ..key()
        };
        assert_eq!(ctrl.encode(ALL).unwrap(), "\x1b[1089::99;5u");
        let upper = KittyKey {
            key: Key::Character("С"),
            mods: M::SHIFT,
            text: Some("С"),
            ..key()
        };
        assert_eq!(upper.encode(ALL).unwrap(), "\x1b[1089:1057:99;2;1057u");
    }

    #[test]
    fn modifier_sides_and_locks() {
        let mut state = KeyboardState::default();
        for (physical, down, expected) in [
            (KeyCode::ControlLeft, true, "\x1b[57442;5u"),
            (KeyCode::ControlRight, true, "\x1b[57448;5u"),
            (KeyCode::ControlLeft, false, "\x1b[57442;5:3u"),
            (KeyCode::ControlRight, false, "\x1b[57448;1:3u"),
        ] {
            let mut k = input(Key::Named(Control), physical);
            state.track(k.key.clone(), k.physical, down, M::CONTROL);
            k.extra = state.bits();
            k.kind = if down { 1 } else { 3 };
            k.mods = M::CONTROL;
            assert_eq!(k.encode(ALL).unwrap(), expected);
        }
        for (key, physical, expected) in [
            (Alt, KeyCode::AltRight, "\x1b[57449;3u"),
            (Super, KeyCode::SuperLeft, "\x1b[57444;9u"),
            (Hyper, KeyCode::Hyper, "\x1b[57445;17u"),
            (Meta, KeyCode::Meta, "\x1b[57446;33u"),
            (AltGraph, KeyCode::AltRight, "\x1b[57453u"),
        ] {
            assert_eq!(
                input(Key::Named(key), physical).encode(ALL).unwrap(),
                expected
            );
        }
        for (key, code) in [(CapsLock, KeyCode::CapsLock), (NumLock, KeyCode::NumLock)] {
            state.track(Key::Named(key), PhysicalKey::Code(code), true, M::empty());
        }
        state.blur();
        assert_eq!(state.bits(), 192);
        let k = KittyKey {
            extra: 255,
            ..input(Key::Named(ArrowUp), KeyCode::ArrowUp)
        };
        assert_eq!(k.encode(ALL).unwrap(), "\x1b[1;256A");
    }

    #[test]
    fn keypad_navigation_function_and_media_keys() {
        for (key, physical, expected) in [
            (Key::Named(Enter), KeyCode::NumpadEnter, "\x1b[57414u"),
            (Key::Character("1"), KeyCode::Numpad1, "\x1b[57400u"),
            (Key::Named(End), KeyCode::Numpad1, "\x1b[57424u"),
            (
                Key::Unidentified(NativeKey::Xkb(0xff9d)),
                KeyCode::Numpad5,
                "\x1b[57427~",
            ),
            (Key::Named(F13), KeyCode::F13, "\x1b[57376u"),
            (Key::Named(F35), KeyCode::F35, "\x1b[57398u"),
            (
                Key::Named(MediaPlayPause),
                KeyCode::MediaPlayPause,
                "\x1b[57430u",
            ),
            (
                Key::Named(AudioVolumeMute),
                KeyCode::AudioVolumeMute,
                "\x1b[57440u",
            ),
        ] {
            assert_eq!(input(key, physical).encode(ALL).unwrap(), expected);
        }
    }

    #[test]
    fn unicode_associated_text_and_ime() {
        let k = KittyKey {
            text: Some("e\u{301}"),
            ..input(Key::Character("e"), KeyCode::KeyE)
        };
        assert_eq!(k.encode(ALL).unwrap(), "\x1b[101;1;101:769u");
        let ctrl = KittyKey {
            text: Some("c"),
            mods: M::CONTROL,
            ..input(Key::Character("c"), KeyCode::KeyC)
        };
        assert_eq!(ctrl.encode(ALL).unwrap(), "\x1b[99;5u");
        assert_eq!(
            ime_commit("中\n\u{85}😀".into(), ALL).unwrap(),
            "\x1b[0;;20013:128512u"
        );
        assert_eq!(ime_commit("中".into(), Mode::REPORT_ALL_KEYS_AS_ESC), None);
        assert_eq!(ime_commit("中".into(), Mode::empty()).unwrap(), "中");
    }

    #[test]
    fn disambiguation_preserves_plain_text_and_legacy_exceptions() {
        let mode = Mode::DISAMBIGUATE_ESC_CODES | Mode::REPORT_EVENT_TYPES;
        for (mods, expected) in [
            (M::ALT, 3),
            (M::CONTROL, 5),
            (M::ALT | M::CONTROL, 7),
            (M::ALT | M::SHIFT, 4),
        ] {
            let k = KittyKey {
                mods,
                ..input(Key::Character("["), KeyCode::BracketLeft)
            };
            assert_eq!(k.encode(mode).unwrap(), format!("\x1b[91;{expected}u"));
        }
        for (key, code) in [
            (Enter, KeyCode::Enter),
            (Tab, KeyCode::Tab),
            (Backspace, KeyCode::Backspace),
        ] {
            let k = KittyKey {
                kind: 3,
                mods: M::CONTROL,
                ..input(Key::Named(key), code)
            };
            assert_eq!(k.encode(mode), None);
        }
        let k = KittyKey {
            text: Some("1"),
            ..input(Key::Character("1"), KeyCode::Numpad1)
        };
        assert_eq!(k.encode(mode).unwrap(), "1");
        assert_eq!(
            input(Key::Named(ArrowLeft), KeyCode::Numpad4)
                .encode(mode)
                .unwrap(),
            "\x1b[57417u"
        );
    }

    #[test]
    fn refocus_replaces_both_locks_before_first_non_text_key() {
        let mut state = KeyboardState::default();
        for (mask, expected) in [
            (0x02, "\x1b[1;65A"),
            (0x12, "\x1b[1;193A"),
            (0x10, "\x1b[1;129A"),
            (0x00, "\x1b[A"),
        ] {
            assert!(state.needs_sync());
            // Other XKB bits must not leak into the Kitty modifier field.
            state.sync_locks(mask | 0xed);
            assert!(!state.needs_sync());
            let arrow = KittyKey {
                extra: state.bits(),
                ..input(Key::Named(ArrowUp), KeyCode::ArrowUp)
            };
            assert_eq!(arrow.encode(ALL).unwrap(), expected);
            state.blur();
        }
    }

    #[test]
    fn lock_key_immediately_after_refocus_toggles_once() {
        let mut state = KeyboardState::default();
        state.sync_locks(0x12);
        for (key, code, expected) in [
            (NumLock, KeyCode::NumLock, CAPS),
            (CapsLock, KeyCode::CapsLock, 0),
        ] {
            for down in [true, false] {
                state.track(Key::Named(key), PhysicalKey::Code(code), down, M::empty());
                assert_eq!(state.bits(), expected);
            }
        }
        // A remapped letter or keypad key cannot override native state.
        state.track(
            Key::Character("A"),
            PhysicalKey::Code(KeyCode::KeyA),
            true,
            M::empty(),
        );
        state.track(
            Key::Character("1"),
            PhysicalKey::Code(KeyCode::Numpad1),
            true,
            M::empty(),
        );
        assert_eq!(state.bits(), 0);
    }
}
