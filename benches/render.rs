//! Offscreen replay with an optional per-frame GPU wait. stdout is CSV, diagnostics go to stderr.
use alacritty_terminal::{Term, event::VoidListener, term::test::TermSize, vte::ansi::Processor};
use apus::{FrameStats, Mode, Renderer, config, motion::Motion};
use std::{
    collections::VecDeque,
    env,
    fmt::Write as _,
    time::{Duration, Instant},
};
use wgpu::*;

const FORMAT: TextureFormat = TextureFormat::Bgra8UnormSrgb;
const TIMESTAMPS: Features =
    Features::TIMESTAMP_QUERY.union(Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);
const WARMUP: usize = 32;
const CASES: [&str; 13] = [
    "expose",
    "cursor",
    "typing",
    "status",
    "pan",
    "scroll",
    "burst",
    "scatter",
    "quarter",
    "redraw",
    "page",
    "cjk",
    "cjk_batch",
];

struct Workload {
    columns: usize,
    rows: usize,
    seed: String,
    frames: Vec<String>,
    pan: bool,
    page: bool,
}

// Encode once outside the timed loop. Random pixels exercise transfer bandwidth,
// while the gradient keeps the same decoded size but compresses well.
fn png_upload(gradient: bool) -> String {
    let mut pixels = Vec::with_capacity(384 * 256 * 3);
    let mut state = 42u32;
    for y in 0..256 {
        for x in 0..384 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            if gradient {
                pixels.extend_from_slice(&[x as u8, y as u8, (x + y) as u8]);
            } else {
                pixels.extend_from_slice(&state.to_le_bytes()[..3]);
            }
        }
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 384, 256);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_filter(if gradient {
            png::Filter::Sub
        } else {
            png::Filter::NoFilter
        });
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&pixels)
            .unwrap();
    }
    let encoded = base64_simd::STANDARD.encode_to_string(bytes);
    let mut upload = String::new();
    let mut header = "a=T,i=1,p=1,C=1,q=2,f=100,c=48,r=12,";
    let mut chunks = encoded.as_bytes().chunks(4096);
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.len() != 0);
        let data = std::str::from_utf8(chunk).unwrap();
        write!(upload, "\x1b_G{header}m={more};{data}\x1b\\").unwrap();
        header = "";
    }
    upload
}

impl Workload {
    fn new(case: &str, width: u32, height: u32, count: usize) -> Self {
        let cell = config::active().cell;
        let columns = (width / cell.width()) as usize;
        let rows = (height / cell.height()) as usize;
        assert!(columns >= 32 && rows >= 4);
        let mut seed = String::new();
        for i in 0..rows * 2 {
            writeln!(
                seed,
                "\x1b[38;5;{}m{:<06}  Apus / 中文  {}\x1b[0m\r",
                16 + i % 216,
                i,
                "-".repeat(columns - 28)
            )
            .unwrap();
        }
        seed.push_str("\r\x1b[2K");
        // 384 x 256 RGB, 96 full Kitty chunks. Build the stream outside timed frames.
        let mut upload = String::new();
        if matches!(case, "image_static" | "image_move" | "image_upload") {
            let chunk = "/wAAAP8AAAD/////".repeat(256);
            for n in 0..96 {
                let header = if n == 0 {
                    "a=T,i=1,p=1,C=1,q=2,f=24,s=384,v=256,c=48,r=12,"
                } else {
                    ""
                };
                write!(
                    upload,
                    "\x1b_G{header}m={};{chunk}\x1b\\",
                    u8::from(n != 95)
                )
                .unwrap();
            }
        } else if matches!(case, "image_png" | "image_png_gradient") {
            upload = png_upload(case == "image_png_gradient");
        }
        if !upload.is_empty() {
            seed.push_str("\x1b[?25l\x1b[H");
            seed.push_str(&upload);
        }
        let frames = (0..count)
            .map(|i| {
                let x = i % (columns - 1) + 1;
                let letter = (b'a' + (i % 26) as u8) as char;
                match case {
                    "image_upload" | "image_png" | "image_png_gradient" => upload.clone(),
                    "image_move" => format!(
                        "\x1b[1;{}H\x1b_Ga=p,i=1,p=1,C=1,q=2,c=48,r=12\x1b\\",
                        i % 16 + 1
                    ),
                    "image_static" | "expose" | "pan" => String::new(),
                    "cursor" => format!("\x1b[{x}G"),
                    "typing" => format!("{}{letter}", if x == 1 { "\r\x1b[K" } else { "" }),
                    "status" => format!(
                        "\r\x1b[38;2;20;220;150m{:03}% [{}{}]\x1b[0m",
                        i % 101,
                        "=".repeat(i % 21),
                        " ".repeat(20 - i % 21)
                    ),
                    "scroll" => format!(
                        "\r\n\x1b[38;5;{}m{:06} INFO worker 中文\x1b[0m",
                        i % 216 + 16,
                        i
                    ),
                    // Use APUS_FRAMES=1 to isolate first use after ASCII warmup.
                    "emoji_cold" if i < WARMUP => String::from("\r\nwarmup"),
                    "emoji_cold" => {
                        let mut symbols = (0x1f300..=0x1faff)
                            .filter_map(char::from_u32)
                            .filter(|&c| unicode_width::UnicodeWidthChar::width(c) == Some(2));
                        let mut data = String::new();
                        for _ in 0..8 {
                            data.push_str("\r\n");
                            data.extend(symbols.by_ref().take(columns / 2 - 1));
                        }
                        data
                    }
                    "emoji" | "emoji_mixed" => {
                        let mixed = ["😀", "👍🏽", "🚀", "👩‍💻", "🇨🇳", "👨‍👩‍👧‍👦", "❤️", "🏳️‍🌈"];
                        let mut data = String::new();
                        for row in 0..8 {
                            data.push_str("\r\n");
                            for col in 0..columns / 2 - 1 {
                                let n = i * 9 + row + col;
                                if case == "emoji" {
                                    data.push(char::from_u32(0x1f600 + (n % 80) as u32).unwrap());
                                } else {
                                    data.push_str(mixed[n % mixed.len()]);
                                }
                            }
                        }
                        data
                    }
                    "burst" => {
                        let mut data = String::new();
                        for row in 0..32 {
                            write!(
                                data,
                                "\r\n\x1b[38;5;{}m[{:07}] worker/{row:02}\x1b[0m \
                                 uploaded {} bytes  状态正常  eta={:04}ms",
                                16 + (row + i) % 216,
                                i * 32 + row,
                                512 * (i + row + 1),
                                (i * 31 + row) % 1000
                            )
                            .unwrap();
                        }
                        data
                    }
                    "scatter" => {
                        let mut data = String::new();
                        for row in (1..=rows).step_by(2) {
                            write!(data, "\x1b[{row};{}H{letter}", (row * 31) % columns + 1)
                                .unwrap();
                        }
                        data
                    }
                    "quarter" => {
                        format!("\x1b[H{}", letter.to_string().repeat(columns * (rows / 4)))
                    }
                    "page" if i % 10 != 0 => String::new(),
                    "redraw" | "page" => format!(
                        "\x1b[H\x1b[38;5;{}m{}\x1b[0m",
                        16 + i % 216,
                        letter.to_string().repeat(columns * rows)
                    ),
                    "cjk_batch" => format!(
                        "\x1b[H{}",
                        (0..256)
                            .map(|j| char::from_u32(0x4e00 + ((i * 256 + j) % 20000) as u32)
                                .unwrap())
                            .collect::<String>()
                    ),
                    "cjk" => format!(
                        "\r{}",
                        (0..4)
                            .map(|j| char::from_u32(0x4e00 + ((i * 4 + j) % 20000) as u32).unwrap())
                            .collect::<String>()
                    ),
                    _ => unreachable!(),
                }
            })
            .collect();
        Self {
            columns,
            rows,
            seed,
            frames,
            pan: case == "pan",
            page: case == "page",
        }
    }
}

struct GpuClock {
    queries: QuerySet,
    resolve: Buffer,
    read: Buffer,
}

impl GpuClock {
    fn new(device: &Device, count: usize) -> Self {
        let queries = device.create_query_set(&QuerySetDescriptor {
            label: None,
            ty: QueryType::Timestamp,
            count: (2 * count) as u32,
        });
        let buffer = |usage| {
            device.create_buffer(&BufferDescriptor {
                label: None,
                size: (16 * count) as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            queries,
            resolve: buffer(BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC),
            read: buffer(BufferUsages::COPY_DST | BufferUsages::MAP_READ),
        }
    }

    fn times(&self, device: &Device, queue: &Queue) -> Vec<f64> {
        let mut cmd = device.create_command_encoder(&Default::default());
        cmd.resolve_query_set(
            &self.queries,
            0..(self.resolve.size() / 8) as u32,
            &self.resolve,
            0,
        );
        cmd.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, self.read.size());
        queue.submit([cmd.finish()]);
        self.read.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        let data = self.read.slice(..).get_mapped_range();
        let scale = f64::from(queue.get_timestamp_period()) / 1000.;
        let times = bytemuck::cast_slice::<_, u64>(&data)
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| p[1].wrapping_sub(p[0]) as f64 * scale)
            .collect();
        drop(data);
        self.read.unmap();
        times
    }
}

#[derive(Default)]
struct Sample {
    parse: f64,
    capture: f64,
    prepare: f64,
    submit: f64,
    elapsed: f64,
    stats: FrameStats,
}
struct Run {
    samples: Vec<Sample>,
    gpu: Vec<f64>,
    wall: f64,
    in_flight: usize,
}
fn us(d: Duration) -> f64 {
    d.as_secs_f64() * 1e6
}
fn percentile(mut v: Vec<f64>, p: usize) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_unstable_by(f64::total_cmp);
    v[(p * v.len()).div_ceil(100) - 1]
}

impl Run {
    fn report(&self, size: (u32, u32), case: &str, mode: &str, round: usize) {
        let n = self.samples.len();
        let avg = |f: fn(&FrameStats) -> usize| {
            self.samples.iter().map(|s| f(&s.stats)).sum::<usize>() as f64 / n as f64
        };
        let pct = |f: fn(&Sample) -> f64, p| percentile(self.samples.iter().map(f).collect(), p);
        let cpu = |s: &Sample| s.capture + s.prepare + s.submit;
        print!(
            "{}x{},{case},{mode},{round},{n},{}",
            size.0, size.1, self.in_flight
        );
        for v in [
            pct(|s| s.parse, 50),
            pct(|s| s.capture, 50),
            pct(|s| s.prepare, 50),
            pct(|s| s.submit, 50),
            pct(|s| s.capture + s.prepare, 50),
            pct(cpu, 50),
            pct(cpu, 95),
            percentile(self.gpu.clone(), 50),
            percentile(self.gpu.clone(), 95),
            pct(|s| s.elapsed, 50),
            pct(|s| s.elapsed, 95),
            self.wall / n as f64,
            pct(|s| s.stats.grid_bytes as f64, 50),
            avg(|s| s.grid_bytes),
            avg(|s| s.grid_writes),
            avg(|s| s.shaded_pixels as usize),
            avg(|s| s.copied_pixels as usize),
            avg(|s| s.glyphs),
            avg(|s| s.glyph_bytes),
            avg(|s| s.staged_bytes as usize),
        ] {
            print!(",{v:.3}");
        }
        println!();
    }
}

fn replay(
    device: &Device,
    queue: &Queue,
    texture: &Texture,
    work: &Workload,
    clock: Option<&GpuClock>,
    path: (Mode, &str),
    in_flight: usize,
) -> Run {
    let (mode, label) = path;
    let threaded = matches!(label, "threaded" | "auto" | "legacy" | "reuse" | "ring");
    let mut deferred = None;
    let mut pipeline = threaded.then(|| apus::Pipeline::new(queue.clone()).unwrap());
    let theme = config::active();
    let mut renderer = match label {
        "legacy" => Renderer::with_upload(device, queue, FORMAT, mode, apus::UploadMode::Legacy),
        "reuse" => Renderer::with_upload(device, queue, FORMAT, mode, apus::UploadMode::Reuse),
        "ring" => Renderer::with_upload(device, queue, FORMAT, mode, apus::UploadMode::Ring),
        _ => Renderer::with_cell(device, queue, FORMAT, mode, theme.cell),
    };
    let mut term = Term::new(
        Default::default(),
        &TermSize::new(work.columns, work.rows),
        VoidListener,
    );
    let mut parser: Processor = Default::default();
    let mut motion = Motion::with_cell(theme.cell);
    motion.set_theme(&theme);
    term.set_graphics_cell(theme.cell.width(), theme.cell.height());
    parser.advance(&mut term, work.seed.as_bytes());
    let mut samples = Vec::with_capacity(work.frames.len() - WARMUP);
    let mut pending = VecDeque::with_capacity(in_flight);
    let throttle = |pending: &mut VecDeque<SubmissionIndex>, submission| {
        // With a pipeline, wait on the oldest submitted frame, not the latest.
        // Zero removes the cap for stress testing driver backpressure.
        if in_flight != 0 {
            pending.push_back(submission);
            if pending.len() == in_flight {
                device
                    .poll(PollType::Wait {
                        submission_index: pending.pop_front(),
                        timeout: None,
                    })
                    .unwrap();
            }
        }
    };
    let start = Instant::now();
    let mut timed = start;
    for (i, frame) in work.frames.iter().enumerate() {
        let now = start + Duration::from_millis(i as u64 * 16);
        let measured = i >= WARMUP;
        let clock = clock.filter(|_| measured);
        if i == WARMUP {
            if let Some(p) = &mut pipeline {
                p.finish();
            }
            device.poll(PollType::wait_indefinitely()).unwrap();
            pending.clear();
            deferred = None;
            timed = Instant::now();
        }
        let t = Instant::now();
        if work.page && i % 10 == 0 {
            motion.navigate(&mut term, now)
        }
        parser.advance(&mut term, frame.as_bytes());
        if work.pan {
            motion.pan(&mut term, if i % 80 < 40 { 2. } else { -2. }, now);
        }
        let a = Instant::now();
        motion.set_theme(&theme);
        renderer.capture(&mut term, &mut motion, now);
        let b = Instant::now();
        renderer.prepare();
        let c = Instant::now();
        if let Some(p) = &mut pipeline
            && let Some(index) = p.finish()
        {
            throttle(&mut pending, index);
        }
        if let Some(index) = deferred.take() {
            throttle(&mut pending, index);
        }
        let mut cmd = device.create_command_encoder(&Default::default());
        if let Some(clock) = clock {
            cmd.write_timestamp(&clock.queries, ((i - WARMUP) * 2) as u32)
        }
        let stats = renderer.encode(&mut cmd, texture);
        if let Some(clock) = clock {
            cmd.write_timestamp(&clock.queries, ((i - WARMUP) * 2 + 1) as u32)
        }
        let submit;
        if let Some(p) = &mut pipeline
            && (label == "threaded" || apus::Pipeline::worthwhile(&stats))
        {
            p.submit(cmd.finish(), None);
            submit = us(c.elapsed());
        } else {
            let submission = queue.submit([cmd.finish()]);
            submit = us(c.elapsed());
            if label == "deferred" {
                deferred = Some(submission);
            } else {
                throttle(&mut pending, submission);
            }
        }
        let elapsed = if in_flight == 1 {
            us(t.elapsed())
        } else {
            f64::NAN
        };
        if measured {
            samples.push(Sample {
                parse: us(a - t),
                capture: us(b - a),
                prepare: us(c - b),
                submit,
                elapsed,
                stats,
            });
        }
    }
    if let Some(p) = &mut pipeline {
        p.finish();
    }
    device.poll(PollType::wait_indefinitely()).unwrap();
    let wall = us(timed.elapsed());
    let gpu = clock.map(|c| c.times(device, queue)).unwrap_or_default();
    Run {
        samples,
        gpu,
        wall,
        in_flight,
    }
}

fn main() {
    let var = |key, default| {
        env::var(key)
            .map(|s| s.parse::<usize>().unwrap())
            .unwrap_or(default)
    };
    // Cargo also runs harness-free benches under test --all-targets.
    if !env::args().any(|arg| arg == "--bench") {
        return;
    }
    let themes = env::var("APUS_BENCH_THEMES").ok().map(|names| {
        config::init();
        let cfg = config::get();
        let themes: Vec<_> = names
            .split(',')
            .map(|name| {
                cfg.find(name.trim())
                    .unwrap_or_else(|| panic!("unknown theme {name}"))
                    .clone()
            })
            .collect();
        assert!(
            themes.iter().all(|t| t.cell == themes[0].cell),
            "compare themes of the same cell size"
        );
        config::activate(themes[0].clone());
        themes
    });
    let in_flight = var("APUS_IN_FLIGHT", 1);
    let frames = var("APUS_FRAMES", 128);
    let rounds = var("APUS_ROUNDS", 3);
    assert!((1..=4096).contains(&frames) && rounds > 0 && in_flight <= 4096);
    let adapter = apus::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let features = if adapter.features().contains(TIMESTAMPS) && var("APUS_TIMESTAMPS", 1) != 0 {
        TIMESTAMPS
    } else {
        Features::empty()
    };
    eprintln!(
        "GPU {:?}, timestamps {}, warmup {WARMUP}, measured {frames}, rounds {rounds}, frames in flight {in_flight}",
        adapter.get_info(),
        !features.is_empty()
    );
    let (device, queue) = apus::block_on(adapter.request_device(&DeviceDescriptor {
        required_features: features,
        ..Default::default()
    }))
    .unwrap();
    let clock = (!features.is_empty()).then(|| GpuClock::new(&device, frames));
    println!(
        "size,case,mode,round,n,in_flight,parse_p50_us,capture_p50_us,prepare_p50_us,submit_p50_us,grid_p50_us,cpu_p50_us,cpu_p95_us,gpu_p50_us,gpu_p95_us,wall_p50_us,wall_p95_us,wall_mean_us,grid_bytes_p50,grid_bytes,writes,shaded_px,copied_px,new_glyphs,glyph_input_bytes,staged_bytes"
    );
    for size in env::var("APUS_SIZES")
        .unwrap_or_else(|_| "1000x660,1920x1080".into())
        .split(',')
    {
        let (width, height) = size.split_once('x').unwrap();
        let (width, height) = (width.parse().unwrap(), height.parse().unwrap());
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("stand-in for a new swapchain image"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for case in env::var("APUS_CASES")
            .unwrap_or_else(|_| CASES.join(","))
            .split(',')
        {
            assert!(
                CASES.contains(&case)
                    || matches!(
                        case,
                        "emoji"
                            | "emoji_mixed"
                            | "emoji_cold"
                            | "image_static"
                            | "image_move"
                            | "image_upload"
                            | "image_png"
                            | "image_png_gradient"
                    ),
                "unknown workload {case}"
            );
            let work = Workload::new(case, width, height, frames + WARMUP);
            for round in 1..=rounds {
                // Rotate theme order like renderer order to balance warm-cache effects.
                if let Some(themes) = &themes {
                    for i in 0..themes.len() {
                        let theme = &themes[(round - 1 + i) % themes.len()];
                        config::activate(theme.clone());
                        replay(
                            &device,
                            &queue,
                            &texture,
                            &work,
                            clock.as_ref(),
                            (Mode::Incremental, "incremental"),
                            in_flight,
                        )
                        .report((width, height), case, &theme.name, round);
                    }
                    continue;
                }
                let mut modes = vec![
                    ("full", Mode::Full),
                    ("direct", Mode::Direct),
                    ("incremental", Mode::Incremental),
                ];
                #[cfg(feature = "bench-ab")]
                match case {
                    "cjk" => modes.push(("naive", Mode::NaiveRaster)),
                    "scatter" => modes.push(("unbatched", Mode::Unbatched)),
                    _ => {}
                }
                if var("APUS_PIPELINE_AB", 0) == 1 {
                    assert!(
                        in_flight >= 2,
                        "use APUS_IN_FLIGHT >= 2 for throughput comparisons"
                    );
                    modes = vec![
                        ("incremental", Mode::Incremental),
                        ("deferred", Mode::Incremental),
                        ("threaded", Mode::Incremental),
                        ("auto", Mode::Incremental),
                    ];
                }
                if var("APUS_UPLOAD_AB", 0) == 1 {
                    assert!(
                        in_flight >= 2,
                        "use APUS_IN_FLIGHT >= 2 for upload comparisons"
                    );
                    modes = vec![
                        ("legacy", Mode::Incremental),
                        ("reuse", Mode::Incremental),
                        ("ring", Mode::Incremental),
                    ];
                }
                let offset = (round - 1) % modes.len();
                modes.rotate_left(offset);
                for (label, mode) in modes {
                    replay(
                        &device,
                        &queue,
                        &texture,
                        &work,
                        clock.as_ref(),
                        (mode, label),
                        in_flight,
                    )
                    .report((width, height), case, label, round);
                }
            }
        }
    }
}
