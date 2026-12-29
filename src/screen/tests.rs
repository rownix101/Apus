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
    for id in 0..4096 {
        for flags in 0..16 {
            let [a, b] = pack(id, [0, 0xff0180, 0x80feff, flags]);
            assert_eq!(a & 0xffffff, 0xff0180);
            assert_eq!(b & 0xffffff, 0x80feff);
            assert_eq!((a >> 24) | ((b >> 16) & 0xf00), id);
            assert_eq!(b >> 28, flags);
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
