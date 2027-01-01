use alacritty_terminal::{
    Term,
    event::{Event, EventListener},
    index::{Column, Line, Point},
    term::{Config, test::TermSize},
    vte::ansi::Processor,
};
use std::cell::RefCell;

#[derive(Default)]
struct Log(RefCell<Vec<Event>>);
impl EventListener for &Log {
    fn send_event(&self, event: Event) {
        self.0.borrow_mut().push(event);
    }
}

fn run<'a>(log: &'a Log, bytes: &[u8]) -> Term<&'a Log> {
    let mut term = Term::new(
        Config {
            kitty_keyboard: true,
            ..Default::default()
        },
        &TermSize::new(8, 8),
        log,
    );
    let mut parser: Processor = Default::default();
    parser.advance(&mut term, bytes);
    term
}

fn row(term: &Term<&Log>, line: i32) -> String {
    term.grid()[Line(line)][..].iter().map(|c| c.c).collect()
}

#[test]
fn erase_above_on_second_line_clears_first_line() {
    let log = Log::default();
    let term = run(&log, b"first\r\nsecond\x1b[2;3H\x1b[1J");
    assert_eq!(row(&term, 0), "        ");
    assert_eq!(row(&term, 1), "   ond  ");
}

#[test]
fn delete_to_margin_preserves_prefix() {
    let log = Log::default();
    for n in [1, 3, 4, 8, 99] {
        let term = run(&log, format!("abcdefgh\x1b[6G\x1b[{n}P").as_bytes());
        assert_eq!(
            row(&term, 0),
            if n == 1 { "abcdegh " } else { "abcde   " },
            "count {n}"
        );
    }
}

#[test]
fn origin_relative_motion_applies_margin_once() {
    let log = Log::default();
    for (motion, line, col) in [
        ("5G", 3, 4),
        ("A", 2, 2),
        ("B", 4, 2),
        ("E", 4, 0),
        ("F", 2, 0),
        ("99A", 2, 2),
        ("99B", 5, 2),
        ("?6l", 0, 0),
    ] {
        let term = run(
            &log,
            format!("\x1b[3;6r\x1b[?6h\x1b[2;3H\x1b[{motion}").as_bytes(),
        );
        assert_eq!(
            term.grid().cursor.point,
            Point::new(Line(line), Column(col)),
            "{motion}"
        );
    }
}

#[test]
fn origin_report_is_relative_to_top_margin() {
    let log = Log::default();
    run(&log, b"\x1b[3;6r\x1b[?6h\x1b[2;3H\x1b[6n");
    assert!(
        log.0
            .borrow()
            .iter()
            .any(|e| matches!(e, Event::PtyWrite(s) if s == "\x1b[2;3R"))
    );
}

#[test]
fn invalid_margins_preserve_existing_region() {
    let log = Log::default();
    let term = run(&log, b"\x1b[3;6r\x1b[?6h\x1b[20;30r\x1b[H");
    assert_eq!(term.grid().cursor.point.line, Line(2));
}

#[test]
fn reset_clears_window_title() {
    let log = Log::default();
    run(&log, b"\x1b]2;running\x07\x1bc");
    let events = log.0.borrow();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Title(t) if t == "running"))
    );
    assert!(events.iter().any(|e| matches!(e, Event::ResetTitle)));
}

#[test]
fn keyboard_stack_evicts_oldest_mode() {
    let log = Log::default();
    let mut data = b"\x1b[>1u".to_vec();
    data.extend(b"\x1b[>2u".repeat(4096));
    data.extend(b"\x1b[<4096u\x1b[?u");
    run(&log, &data);
    assert!(
        log.0
            .borrow()
            .iter()
            .any(|e| matches!(e, Event::PtyWrite(s) if s == "\x1b[?0u"))
    );
}

#[test]
fn keyboard_set_updates_current_stack_entry() {
    let log = Log::default();
    run(&log, b"\x1b[>1u\x1b[=2;2u\x1b[>4u\x1b[<u\x1b[?u");
    assert!(
        log.0
            .borrow()
            .iter()
            .any(|e| matches!(e, Event::PtyWrite(s) if s == "\x1b[?3u"))
    );
}

#[test]
fn unchanged_titles_do_not_flood_the_window_queue() {
    let log = Log::default();
    let mut input = b"\x1b]2;building\x07".repeat(1000);
    input.extend(b"\x1b[22t\x1b]2;finished\x07\x1b[23t");
    run(&log, &input);
    let events = log.0.borrow();
    let titles: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Title(title) => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(titles.len(), 3);
    assert_eq!(titles, ["building", "finished", "building"]);
}

#[test]
fn color_and_cell_queries_preserve_order_and_snapshot_overrides() {
    use alacritty_terminal::event::WindowSize;
    let log = Log::default();
    run(
        &log,
        b"\x1b]10;#123456\x07\x1b]10;?\x07\x1b[16t\x1b]110\x07\x1b]10;?\x1b\\\x1b[?u",
    );
    let theme = &apus::theme::THEMES[0];
    let replies: Vec<_> = log
        .0
        .borrow()
        .iter()
        .filter_map(|event| match event {
            Event::ColorRequest(index, reply) => Some(reply(theme.terminal_color(*index))),
            Event::TextAreaSizeRequest(reply) => Some(reply(WindowSize {
                num_lines: 8,
                num_cols: 8,
                cell_width: 13,
                cell_height: 29,
            })),
            Event::PtyWrite(value) => Some(value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        replies,
        [
            "\x1b]10;rgb:1212/3434/5656\x07",
            "\x1b[6;29;13t",
            "\x1b]10;rgb:d6d6/dede/efef\x1b\\",
            "\x1b[?0u",
        ]
    );
}

#[test]
fn kitty_all_flag_combinations_and_screen_stacks() {
    use alacritty_terminal::{term::TermMode, vte::ansi::KeyboardModes};
    for flags in 0..32 {
        let log = Log::default();
        let sequence = format!(
            "\x1b[={flags}u\x1b[?u\x1b[?1049h\x1b[?u\x1b[>31u\x1b[=5;3u\x1b[?u\x1b[?1049l\x1b[?u\x1b[>u\x1b[?u\x1b[<u\x1b[?u"
        );
        let term = run(&log, sequence.as_bytes());
        let replies: Vec<_> = log
            .0
            .borrow()
            .iter()
            .filter_map(|event| {
                if let Event::PtyWrite(reply) = event {
                    Some(reply.clone())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            replies,
            [flags, 0, 26, flags, 0, flags].map(|value| format!("\x1b[?{value}u"))
        );
        assert_eq!(
            *term.mode() & TermMode::KITTY_KEYBOARD_PROTOCOL,
            TermMode::from(KeyboardModes::from_bits_retain(flags))
        );
    }
}
