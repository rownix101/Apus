use alacritty_terminal::{
    Term,
    event::VoidListener,
    grid::Dimensions,
    index::Line,
    term::{Config, ShellWidth, test::TermSize},
    vte::{Parser, Perform, ansi::Processor},
};

// Single-byte reads always use the original scalar path. Compare the grid
// (including history), cursor and pending wrap after each parser boundary.
#[test]
fn text_runs_match_bytewise_input() {
    let streams = [
        "0123456789",
        "\r一二三四五\r六七八九十\rabcdefghij",
        "\r一二三四五\x1b[2Gabcdef\r一二三四五\rabcdefg",
        "\r123456789界中文\rABCDEFGH\r123456789界中文\r混排AB",
        "\r👩‍💻👍🏽🇨🇳❤️1️⃣\r\x1b[1;32m甲乙丙丁戊\x1b[0m",
        "\r\x1b]8;id=overwrite;https://example.org\x1b\\abcdefghij\x1b]8;;\x1b\\\r甲乙丙丁戊",
        "\r中文\rabc\x7fdefghij\r界界界界界\rABCDEFGHIJ",
        "\r\nΚαλημέρα Привет café こんにちは 안녕하세요 مرحبا हिन्दी שלום",
        "\r\nA\u{301}α\u{301}Київ 한 字𠀀𪛖\u{e0100}𠀁👩‍💻",
        "\r\n\x1b[44m\x1b[2Kかな한글éΩ\x1b[0m\r\n\x1b[1;31;43mΓειά漢한글\x1b[0m",
        "\r\n\u{1ffff}\u{20000}\u{2a700}\u{30000}\u{10ffff}終",
        "\r\n🇦🇧🇨🇩🇪🇫🇬🇭🇮🇯🇰",
        "\r\n👩‍💻👍🏽🇨🇳❤️1️⃣👩‍💻👍🏽🇨🇳❤️1️⃣",
        "\r\n👨‍👩‍👧‍👦👩🏽‍🚀👩🏻‍🔧🏳️‍🌈🌈",
        "\r\n👩‍💻👩‍💻👩‍💻\u{301}👩‍💻",
        "\r\n123456789❤️12345671️⃣1234567🇨🇳",
        "\r\n12345678👩‍💻12345678👩🏽‍🚀",
        "\r\n\x1b[?7l123456789❤️👩‍💻👍🏽\x1b[?7h",
        "\r\n\x1b[1;34m👩‍💻❤️1️⃣\x1b[0m👩‍💻❤️1️⃣",
        "\r\n\x1b]8;id=e;https://example.org\x1b\\👩‍💻👍🏽🇨🇳❤️1️⃣\x1b]8;;\x1b\\",
        "\r\n🏳️‍🌈🏳️‍⚧️🏳️‍🌈👨‍👨‍👧‍👦👨‍👨‍👦",
        "\r\n未完成👩‍",
        "💻后续❤️‍🔥✈️🇨",
        "🇳正文 1️⃣2️⃣#️⃣*️⃣",
        "\r\nA‍B A️中‍文a🏽!🇨Z🇳☀️️",
        "\r\x1b[2K\x1b[1;34mstatus\x1b[0m \x1b[38;2;0;190;120mOK\x1b[0m\x1b[3C42%",
        "\x1b[4:3;38:2::17:63:98m子参数\x1b[0m\x1b[999999C!",
        "\x1b[2;\x073Htext\x1b[1;?mignored\x1b[0m",
        "\r\n连续中文跨多行测试日志输出繁體中文測試港灣東京",
        "\r\n甲乙丙丁戊己庚辛壬癸甲乙丙丁戊己庚辛壬癸",
        "\r\n\u{4e00}\u{9fff}\u{4dff}\u{a000}界界\u{301}終𠀀一二三",
        "\r\nΚαλημέρα Привет café こんにちは 안녕하세요 \u{301}終",
        "\r\n甲乙丙丁A界Z\x1b[2K\r再写👩‍💻一二三四五\x1b[2b",
        "\r\nあア안녕한글𝄞éçПриветمرحبا\x1b[2b",
        "\r\nGPU 终端日志 任务完成 ✓ \r\nGPU 任务完成 ✓ ",
        "\r\n🇫🇷1️⃣a\u{301}❤\u{fe0f}👍🏿文字👩‍💻👩‍👩‍👧‍👦",
        "\r\n123456789界\x1b[3b\r\n12345678👩‍",
        "💻续写组合字形\x1b[2b",
        "\x1b[2K\r\x1b[31;1m紅色状态\x1b[0m ✓\x1b[2K",
        "\x1b[?7l\r终端日志跨行自动换行禁用\x1b[?7h",
        "\x1b[2J\x1b[H\x1b[42m\x1b[2Kabc中文\x1b[0m\x1b[2K",
        "\x1b[H\x1b[4h插入模式英文abc\x1b[4l",
        "\x1b[?2026h进度测试文本\x1b[?2026l",
        "abcdefghij0123456789xxx\x1b[3b",
        "\r\n12345678\t!\rABCDEFGH\x08?\x7f",
        "\x1b[1;31;44mcolored text with spaces\x1b[0m",
        "\x1b[?7l\rno wrap at the margin\x1b[?7h",
        "\x1b[H界🌟\x1b[1;2Hoverwrite wide text",
        "\x1b[H\x1b[4hinsert mode\x1b[4l",
        "\x1b(0lqqqqqqqqk\x1b(B",
        "\x1b]8;id=test;https://example.org\x1b\\a long link\x1b]8;;\x1b\\",
        "\x1b[?2004hshell editing 👩‍💻\r\x1b[Kabcdefghijklm",
        "\x1b[?1049hfirst line\r\nsecond line\r\nthird line\r\nfourth line",
        "\x1b[?1049lback to main",
    ];
    for chunk in [2, 3, 7, 8, 9, 10, 11, 13, 16, 24, 64, usize::MAX] {
        let new_term = || {
            Term::new(
                Config {
                    shell_width: ShellWidth::Fish,
                    ..Default::default()
                },
                &TermSize::new(10, 3),
                VoidListener,
            )
        };
        let (mut scalar, mut batch) = (new_term(), new_term());
        let (mut a, mut b): (Processor, Processor) = Default::default();
        for stream in streams {
            for bytes in stream.as_bytes().chunks(chunk) {
                for byte in bytes.chunks(1) {
                    a.advance(&mut scalar, byte);
                }
                b.advance(&mut batch, bytes);
                assert_eq!(
                    scalar.topmost_line(),
                    batch.topmost_line(),
                    "{chunk} {stream:?} {bytes:?}"
                );
                for row in scalar.topmost_line().0..=scalar.bottommost_line().0 {
                    assert_eq!(
                        scalar.grid()[Line(row)],
                        batch.grid()[Line(row)],
                        "{chunk} {stream:?}"
                    );
                }
                assert_eq!(
                    scalar.grid().cursor,
                    batch.grid().cursor,
                    "{chunk} {stream:?}"
                );
                assert_eq!(scalar.mode(), batch.mode());
            }
        }
    }
}

#[derive(Default)]
struct Events(Vec<(bool, char)>);
impl Perform for Events {
    fn print(&mut self, c: char) {
        self.0.push((true, c));
    }

    fn execute(&mut self, byte: u8) {
        self.0.push((false, byte as char));
    }
}

#[test]
fn ascii_dispatch_at_every_word_offset() {
    for offset in 0..16 {
        for byte in 0..=127 {
            if byte == 0x1b {
                continue; // ESC exits the ground state.
            }
            let mut input = [b' '; 24];
            input[offset] = byte;
            let mut events = Events::default();
            Parser::new().advance(&mut events, &input);
            // VTE dispatches DEL to print, unlike the C0 controls.
            assert_eq!(events.0, input.map(|b| (b >= 32, b as char)));
        }
    }
}

#[test]
fn utf8_controls_match_scalar_dispatch() {
    let text = "汉字\t🙂\u{80}\u{9f}\u{a0}¢\x7f\r\n一二三";
    let mut events = Events::default();
    Parser::new().advance(&mut events, text.as_bytes());
    let expected: Vec<_> = text
        .chars()
        .map(|c| (!matches!(c, '\x00'..='\x1f' | '\u{80}'..='\u{9f}'), c))
        .collect();
    assert_eq!(events.0, expected);
}

#[test]
fn clear_line_resets_colored_blanks_after_resize() {
    use alacritty_terminal::term::cell::Cell;
    let mut term = Term::new(Config::default(), &TermSize::new(10, 3), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, b"\x1b[41m\x1b[2K\x1b[0m");
    term.resize(TermSize::new(15, 3));
    parser.advance(&mut term, b"\x1b[2K");
    assert!(
        term.grid()[Line(0)][..]
            .iter()
            .all(|c| c == &Cell::default())
    );
}

#[test]
fn repeated_emoji_share_only_immutable_suffixes() {
    use alacritty_terminal::index::Column;
    use std::sync::Arc;

    let mut term = Term::new(Config::default(), &TermSize::new(24, 3), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, "👩‍💻👩‍🚀👩‍💻".as_bytes());
    let row = &term.grid()[Line(0)];
    assert!(Arc::ptr_eq(
        row[Column(0)].extra.as_ref().unwrap(),
        row[Column(4)].extra.as_ref().unwrap(),
    ));
    parser.advance(&mut term, "\u{301}👩‍💻".as_bytes());
    let row = &term.grid()[Line(0)];
    for (col, expected) in [
        (0, "\u{200d}💻"),
        (2, "\u{200d}🚀"),
        (4, "\u{200d}💻\u{301}"),
        (6, "\u{200d}💻"),
    ] {
        assert_eq!(
            row[Column(col)].zerowidth().unwrap(),
            expected.chars().collect::<Vec<_>>()
        );
    }
}

#[test]
fn utf8_controls_across_word_boundaries() {
    for offset in 0..16 {
        for control in (0u8..=31).chain(128..=159).filter(|&byte| byte != 0x1b) {
            let text = format!("汉字{}{}¢🙂中文", "a".repeat(offset), control as char);
            let mut events = Events::default();
            Parser::new().advance(&mut events, text.as_bytes());
            assert_eq!(
                events.0,
                text.chars()
                    .map(|c| (c != control as char, c))
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn utf8_validation_preserves_partial_and_invalid_input() {
    // Put multibyte scalars and malformed bytes on either side of SIMD
    // block boundaries. Single-byte reads exercise the partial UTF-8 decoder.
    for boundary in [64, 128, 256] {
        for offset in boundary - 4..=boundary + 4 {
            let mut bytes = "é".repeat(offset / 2).into_bytes();
            bytes.resize(offset, b'x');
            bytes.extend_from_slice("Ω語𠀀👩‍💻".as_bytes());
            bytes.extend_from_slice(b"\xf0\x9f\xff\xef\xbf\x1b[0m\xc3z");
            bytes.extend_from_slice("尾声".as_bytes());
            let parse = |chunk| {
                let mut events = Events::default();
                let mut parser = Parser::new();
                for part in bytes.chunks(chunk) {
                    parser.advance(&mut events, part);
                }
                events.0
            };
            for chunk in [boundary - 1, boundary, boundary + 1, bytes.len()] {
                assert_eq!(parse(chunk), parse(1), "{offset} {chunk}");
            }
        }
    }
}

#[test]
fn split_utf8_consumes_only_the_emitted_character() {
    let mut events = Events::default();
    let mut parser = Parser::new();
    let bytes = "é あ\u{85}!".as_bytes();
    for chunk in [&bytes[..1], &bytes[1..4], &bytes[4..7], &bytes[7..]] {
        parser.advance(&mut events, chunk);
    }
    assert_eq!(
        events.0,
        [
            (true, 'é'),
            (true, ' '),
            (true, 'あ'),
            (false, '\u{85}'),
            (true, '!')
        ]
    );
}

#[test]
fn recycled_rows_reset_blocks_and_tails() {
    use alacritty_terminal::{
        grid::Grid,
        index::Column,
        term::cell::{Cell, Flags},
        vte::ansi::{Color, NamedColor},
    };
    use std::sync::Arc;

    for width in [15, 16, 17, 31, 32, 33, 100] {
        let mut grid = Grid::<Cell>::new(3, width, 0);
        for bg in [Color::Named(NamedColor::Background), Color::Indexed(42)] {
            let mut dirty = Cell {
                c: 'x',
                flags: Flags::BOLD,
                bg: Color::Indexed(7),
                ..Cell::default()
            };
            dirty.push_zerowidth('\u{301}');
            let extra = Arc::downgrade(dirty.extra.as_ref().unwrap());
            grid[Line(0)][..].fill(dirty);
            grid.cursor.template.bg = bg;
            grid.scroll_up::<Color>(&(Line(0)..Line(3)), 1);

            assert!(extra.upgrade().is_none());
            for col in 0..width {
                assert_eq!(grid[Line(2)][Column(col)], Cell::from(bg));
            }
        }
    }
}
