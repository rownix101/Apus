//! Isolate scrollback growth from the window, PTY and cursor report.
use alacritty_terminal::{
    grid::Grid,
    index::{Column, Line},
    term::cell::Cell,
    vte::ansi::Color,
};
use std::{
    hint::black_box,
    time::{Duration, Instant},
};

#[test]
#[ignore = "latency benchmark, run in release mode"]
fn single_line_growth() {
    let gap = std::env::var("APUS_SCROLL_GAP_US")
        .map(|s| s.parse().expect("APUS_SCROLL_GAP_US must be a number"))
        .unwrap_or(23);
    let interval = Duration::from_micros(gap);
    for text in ["", "a very short line"] {
        let mut samples = Vec::with_capacity(30 * 1000);
        for run in 0..30 {
            let mut grid = Grid::<Cell>::new(30, 100, 10_000);
            for line in 0..1000 {
                let start = Instant::now();
                grid.scroll_up::<Color>(&(Line(0)..Line(30)), 1);
                if !text.is_empty() {
                    let cells = &mut grid[Line(29)][Column(0)..Column(text.len())];
                    for (cell, byte) in cells.iter_mut().zip(text.bytes()) {
                        cell.c = byte as char;
                    }
                }
                black_box(&grid);
                if run >= 3 && line > 0 {
                    samples.push(start.elapsed().as_nanos());
                }
                // Exclude the pause and avoid OS sleep granularity.
                while start.elapsed() < interval {
                    std::hint::spin_loop();
                }
            }
        }
        samples.sort_unstable();
        let permille = |p: usize| samples[samples.len() * p / 1000];
        let slow = samples.len() - samples.partition_point(|&ns| ns <= 500);
        println!(
            "{text:?} gap {gap} us  grid ns  p50 {}  p95 {}  p99 {}  p99.9 {}  >500 ns {slow}/{}",
            permille(500),
            permille(950),
            permille(990),
            permille(999),
            samples.len()
        );
    }
}
