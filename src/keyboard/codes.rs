// Kitty functional keys and PC-101 layout. See https://sw.kovidgoyal.net/kitty/keyboard-protocol/
use super::*;
use winit::keyboard::NativeKey;

pub(super) fn pc101(key: PhysicalKey) -> Option<char> {
    use KeyCode::*;
    let PhysicalKey::Code(key) = key else {
        return None;
    };
    Some(match key {
        KeyA => 'a',
        KeyB => 'b',
        KeyC => 'c',
        KeyD => 'd',
        KeyE => 'e',
        KeyF => 'f',
        KeyG => 'g',
        KeyH => 'h',
        KeyI => 'i',
        KeyJ => 'j',
        KeyK => 'k',
        KeyL => 'l',
        KeyM => 'm',
        KeyN => 'n',
        KeyO => 'o',
        KeyP => 'p',
        KeyQ => 'q',
        KeyR => 'r',
        KeyS => 's',
        KeyT => 't',
        KeyU => 'u',
        KeyV => 'v',
        KeyW => 'w',
        KeyX => 'x',
        KeyY => 'y',
        KeyZ => 'z',
        Digit0 => '0',
        Digit1 => '1',
        Digit2 => '2',
        Digit3 => '3',
        Digit4 => '4',
        Digit5 => '5',
        Digit6 => '6',
        Digit7 => '7',
        Digit8 => '8',
        Digit9 => '9',
        Backquote => '`',
        Minus => '-',
        Equal => '=',
        BracketLeft => '[',
        BracketRight => ']',
        Backslash => '\\',
        Semicolon => ';',
        Quote => '\'',
        Comma => ',',
        Period => '.',
        Slash => '/',
        Space => ' ',
        _ => return None,
    })
}

pub(super) fn keypad(key: &Key<&str>, physical: PhysicalKey) -> Option<(u32, char)> {
    use KeyCode::*;
    use NamedKey as N;
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    let digit = match code {
        Numpad0 => 0,
        Numpad1 => 1,
        Numpad2 => 2,
        Numpad3 => 3,
        Numpad4 => 4,
        Numpad5 => 5,
        Numpad6 => 6,
        Numpad7 => 7,
        Numpad8 => 8,
        Numpad9 => 9,
        NumpadDecimal => 10,
        NumpadDivide => 11,
        NumpadMultiply | NumpadStar => 12,
        NumpadSubtract => 13,
        NumpadAdd => 14,
        NumpadEnter => 15,
        NumpadEqual => 16,
        NumpadComma => 17,
        _ => return None,
    };
    Some((
        match key {
            Key::Named(N::ArrowLeft) => 57417,
            Key::Named(N::ArrowRight) => 57418,
            Key::Named(N::ArrowUp) => 57419,
            Key::Named(N::ArrowDown) => 57420,
            Key::Named(N::PageUp) => 57421,
            Key::Named(N::PageDown) => 57422,
            Key::Named(N::Home) => 57423,
            Key::Named(N::End) => 57424,
            Key::Named(N::Insert) => 57425,
            Key::Named(N::Delete) => 57426,
            Key::Named(N::Clear) | Key::Unidentified(NativeKey::Xkb(0xff9d)) => {
                return Some((57427, '~'));
            }
            _ => 57399 + digit,
        },
        'u',
    ))
}

pub(super) fn extended(key: NamedKey) -> Option<u32> {
    use NamedKey::*;
    Some(match key {
        ScrollLock => 57359,
        PrintScreen => 57361,
        Pause => 57362,
        ContextMenu => 57363,
        F13 => 57376,
        F14 => 57377,
        F15 => 57378,
        F16 => 57379,
        F17 => 57380,
        F18 => 57381,
        F19 => 57382,
        F20 => 57383,
        F21 => 57384,
        F22 => 57385,
        F23 => 57386,
        F24 => 57387,
        F25 => 57388,
        F26 => 57389,
        F27 => 57390,
        F28 => 57391,
        F29 => 57392,
        F30 => 57393,
        F31 => 57394,
        F32 => 57395,
        F33 => 57396,
        F34 => 57397,
        F35 => 57398,
        MediaPlay => 57428,
        MediaPause => 57429,
        MediaPlayPause => 57430,
        MediaStop => 57432,
        MediaFastForward => 57433,
        MediaRewind => 57434,
        MediaTrackNext => 57435,
        MediaTrackPrevious => 57436,
        MediaRecord => 57437,
        AudioVolumeDown => 57438,
        AudioVolumeUp => 57439,
        AudioVolumeMute => 57440,
        _ => return None,
    })
}
