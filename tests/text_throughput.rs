//! Replay terminal output without a PTY, window or GPU.
use alacritty_terminal::{Term, event::VoidListener, term::test::TermSize, vte::ansi::Processor};
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "throughput benchmark, run in release mode"]
fn text_throughput() {
    let ascii = "abcdefghij".repeat(10);
    let cjk = "终端日志行".repeat(10);
    let mixed = "CPU 中文  ".repeat(10);
    for (name, unit) in [
        ("cjk_redraw", format!("\r{cjk}")),
        ("mixed_redraw", format!("\r{mixed}")),
        ("alternate", format!("\r{cjk}\r{ascii}")),
        ("ascii_redraw", format!("\r{ascii}")),
        ("cjk_scroll", format!("{cjk}\r\n")),
        ("ascii_scroll", format!("{ascii}\r\n")),
        ("cjk_wrap", "终端持续输出日志任务完成".repeat(9)),
        (
            "multilingual",
            "Καλημέρα Привет café こんにちは 안녕하세요 ".repeat(2) + "\r\n",
        ),
    ] {
        let mut term = Term::new(Default::default(), &TermSize::new(100, 30), VoidListener);
        let mut parser: Processor = Default::default();
        parser.advance(&mut term, b"\x1b[?1049h");
        let data = unit.repeat(16384 / unit.len());
        let mut samples = Vec::new();
        for i in 0..8 {
            let start = Instant::now();
            for _ in 0..256 {
                parser.advance(&mut term, black_box(data.as_bytes()));
            }
            black_box(&term);
            if i > 0 {
                samples.push(start.elapsed());
            }
        }
        samples.sort_unstable();
        let mib = (data.len() * 256) as f64 / 1048576.;
        println!("{name} {:.1} MiB/s", mib / samples[3].as_secs_f64());
    }
}
