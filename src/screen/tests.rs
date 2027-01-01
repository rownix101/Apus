use super::*;
use alacritty_terminal::{
    event::VoidListener,
    grid::Scroll,
    term::{Config, test::TermSize},
    vte::ansi::Processor,
};

#[test]
fn packed_cells_preserve_true_colour_slots_and_styles() {
    assert_eq!(size_of::<Packed>(), 8);
    for id in 0..8192 {
        for flags in 0..16 {
            let [a, b] = pack(id, [0, 0xff0180, 0x80feff, flags]);
            assert_eq!(a & 0xffffff, 0xff0180);
            assert_eq!(b & 0xffffff, 0x80feff);
            assert_eq!((a >> 24) | ((b >> 16) & 0x1f00), id);
            assert_eq!(b >> 29, (flags & 3) | ((flags & 8) >> 1));
        }
    }
}

#[test]
fn palette() {
    assert_eq!(rgb(Color::Indexed(196), Default::default()), 0xff0000);
    assert_eq!(rgb(Color::Indexed(255), Default::default()), 0xeeeeee);
}

#[test]
fn wide_and_truecolor() {
    let mut term = Term::new(Default::default(), &TermSize::new(6, 2), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, "\x1b[38;2;1;2;3mA中Z".as_bytes());
    let cells = snapshot(&term, &mut Motion::default(), Instant::now());
    let cells = &cells[META..];
    assert_eq!(cells.len(), 12);
    assert_eq!(cells[0][1], 0x010203);
    assert_eq!(cells[1][0], '中' as u32);
    assert_eq!(cells[2][0], cells[1][0]);
    assert_eq!(cells[2][3] & 1, 1);
    assert_eq!(cells[3][0], 'Z' as u32);
}

#[test]
fn pane_focus_repaints_cursor_without_terminal_output() {
    let mut term = Term::new(Default::default(), &TermSize::new(10, 3), VoidListener);
    let mut motion = Motion::default();
    let mut screen = Screen::default();
    for hidden in [false, true, false] {
        motion.hide_cursor = hidden;
        screen.capture(&mut term, &mut motion, Instant::now());
        assert_eq!(screen.view.cursor.is_none(), hidden);
        assert!(screen.reset || !screen.rects.is_empty());
    }
}

#[test]
fn partial_updates_and_cursor_only_ticks() {
    let mut term = Term::new(Default::default(), &TermSize::new(100, 30), VoidListener);
    let mut parser: Processor = Default::default();
    let mut motion = Motion::default();
    let mut screen = Screen::default();
    let now = Instant::now();
    screen.capture(&mut term, &mut motion, now);
    assert!(screen.reset);
    parser.advance(&mut term, b"abc");
    screen.capture(&mut term, &mut motion, now);
    assert!(!screen.reset);
    assert!(screen.writes().eq(std::iter::once(HEADER..HEADER + 3)));
    screen.capture(
        &mut term,
        &mut motion,
        now + std::time::Duration::from_millis(16),
    );
    assert_eq!(screen.changed, 0);
    assert!(!screen.rects.is_empty());
    screen.capture(
        &mut term,
        &mut motion,
        now + std::time::Duration::from_millis(500),
    );
    screen.capture(
        &mut term,
        &mut motion,
        now + std::time::Duration::from_millis(600),
    );
    assert!(screen.rects.is_empty());
    assert!(screen.writes().next().is_none());
}

#[test]
fn scrolling_reuses_rows_even_after_history_wraps() {
    let mut term = Term::new(
        Config {
            scrolling_history: 10,
            ..Default::default()
        },
        &TermSize::new(32, 9),
        VoidListener,
    );
    let mut parser: Processor = Default::default();
    let mut motion = Motion::default();
    let mut screen = Screen::default();
    let now = Instant::now();
    for line in 0..40 {
        parser.advance(&mut term, format!("\r\n{line:02} hello").as_bytes());
        screen.capture(&mut term, &mut motion, now);
        if line > 20 {
            assert!(screen.changed <= 32, "only the new row needs uploading");
        }
    }
    // The previous centre row is gone, but three rows are still reusable.
    let start = screen.head;
    for line in 40..46 {
        parser.advance(&mut term, format!("\r\n{line:02} hello").as_bytes());
    }
    screen.capture(&mut term, &mut motion, now);
    assert_eq!(screen.head, (start + 6) % 10);
    assert!(screen.changed <= 6 * 32);
}

#[test]
fn replay_mixed_damage() {
    // Vary the number of commands per wakeup. Check the complete logical view
    // independently of row rotation and of the damage hints used to collect it.
    let mut term = Term::new(
        Config {
            scrolling_history: 32,
            ..Default::default()
        },
        &TermSize::new(23, 8),
        VoidListener,
    );
    let mut parser: Processor = Default::default();
    let mut screen = Screen::default();
    let mut motion = Motion::default();
    let now = Instant::now();
    let commands = [
        "hello",
        "中",
        "字",
        "abc",
        "中文输入",
        "\r\n",
        "\n",
        "\t",
        "\x08",
        "\x1b[1;1H",
        "\x1b[5;9H",
        "\x1b[K",
        "\x1b[2J",
        "\x1b[1K",
        "\x1b[4X",
        "\x1b[12C",
        "\x1b[3P",
        "\x1b[2@",
        "\x1b[1L",
        "\x1b[2M",
        "\x1b[3D",
        "\x1b[4B",
        "\x1b[2A",
        "\x1b[1;7m",
        "\x1b[0m",
        "\x1b[39;42m",
        "\x1b[?1049h",
        "\x1b[?1049l",
        "\x1b[4h",
        "\x1b[4l",
        "\x1b[2S",
        "\x1b[3T",
        "\x1b[2;5r",
        "\x1b[r",
        "\x1b[9;19H",
        "\x1b[?25l",
        "\x1b[?25h",
        "\x1b[999X",
    ];
    let mut state = 6173u32;
    let mut random = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 8) as usize
    };
    let frames = if cfg!(debug_assertions) {
        20_000
    } else {
        1_000_000
    };
    for frame in 0..frames {
        if frame % 137 == 0 {
            term.resize(TermSize::new(12 + random() % 24, 5 + random() % 10));
        }
        if frame % 41 == 0 {
            term.scroll_display(Scroll::Delta((random() % 11) as i32 - 5));
        }
        let mut data = String::new();
        for _ in 0..1 + random() % 8 {
            data.push_str(commands[random() % commands.len()]);
        }
        parser.advance(&mut term, data.as_bytes());
        screen.capture(&mut term, &mut motion, now);
        let reference = snapshot(&term, &mut Motion::default(), now);
        let cols = term.columns();
        for (i, expected) in reference[META..].iter().enumerate() {
            let physical = (i + screen.head * cols) % screen.raw.len();
            assert_eq!(
                screen.raw[physical],
                *expected,
                "frame {frame}, input {data:?}, row {}, col {}",
                i / cols,
                i % cols
            );
        }
    }
}

#[test]
fn wrap_below_scroll_region() {
    let mut term = Term::new(Default::default(), &TermSize::new(22, 9), VoidListener);
    let mut parser: Processor = Default::default();
    let mut screen = Screen::default();
    let now = Instant::now();
    let mut motion = Motion::default();
    parser.advance(&mut term, b"\x1b[2;5r\x1b[9;19H");
    screen.capture(&mut term, &mut motion, now);
    parser.advance(&mut term, "中文输入".as_bytes());
    screen.capture(&mut term, &mut motion, now);
    assert_eq!(screen.raw[8 * 22 + 20][0], '文' as u32);
}

#[test]
fn theme_change_repaints_clean_cells_and_cancels_old_fades() {
    let mut term = Term::new(Default::default(), &TermSize::new(8, 2), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(
        &mut term,
        b"A\x1b[31mB\x1b[38;5;2mC\x1b[38;5;196mD\x1b[38;2;1;2;3mE",
    );
    let mut motion = Motion::default();
    let mut screen = Screen::default();
    let now = Instant::now();
    screen.capture(&mut term, &mut motion, now);
    motion.navigate(&mut term, now);
    let t = Theme::find("paper").unwrap();
    motion.set_theme(t);
    assert!(motion.pending_page().is_none());
    screen.capture(&mut term, &mut motion, now);
    assert!(screen.reset);
    let full = snapshot(&term, &mut motion, now);
    assert_eq!(full[0][2], t.bg);
    assert_eq!(&screen.raw[..16], &full[META..]);
    assert_eq!(screen.raw[0][1..3], [t.fg, t.bg]);
    assert_eq!(screen.raw[1][1], t.ansi[1]);
    assert_eq!(screen.raw[2][1], t.ansi[2]);
    assert_eq!(screen.raw[3][1], 0xff0000);
    assert_eq!(screen.raw[4][1], 0x010203);
    motion.navigate(&mut term, now);
    motion.set_theme(t);
    assert_eq!(motion.pending_page().unwrap()[0][2], t.bg);
    screen.capture(&mut term, &mut motion, now);
    assert!(!screen.reset);
}

#[test]
fn word_selection_highlights_and_copies_without_dragging() {
    use alacritty_terminal::{
        index::{Column, Point, Side},
        selection::{Selection, SelectionType},
    };

    let mut term = Term::new(Default::default(), &TermSize::new(24, 2), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, "a apus.toml 中文 (x(y))".as_bytes());
    let mut motion = Motion::default();
    let mut screen = Screen::default();
    let now = Instant::now();
    screen.capture(&mut term, &mut motion, now);
    for (column, expected, span) in [
        (5, "apus.toml", 2..11),
        (13, "中文", 12..16),
        (17, "(x(y))", 17..23),
        (22, "(x(y))", 17..23),
    ] {
        term.selection = Some(Selection::new(
            SelectionType::Semantic,
            Point::new(Line(0), Column(column)),
            Side::Right,
        ));
        assert_eq!(term.selection_to_string().as_deref(), Some(expected));
        screen.capture(&mut term, &mut motion, now);
        for (i, word) in screen.raw[..24].iter().enumerate() {
            assert_eq!(word[2] == motion.theme.accent, span.contains(&i));
        }
    }
}

#[test]
fn line_selection_includes_soft_wraps_and_extends_by_line() {
    use alacritty_terminal::{
        index::{Column, Point, Side},
        selection::{Selection, SelectionType},
    };
    let mut term = Term::new(Default::default(), &TermSize::new(6, 5), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, b"first\r\nabcdefgh\r\nlast");
    term.selection = Some(Selection::new(
        SelectionType::Lines,
        Point::new(Line(2), Column(1)),
        Side::Right,
    ));
    assert_eq!(term.selection_to_string().as_deref(), Some("abcdefgh\n"));
    term.selection
        .as_mut()
        .unwrap()
        .update(Point::new(Line(3), Column(2)), Side::Left);
    assert_eq!(
        term.selection_to_string().as_deref(),
        Some("abcdefgh\nlast\n")
    );
}

#[test]
fn reverse_selection_highlights_both_halves_and_restores_colours() {
    use alacritty_terminal::{
        index::{Column, Point, Side},
        selection::{Selection, SelectionType},
    };

    let mut term = Term::new(Default::default(), &TermSize::new(6, 3), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, "A中BCDxyz\r\nend".as_bytes());
    let mut motion = Motion::default();
    let mut screen = Screen::default();
    let now = Instant::now();
    screen.capture(&mut term, &mut motion, now);
    let original = screen.raw.clone();

    let mut selection = Selection::new(
        SelectionType::Simple,
        Point::new(Line(2), Column(1)),
        Side::Right,
    );
    selection.update(Point::new(Line(0), Column(2)), Side::Left);
    term.selection = Some(selection);
    assert_eq!(term.selection_to_string().as_deref(), Some("中BCDxyz\nen"));
    screen.capture(&mut term, &mut motion, now);
    assert_eq!(screen.changed, 13);
    for cell in &screen.raw[1..14] {
        assert_eq!(cell[2], motion.theme.accent);
    }
    assert_eq!(
        &snapshot(&term, &mut Motion::default(), now)[META..],
        &screen.raw[..18]
    );

    term.selection = None;
    screen.capture(&mut term, &mut motion, now);
    assert_eq!(screen.raw, original);
}

#[test]
#[ignore = "CPU microbenchmark, run with --release and fontconfig"]
fn bench_pack_cells() {
    use std::hint::black_box;
    let mut fonts = Fonts::new();
    for name in [
        "blank",
        "mixed",
        "ascii",
        "cjk",
        "lines",
        "short",
        "alternating",
    ] {
        let count = if name == "short" { 39 } else { 160 * 60 };
        let raw: Vec<Word> = (0..count)
            .map(|i| {
                let ascii = 33 + i % 94;
                let c = match name {
                    "cjk" => 0x4e00 + i % 120,
                    "lines" => 0x2500,
                    "alternating" => 65 + (i / 8) % 2,
                    "ascii" => ascii,
                    "mixed" if i % 160 < 55 => ascii,
                    "short" if i < 11 => ascii,
                    _ => 32,
                };
                [c, 0x123456, 0xabcdef, 0]
            })
            .collect();
        let mut out = vec![[0; 2]; raw.len()];
        pack_cells(&mut fonts, &raw, &mut out);
        let rounds = 2_000_000 / raw.len();
        let mut samples = [0.; 15];
        for sample in &mut samples {
            let start = Instant::now();
            for _ in 0..rounds {
                pack_cells(&mut fonts, black_box(&raw), black_box(&mut out));
            }
            *sample = start.elapsed().as_nanos() as f64 / (rounds * raw.len()) as f64;
        }
        samples.sort_by(f64::total_cmp);
        eprintln!("{name:8} {:.3} ns/cell", samples[7]);
    }
}

#[test]
fn combining_input_preserves_grid_width_and_original_marks() {
    let mut term = Term::new(Default::default(), &TermSize::new(16, 2), VoidListener);
    let mut parser: Processor = Default::default();
    let mut screen = Screen::default();
    let mut motion = Motion::default();
    let now = Instant::now();
    for text in [
        "e",
        "\u{301}",
        "か",
        "\u{3099}",
        "😀",
        "\u{fe0f}\u{200d}",
        "Z",
    ] {
        parser.advance(&mut term, text.as_bytes());
        screen.capture(&mut term, &mut motion, now);
        let full = snapshot(&term, &mut motion, now);
        assert_eq!(&screen.raw[..32], &full[META..]);
    }
    assert_eq!(
        term.grid()[Line(0)][alacritty_terminal::index::Column(0)].zerowidth(),
        Some(&['\u{301}'][..])
    );
    for (i, c) in "éがが😀😀Z".chars().enumerate() {
        assert_eq!(crate::font::resolve(screen.raw[i][0]).0, c);
    }
    assert_eq!(term.grid().cursor.point.column.0, 6);
}

#[test]
fn excessive_marks_do_not_advance_or_overwrite_the_next_cell() {
    let mut term = Term::new(Default::default(), &TermSize::new(4, 2), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(
        &mut term,
        format!("a{}Z", "\u{301}".repeat(8192)).as_bytes(),
    );
    let raw = snapshot(&term, &mut Motion::default(), Instant::now());
    assert_eq!(crate::font::resolve(raw[META][0]).0, 'á');
    assert_eq!(raw[META + 1][0], 'Z' as u32);
}

#[test]
#[ignore = "requires Noto Color Emoji"]
fn family_flag_and_skin_tone_survive_incremental_input() {
    for text in ["👨‍👩‍👧‍👦", "🇨🇳", "👍🏽", "👩‍💻"] {
        let mut term = Term::new(Default::default(), &TermSize::new(20, 2), VoidListener);
        let mut parser: Processor = Default::default();
        let mut screen = Screen::default();
        let mut motion = Motion::default();
        let mut fonts = Fonts::new();
        let now = Instant::now();
        for c in text.chars() {
            parser.advance(&mut term, c.to_string().as_bytes());
            screen.capture(&mut term, &mut motion, now);
            assert_eq!(
                &screen.raw[..40],
                &snapshot(&term, &mut motion, now)[META..],
                "{text} after {c}"
            );
            let id = fonts.glyph_slot(screen.raw[0][0]);
            assert!(
                id != 0 && fonts.colors.get(id as usize).is_some_and(|&v| v != 0),
                "{text} after {c}"
            );
        }
        assert_eq!(
            crate::font::resolve(screen.raw[0][0]).1.as_deref(),
            Some(text)
        );
        assert_eq!(screen.raw[0][0], screen.raw[1][0]);
        assert_eq!(screen.raw[1][3] & 1, 1);
        parser.advance(&mut term, b"\rX");
        screen.capture(&mut term, &mut motion, now);
        assert_eq!(
            &screen.raw[..40],
            &snapshot(&term, &mut motion, now)[META..]
        );
    }
}

#[test]
fn emoji_occupies_two_columns_and_copies_original_input() {
    use alacritty_terminal::index::{Column, Point};
    for text in ["👨‍👩‍👧‍👦", "🇨🇳", "👍🏽", "👩‍💻", "❤️", "1️⃣", "🏳️‍🌈", "👩🏽‍💻"]
    {
        let mut term = Term::new(Default::default(), &TermSize::new(12, 2), VoidListener);
        let mut parser: Processor = Default::default();
        for byte in text.as_bytes() {
            parser.advance(&mut term, std::slice::from_ref(byte));
        }
        assert_eq!(
            term.grid().cursor.point,
            Point::new(Line(0), Column(2)),
            "{text}"
        );
        assert_eq!(
            term.bounds_to_string(
                Point::new(Line(0), Column(0)),
                Point::new(Line(0), Column(1))
            ),
            text
        );
        parser.advance(&mut term, b"X");
        assert_eq!(term.grid()[Line(0)][Column(2)].c, 'X');
        parser.advance(&mut term, b"\x08\x08\x08Y");
        assert_eq!(term.grid()[Line(0)][Column(0)].c, 'Y');
        assert!(term.grid()[Line(0)][Column(0)].zerowidth().is_none());
        assert!(
            !term.grid()[Line(0)][Column(1)]
                .flags
                .contains(Flags::WIDE_CHAR_SPACER)
        );
    }
}

#[test]
fn emoji_continuations_precede_pending_wrap() {
    use alacritty_terminal::index::{Column, Point};
    for text in ["👨‍👩‍👧‍👦", "🇨🇳", "👍🏽", "❤️"] {
        for (prefix, line, col) in [("ab", 0, 2), ("abc", 1, 0)] {
            let mut term = Term::new(Default::default(), &TermSize::new(4, 3), VoidListener);
            let mut parser: Processor = Default::default();
            parser.advance(&mut term, format!("{prefix}{text}Z").as_bytes());
            assert_eq!(
                term.bounds_to_string(
                    Point::new(Line(line), Column(col)),
                    Point::new(Line(line), Column(col + 1))
                ),
                text,
                "{prefix}{text}"
            );
            assert_eq!(
                term.grid()[Line(1)][Column(if col == 2 { 0 } else { 2 })].c,
                'Z'
            );
        }
    }
}

#[test]
fn fish_repaint_uses_component_columns_without_inserting_spaces() {
    use alacritty_terminal::index::{Column, Point};
    let config = Config {
        shell_width: alacritty_terminal::term::ShellWidth::Fish,
        ..Default::default()
    };
    let mut term = Term::new(config, &TermSize::new(80, 3), VoidListener);
    let mut parser: Processor = Default::default();
    let family = "👨‍👩‍👧‍👦";
    // Actual fish 4.9 output for a two-column prompt and a single IME commit.
    parser.advance(
        &mut term,
        format!("\x1b[?2004h> \x1b[K\r\x1b[2C{family}\r\x1b[10C\x1b[8D{family}\r\x1b[10C")
            .as_bytes(),
    );
    assert_eq!(term.grid().cursor.point.column, Column(4));
    parser.advance(&mut term, b"x\r\x1b[11C");
    assert_eq!(term.grid().cursor.point.column, Column(5));
    assert_eq!(term.grid()[Line(0)][Column(4)].c, 'x');
    parser.advance(
        &mut term,
        format!("  {family}\r\x1b[21C\x1b[8D{family}\r\x1b[21C!\r\x1b[22C").as_bytes(),
    );
    assert_eq!(term.grid().cursor.point.column, Column(10));
    assert_eq!(
        term.bounds_to_string(
            Point::new(Line(0), Column(0)),
            Point::new(Line(0), Column(9))
        ),
        format!("> {family}x  {family}!")
    );
    parser.advance(&mut term, b"\x1b[?2004l\r\x1b[22C");
    assert_eq!(term.grid().cursor.point.column, Column(22));
}

#[test]
fn fish_backspace_erases_joined_components_before_prompt() {
    use alacritty_terminal::index::{Column, Point};
    let config = Config {
        shell_width: alacritty_terminal::term::ShellWidth::Fish,
        ..Default::default()
    };
    let mut term = Term::new(config, &TermSize::new(80, 3), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, "\x1b[?2004h> 👨‍👩‍👧‍👦\r\x1b[10C".as_bytes());
    for (col, prefix) in [(8, "👨‍👩‍👧"), (6, "👨‍👩"), (4, "👨"), (2, "")] {
        parser.advance(&mut term, format!("\x1b[2D\x1b[K\r\x1b[{col}C").as_bytes());
        assert_eq!(
            term.grid().cursor.point.column,
            Column(if col == 2 { 2 } else { 4 })
        );
        assert_eq!(
            term.bounds_to_string(
                Point::new(Line(0), Column(0)),
                Point::new(Line(0), Column(3))
            ),
            format!("> {prefix}").trim_end()
        );
    }
}

#[test]
fn fish_cursor_translation_does_not_affect_other_shells_or_alt_screen() {
    use alacritty_terminal::index::Column;
    for (fish, mode) in [
        (false, "\x1b[?2004h"),
        (true, "\x1b[?2004h\x1b[?1049h"),
        (true, ""),
    ] {
        let config = Config {
            shell_width: if fish {
                alacritty_terminal::term::ShellWidth::Fish
            } else {
                alacritty_terminal::term::ShellWidth::Native
            },
            ..Default::default()
        };
        let mut term = Term::new(config, &TermSize::new(80, 3), VoidListener);
        let mut parser: Processor = Default::default();
        parser.advance(&mut term, format!("{mode}> 👨‍👩‍👧‍👦\r\x1b[10C").as_bytes());
        assert_eq!(term.grid().cursor.point.column, Column(10));
    }
}

#[test]
fn zle_paste_redraw_and_erase_preserve_the_prefix() {
    use alacritty_terminal::index::{Column, Point};
    for (emoji, width) in [
        ("👩🏽‍💻", 6),
        ("👨‍👩‍👧‍👦", 8),
        ("❤️", 1),
        ("1️⃣", 1),
        ("👍🏽", 4),
        ("🇨🇳", 2),
        ("🏳️‍🌈", 3),
    ] {
        let config = Config {
            shell_width: alacritty_terminal::term::ShellWidth::Posix,
            ..Default::default()
        };
        let mut term = Term::new(config, &TermSize::new(80, 3), VoidListener);
        let mut parser: Processor = Default::default();
        let input = format!(
            "\x1b[?2004h> echo 中{emoji}\x1b[{}Decho\x1b[{}C",
            width + 7,
            width + 3
        );
        parser.advance(&mut term, input.as_bytes());
        assert_eq!(term.grid().cursor.point.column, Column(11), "{emoji}");
        let line = |term: &Term<VoidListener>| {
            term.bounds_to_string(
                Point::new(Line(0), Column(0)),
                Point::new(Line(0), Column(16)),
            )
        };
        assert_eq!(line(&term), format!("> echo 中{emoji}"));
        let bs = "\x08".repeat(width);
        parser.advance(
            &mut term,
            format!("{bs}{}{bs}", " ".repeat(width)).as_bytes(),
        );
        assert_eq!(term.grid().cursor.point.column, Column(9), "{emoji}");
        assert_eq!(line(&term), "> echo 中", "{emoji}");
    }
}

#[test]
fn readline_repeated_paste_reuses_the_highlighted_cells() {
    use alacritty_terminal::index::{Column, Point};
    for (text, width) in [("👨‍👩‍👧‍👦", 8), ("👩🏽‍💻", 6), ("❤️", 1), ("1️⃣", 1), ("a👨‍👩‍👧‍👦b", 10)]
    {
        let config = Config {
            shell_width: alacritty_terminal::term::ShellWidth::Readline,
            ..Default::default()
        };
        let mut term = Term::new(config, &TermSize::new(80, 3), VoidListener);
        let mut parser: Processor = Default::default();
        let prompt = "[rownix@cachyos-x8664 Apus]$ ";
        let first = format!("\x1b[?2004h{prompt}\x1b[7m{text}\x1b[27m");
        parser.advance(&mut term, first.as_bytes());
        let repeat = format!(
            "{}\x1b[{width}@{text}{}",
            "\x08".repeat(width),
            "\x1b[C".repeat(width)
        );
        for count in 2..=3 {
            for byte in repeat.bytes() {
                parser.advance(&mut term, &[byte]);
            }
            let expected = format!("{prompt}{}", text.repeat(count));
            assert_eq!(
                term.bounds_to_string(
                    Point::new(Line(0), Column(0)),
                    Point::new(Line(0), Column(79))
                ),
                expected
            );
            assert_eq!(
                term.grid().cursor.point.column.0,
                unicode_width::UnicodeWidthStr::width(expected.as_str())
            );
        }
    }
}

#[test]
fn readline_split_redraw_does_not_flash_a_blank_prompt() {
    use std::time::Duration;
    let config = Config {
        shell_width: alacritty_terminal::term::ShellWidth::Readline,
        ..Default::default()
    };
    let mut term = Term::new(config, &TermSize::new(80, 3), VoidListener);
    let mut parser: Processor = Default::default();
    let mut motion = Motion::default();
    let mut screen = Screen::default();
    parser.advance(&mut term, b"\x1b[?2004h> abcdef");
    screen.capture(&mut term, &mut motion, Instant::now());
    for len in (0..6).rev() {
        let cursor = screen.view.cursor;
        let before = screen.raw.clone();
        parser.advance(&mut term, b"\r\x1b[K\r");
        let now = Instant::now();
        screen.capture(&mut term, &mut motion, now);
        assert!(motion.active);
        assert_eq!(screen.raw, before);
        assert_eq!(screen.view.cursor, cursor);
        parser.advance(&mut term, &b"> abcdef"[..2 + len]);
        screen.capture(&mut term, &mut motion, now);
        assert_eq!(screen.raw[2 + len][0], ' ' as u32);
        assert_eq!(screen.raw[0][0], '>' as u32);
    }
    parser.advance(&mut term, b"\r\x1b[K\r");
    screen.capture(
        &mut term,
        &mut motion,
        Instant::now() + Duration::from_millis(20),
    );
    assert_eq!(screen.raw[0][0], ' ' as u32);
}

#[test]
fn shell_reflow_fills_the_window_and_keeps_history_and_selection() {
    use alacritty_terminal::{
        index::{Column, Point, Side},
        selection::{Selection, SelectionType},
        term::ShellWidth,
    };
    let family = "👨‍👩‍👧‍👦";
    for cols in [99, 100, 101] {
        for count in [13, 49, 50, 53, 92, 120] {
            let config = Config {
                shell_width: ShellWidth::Fish,
                ..Default::default()
            };
            let mut term = Term::new(config, &TermSize::new(cols, 18), VoidListener);
            let mut parser: Processor = Default::default();
            parser.advance(&mut term, b"history\r\n\x1b[?2004h> ");
            let mut echo = String::new();
            let mut column = 2;
            for _ in 0..count {
                for c in family.chars() {
                    if c == '\u{200d}' {
                        if column != cols {
                            echo.push(c);
                        }
                        continue;
                    }
                    if column + 2 > cols {
                        if column < cols {
                            echo.push_str("\r\n");
                        }
                        column = 0;
                    }
                    echo.push(c);
                    column += 2;
                }
            }
            for byte in echo.as_bytes() {
                parser.advance(&mut term, std::slice::from_ref(byte));
            }
            let grid = term.shell_layout().unwrap();
            let per_line = cols / 2;
            let end = Point::new(
                Line(1 + ((count + 1) / per_line) as i32),
                Column((count + 1) % per_line * 2),
            );
            if cols % 2 == 0 || end.column.0 != 0 {
                assert_eq!(grid.cursor.point, end, "{cols} {count}");
            }
            assert_eq!(grid[Line(0)][Column(0)].c, 'h');
            for i in 1..=count {
                let point = Point::new(Line(1 + (i / per_line) as i32), Column((i % per_line) * 2));
                assert_eq!(grid[point].c, '👨', "{cols} {count} {i}");
                assert_eq!(
                    grid[point].zerowidth().unwrap(),
                    family.chars().skip(1).collect::<Vec<_>>()
                );
            }
            let mut sel = Selection::new(
                SelectionType::Simple,
                Point::new(Line(1), Column(2)),
                Side::Left,
            );
            let last = Point::new(
                Line(1 + (count / per_line) as i32),
                Column(count % per_line * 2 + 1),
            );
            sel.update(last, Side::Right);
            term.selection = Some(sel);
            assert_eq!(
                term.selection_to_string().unwrap(),
                family.repeat(count),
                "{cols} {count}"
            );
        }
    }
}

#[test]
fn zle_repaint_at_column_zero_keeps_the_family_prefix() {
    use alacritty_terminal::{
        index::{Column, Point},
        term::ShellWidth,
    };
    let config = Config {
        shell_width: ShellWidth::Posix,
        ..Default::default()
    };
    let mut term = Term::new(config, &TermSize::new(100, 26), VoidListener);
    let mut parser: Processor = Default::default();
    let family = "👨‍👩‍👧‍👦";
    parser.advance(&mut term, b"\x1b[?2004h> ");
    for n in 1..=245 {
        // Captured ZLE syntax highlighting repaints the last component
        // with CR if it starts a wrapped row, or two backspaces otherwise.
        if n > 1 {
            let motion = if (2 + (n - 1) * 8) % 100 == 2 {
                "\r"
            } else {
                "\x08\x08"
            };
            parser.advance(&mut term, format!("{motion}\x1b[1m\x1b[31m👦").as_bytes());
        }
        parser.advance(&mut term, family.as_bytes());
        let layout = term.shell_layout();
        let grid = layout.as_ref().unwrap_or_else(|| term.grid());
        let p = Point::new(Line((n / 50) as i32), Column(n % 50 * 2));
        assert_eq!(grid[p].c, '👨', "{n}");
        if n > 1 {
            let last = Point::new(Line(((n - 1) / 50) as i32), Column((n - 1) % 50 * 2));
            assert_eq!(grid[last].c, '👨', "{n}");
            assert_eq!(grid[last].zerowidth().unwrap().len(), 6, "{n}");
        }
        assert_eq!(
            grid.cursor.point,
            Point::new(Line(((n + 1) / 50) as i32), Column((n + 1) % 50 * 2)),
            "{n}"
        );
    }
}

#[test]
fn repeated_sequences_keep_distinct_skin_tones_on_cache_collisions() {
    use alacritty_terminal::index::Column;
    // Same base, length and final scalar, different intermediate modifiers.
    let mut term = Term::new(Default::default(), &TermSize::new(12, 2), VoidListener);
    let mut parser: Processor = Default::default();
    let mut ids = Vec::new();
    for text in ["👩🏻‍💻", "👩🏻‍💻", "👩🏽‍💻", "👩🏿‍💻", "👩🏻‍💻"]
    {
        parser.advance(&mut term, b"\r");
        parser.advance(&mut term, text.as_bytes());
        let id = display_char(&term.grid()[Line(0)][Column(0)]);
        assert_eq!(crate::font::resolve(id).1.as_deref(), Some(text));
        assert_eq!(term.grid().cursor.point.column, Column(2));
        ids.push(id);
    }
    assert_eq!(ids[0], ids[1]);
    assert_eq!(ids[0], ids[4]);
    assert_ne!(ids[0], ids[2]);
}

#[test]
fn fractional_scroll_tracks_damage_in_the_displayed_viewport() {
    use std::time::Duration;
    let mut term = Term::new(Default::default(), &TermSize::new(160, 60), VoidListener);
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, &b"terminal output\r\n".repeat(90));
    let mut motion = Motion::default();
    let mut screen = Screen::default();
    let now = Instant::now();
    screen.capture(&mut term, &mut motion, now);
    motion.scroll(&mut term, Scroll::Delta(3), now);
    screen.capture(&mut term, &mut motion, now + Duration::from_millis(8));
    assert_eq!(screen.view.offset, 1);
    assert_eq!(term.grid().display_offset(), 3);
    // This row is visible during the animation but clipped at its destination.
    parser.advance(&mut term, b"\x1b[59;1HZ");
    let tick = now + Duration::from_millis(16);
    screen.capture(&mut term, &mut motion, tick);
    assert_eq!(screen.view.offset, 1);
    assert_eq!(screen.raw[((screen.head + 59) % 61) * 160][0], b'Z' as u32);
    let start = Instant::now();
    for _ in 0..1000 {
        screen.capture(&mut term, &mut motion, tick);
        std::hint::black_box(&screen);
    }
    eprintln!(
        "1000 scroll captures {:?}, {} rows per tick",
        start.elapsed(),
        screen.bounds.len()
    );
    assert!(
        screen.bounds.len() <= 2,
        "unchanged integer viewport scanned all rows"
    );
}
