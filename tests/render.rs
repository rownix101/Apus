//! Differential testing against complete redraws, always using fresh output textures.
use alacritty_terminal::{
    Term,
    event::VoidListener,
    grid::Scroll,
    term::{Config, test::TermSize},
    vte::ansi::Processor,
};
use apus::{CELL_HEIGHT, CELL_WIDTH, FrameStats, Mode, Renderer, motion::Motion};
use std::time::{Duration, Instant};
use wgpu::*;

const FORMAT: TextureFormat = TextureFormat::Bgra8UnormSrgb;
struct Replay {
    term: Term<VoidListener>,
    parser: Processor,
    motion: Motion,
    renderer: Renderer,
}
#[derive(Debug, Clone, Copy)]
enum Step<'a> {
    Data(&'a str),
    Resize(u32, u32),
    Pan(f32),
    Wheel(Scroll),
    Navigate,
    NoCopy,
}

struct Compare {
    device: Device,
    queue: Queue,
    paths: [Replay; 3],
    size: Extent3d,
    now: Instant,
    frame: usize,
    pixels: Vec<u8>,
}
impl Compare {
    fn new() -> Self {
        let adapter =
            apus::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
        let (device, queue) = apus::block_on(adapter.request_device(&Default::default())).unwrap();
        let paths = [Mode::Full, Mode::Direct, Mode::Incremental].map(|mode| Replay {
            term: Term::new(
                Config {
                    scrolling_history: 12,
                    ..Default::default()
                },
                &TermSize::new(16, 5),
                VoidListener,
            ),
            parser: Default::default(),
            motion: Default::default(),
            renderer: Renderer::with_upload(
                &device,
                &queue,
                FORMAT,
                mode,
                match mode {
                    Mode::Full => apus::UploadMode::Legacy,
                    Mode::Direct => apus::UploadMode::Reuse,
                    _ => apus::UploadMode::Ring,
                },
            ),
        });
        Self {
            device,
            queue,
            paths,
            size: Extent3d {
                width: 167,
                height: 113,
                depth_or_array_layers: 1,
            },
            now: Instant::now(),
            frame: 0,
            pixels: Vec::new(),
        }
    }

    fn step(&mut self, step: Step) -> FrameStats {
        self.frame += 1;
        self.now += Duration::from_millis(17);
        if let Step::Resize(width, height) = step {
            self.size.width = width;
            self.size.height = height;
        }
        let size = self.size;
        let pitch = (size.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
        let len = (pitch * size.height) as usize;
        let read = self.device.create_buffer(&BufferDescriptor {
            label: None,
            size: (len * self.paths.len()) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut cmd = self.device.create_command_encoder(&Default::default());
        let mut stats = FrameStats::default();
        for (i, path) in self.paths.iter_mut().enumerate() {
            let mut usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;
            if !matches!(step, Step::NoCopy) {
                usage |= TextureUsages::COPY_DST
            }
            let output = self.device.create_texture(&TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: FORMAT,
                usage,
                view_formats: &[],
            });
            match step {
                Step::Data(data) => path.parser.advance(&mut path.term, data.as_bytes()),
                Step::Resize(w, h) => {
                    path.motion = Motion::default();
                    path.term.resize(TermSize::new(
                        (w / CELL_WIDTH).max(2) as usize,
                        (h / CELL_HEIGHT).max(1) as usize,
                    ))
                }
                Step::Pan(px) => path.motion.pan(&mut path.term, px, self.now),
                Step::Wheel(action) => path.motion.scroll(&mut path.term, action, self.now),
                Step::Navigate => path.motion.navigate(&mut path.term, self.now),
                Step::NoCopy => {}
            }
            path.renderer
                .capture(&mut path.term, &mut path.motion, self.now);
            path.renderer.prepare();
            stats = path.renderer.encode(&mut cmd, &output);
            cmd.copy_texture_to_buffer(
                output.as_image_copy(),
                TexelCopyBufferInfo {
                    buffer: &read,
                    layout: TexelCopyBufferLayout {
                        offset: (i * len) as u64,
                        bytes_per_row: Some(pitch),
                        rows_per_image: None,
                    },
                },
                size,
            );
        }
        self.queue.submit([cmd.finish()]);
        read.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        self.device.poll(PollType::wait_indefinitely()).unwrap();
        let data = read.slice(..).get_mapped_range();
        let reference = &data[..len];
        self.pixels.clear();
        self.pixels.extend_from_slice(reference);
        for (name, actual) in ["direct", "incremental"]
            .iter()
            .zip(data[len..].chunks_exact(len))
        {
            if let Some(ix) = reference.iter().zip(actual).position(|(a, b)| a != b) {
                panic!(
                    "frame {} {step:?} {name} pixel ({},{}), channel {} expected {}, got {}, stats {stats:?}",
                    self.frame,
                    (ix % pitch as usize) / 4,
                    ix / pitch as usize,
                    ix % 4,
                    reference[ix],
                    actual[ix]
                );
            }
        }
        stats
    }
}

#[test]
#[ignore = "requires Vulkan, fontconfig and CJK fonts"]
fn gpu_decodes_high_atlas_slots_and_true_colour() {
    use Step::*;
    let render = |fill: bool| {
        let mut c = Compare::new();
        c.step(Resize(800, 220));
        // The final frame must reuse this slot even after growing the atlas.
        c.step(Data("A"));
        if fill {
            let chars = (0..360)
                .map(|i| char::from_u32(0x5000 + i).unwrap())
                .collect::<String>();
            assert!(c.step(Data(&chars)).glyphs > 255);
        }
        c.step(Data(
            "\x1b[?25l\x1b[2J\x1b[H\x1b[1;4;9;38;2;255;1;128;48;2;128;254;255m中A",
        ));
        let pitch = (c.size.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT) as usize;
        let pixel = |x: usize, y: usize| {
            let i = y * pitch + 4 * x;
            &c.pixels[i..i + 4]
        };
        // BGRA8 sRGB, including both halves of the double-width underline.
        assert_eq!(pixel(1, 0), [255, 254, 128, 255]);
        assert_eq!(pixel(1, 11), [128, 1, 255, 255]);
        assert_eq!(pixel(17, 19), [128, 1, 255, 255]);
        c.pixels
    };
    assert!(
        render(false) == render(true),
        "slot high bits changed the rendered glyph"
    );
}

#[test]
#[ignore = "requires Vulkan and fontconfig"]
fn page_reuse_survives_interrupts_and_pending_pty_output() {
    use Step::*;
    let mut c = Compare::new();
    c.step(Data("\x1b[?25l\x1b[41m\x1b[2J"));
    for colour in [42, 43, 44, 45, 46] {
        c.step(Navigate);
        let page = c.step(Data(&format!("\x1b[{colour}m\x1b[2J")));
        if colour > 42 {
            // With capacity for two pages, only one new page crosses the bus.
            assert!(page.grid_bytes <= 32 + 16 * 6 * 8, "{page:?}");
        }
        let tick = c.step(Data(""));
        assert_eq!(tick.grid_bytes, 8);
        c.step(Data("\x1b[3;7Hx"));
    }
    c.step(Data("\x1b[5;1H\r\nroll"));
    for _ in 0..10 {
        c.step(Data(""));
    }
    // A navigation event can capture a different snapshot than the last
    // displayed frame if the PTY writes before the next window draw.
    for path in &mut c.paths {
        path.parser.advance(&mut path.term, b"\x1b[42m\x1b[2J");
        path.motion.navigate(&mut path.term, c.now);
    }
    c.step(Data("\x1b[43m\x1b[2J"));
    c.step(Data(""));
    c.step(Resize(320, 201));
    c.step(Data("resized"));
}

#[test]
#[ignore = "requires Vulkan, fontconfig and CJK fonts"]
fn incremental_matches_full() {
    use Step::*;
    let mut c = Compare::new();
    c.step(Data(""));
    let idle = c.step(Data(""));
    assert_eq!((idle.grid_bytes, idle.shaded_pixels), (0, 0));
    assert_eq!(idle.copied_pixels, 167 * 113);
    let typed = c.step(Data("A"));
    assert!(typed.grid_bytes <= 16 && typed.shaded_pixels <= 400);
    let cursor = c.step(Data(""));
    assert_eq!(cursor.grid_bytes, 8);
    assert!(cursor.shaded_pixels < 200);
    for data in [
        "B中C字",
        "\x1b[1;4Hx",
        "\x1b[2;14H中文",
        "\x1b[1;5H\x1b[4;9;7mA",
        "\x1b[0m\x1b[?25l",
        "\x1b[?25h",
        "\x1b[38;2;1;33;88m\x1b[48;5;57mA\x1b[K",
        "\x1b[H\x1b[5P",
        "\x1b[110X",
        "\x1b[4hTEST\x1b[4l",
        "\x1b[?1049h",
        "\x1b[31mALT",
        "\x1b[?1049l",
        "\x1b[0m\x1b[2J\x1b[H",
    ] {
        c.step(Data(data));
    }
    for i in 0..39 {
        c.step(Data(&format!("\r\n\x1b[38;5;{}m{:02} 中文", 33 + i, i)));
    }
    for step in [
        Pan(3.),
        Pan(17.),
        Pan(8.),
        Pan(-19.),
        Data("\x1b[5;2Hx"),
        Wheel(Scroll::PageUp),
        Data(""),
        Data("\r\nnext"),
        Wheel(Scroll::PageDown),
        Data(""),
        Pan(1.),
        Wheel(Scroll::Bottom),
        Navigate,
        Data("\x1b[2J\x1b[HB"),
        Data(""),
        Data(""),
        Data(""),
        Data(""),
        Data(""),
        Data(""),
        Data(""),
        Data(""),
        NoCopy,
        Data(""),
        Resize(161, 110),
        Resize(120, 88),
        Resize(300, 180),
        Resize(7, 7),
        Resize(240, 100),
        Data("restored"),
    ] {
        c.step(step);
    }
    c.step(Resize(240, 440));
    let scatter = c.step(Data(
        "\x1b[1;1Ha\x1b[3;2Hb\x1b[6;7Hc\x1b[8;3Hd\x1b[9;6He\x1b[10;3Hf",
    ));
    assert_eq!(scatter.grid_writes, 1);
    assert!(scatter.grid_bytes <= 12 * 7 + 4);
    c.step(Data(
        "\x1b[1;1H1\x1b[3;2H2\x1b[6;7H3\x1b[8;3H4\x1b[9;6H5\x1b[10;3H6",
    ));
    c.step(Resize(240, 100));
    let dense = c.step(Data(&format!("\x1b[H{}", "x".repeat(24 * 4))));
    assert_eq!(dense.copied_pixels, 0);
    c.step(Data("\x1b[H!"));
    c.step(Data("?"));
    // Move across the ring seam while both the scroll and cursor animate.
    for _ in 0..7 {
        c.step(Data("\r\nline"));
    }
    c.step(Data("\x1b[1;5H"));
    for _ in 0..6 {
        c.step(Pan(13.5));
    }
    c.step(Wheel(Scroll::Bottom));
    // Fill the atlas, leaving row 6 untouched. A slot reset must remap that
    // row as well as the 5 dirty rows, including its ASCII cache entries.
    c.step(Resize(480, 134));
    c.step(Data("\x1b[?25l\x1b[2J\x1b[6;1HA中"));
    let mut rebuilt = false;
    for i in 0..72 {
        let chars = (0..120)
            .map(|j| char::from_u32(0x4e00 + i * 120 + j).unwrap())
            .collect::<String>();
        let stats = c.step(Data(&format!("\x1b[H{chars}")));
        rebuilt |= stats.glyphs > 120;
    }
    assert!(rebuilt, "expected an atlas reset with CJK fonts");
    c.step(Data("!"));
}

#[test]
#[ignore = "requires Vulkan and fontconfig"]
fn pipelined_frames_match_inline_before_queue_drain() {
    let Compare {
        device,
        queue,
        paths,
        size,
        now,
        ..
    } = Compare::new();
    let pitch = (size.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
    let stride = u64::from(pitch) * u64::from(size.height);
    let frames = 32;
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 2 * frames * stride,
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut worker = apus::Pipeline::new(queue.clone()).unwrap();
    for (pass, mut path) in paths.into_iter().step_by(2).enumerate() {
        let output = device.create_texture(&TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT
                | TextureUsages::COPY_SRC
                | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for i in 0..frames {
            let data = format!("\r\n\x1b[38;5;{}m日志 {i:02} abc", 16 + i);
            path.parser.advance(&mut path.term, data.as_bytes());
            path.renderer.capture(
                &mut path.term,
                &mut path.motion,
                now + Duration::from_millis(i * 17),
            );
            path.renderer.prepare();
            worker.finish();
            let mut cmd = device.create_command_encoder(&Default::default());
            path.renderer.encode(&mut cmd, &output);
            cmd.copy_texture_to_buffer(
                output.as_image_copy(),
                TexelCopyBufferInfo {
                    buffer: &read,
                    layout: TexelCopyBufferLayout {
                        offset: (pass as u64 * frames + i) * stride,
                        bytes_per_row: Some(pitch),
                        rows_per_image: None,
                    },
                },
                size,
            );
            if pass == 1 && i % 5 != 0 {
                worker.submit(cmd.finish(), None);
            } else {
                queue.submit([cmd.finish()]);
            }
        }
    }
    drop(worker);
    read.slice(..).map_async(MapMode::Read, |r| r.unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    let pixels = read.slice(..).get_mapped_range();
    let (reference, actual) = pixels.split_at((stride * frames) as usize);
    if let Some(pos) = reference.iter().zip(actual).position(|(a, b)| a != b) {
        panic!("pipeline pixel mismatch on frame {}", pos as u64 / stride);
    }
}

#[test]
#[ignore = "requires Vulkan, fontconfig and CJK fonts"]
fn zoomed_glyphs_and_scrolling_match_full_redraw() {
    use Step::*;
    let mut c = Compare::new();
    for steps in [-4, 1, 14] {
        let cell = apus::CellSize::default().zoom(steps);
        let (w, h) = (cell.width(), cell.height());
        c.size.width = w * 16 + 3;
        c.size.height = h * 5 + 2;
        for (path, mode) in c
            .paths
            .iter_mut()
            .zip([Mode::Full, Mode::Direct, Mode::Incremental])
        {
            path.renderer = Renderer::with_cell(&c.device, &c.queue, FORMAT, mode, cell);
            path.motion = Motion::with_cell(cell);
        }
        c.step(Data("\x1bc\x1b[?25l\x1b[38;2;255;255;255;48;2;0;0;0m中"));
        let pitch = (c.size.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
        for half in 0..2 {
            assert!(
                (0..h).any(|y| (0..w)
                    .any(|x| { c.pixels[(y * pitch + (half * w + x) * 4) as usize] > 80 })),
                "missing half {half} at width {w}"
            );
        }
        c.step(Data("\x1b[?25hA\x1b[4mB\x1b[0m"));
        c.step(Data("\r\n1\r\n2\r\n3\r\n4\r\n5\r\n6"));
        c.step(Pan(h as f32 * 0.6));
        c.step(Wheel(Scroll::Delta(1)));
        c.step(Data(""));
        c.step(NoCopy);
    }
}

#[test]
#[ignore = "requires Vulkan, fontconfig and Noto Color Emoji"]
fn color_emoji_and_combining_input_match_full_redraw() {
    let mut c = Compare::new();
    c.step(Step::Data("\x1b[?25l😀"));
    let pitch = (c.size.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT) as usize;
    for col in 0..2 {
        assert!(
            (0..CELL_HEIGHT as usize).any(|y| {
                let start = y * pitch + col * CELL_WIDTH as usize * 4;
                c.pixels[start..start + CELL_WIDTH as usize * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[2] > 180 && p[1] > 100 && p[0] < 95)
            }),
            "missing yellow face in column {col}"
        );
    }
    let added = c.step(Step::Data("😃"));
    assert_eq!(
        added.glyph_bytes,
        (2 * CELL_WIDTH * CELL_HEIGHT + 1) as usize * 4
    );
    assert_eq!(c.step(Step::Data("😃")).glyph_bytes, 0);
    for text in [
        "e",
        "\u{301}",
        "か",
        "\u{3099}",
        "🚀🐱🌈",
        "🦀",
        "\r\n👩\u{200d}💻",
    ] {
        c.step(Step::Data(text));
    }
    c.step(Step::Data("\x1b[2J\x1b[H"));
    for ch in "👨‍👩‍👧‍👦".chars() {
        c.step(Step::Data(&ch.to_string()));
    }
    for col in 0..8 {
        let visible = (0..CELL_HEIGHT as usize).any(|y| {
            let start = y * pitch + col * CELL_WIDTH as usize * 4;
            c.pixels[start..start + CELL_WIDTH as usize * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p != &c.pixels[120 * 4..121 * 4])
        });
        assert_eq!(visible, col < 2, "family at column {col}");
    }
    c.step(Step::Data("\x1b[1;3HX"));
    c.step(Step::Data("\r🇨🇳👍🏽❤️x\u{301}"));
    c.step(Step::Resize(211, 150));
    c.step(Step::Data("\r\n😀"));
}

#[test]
#[ignore = "requires Vulkan, fontconfig and Noto Color Emoji"]
fn emoji_growth_preserves_existing_tiles() {
    let mut c = Compare::new();
    c.step(Step::Data("\x1b[?25l😀"));
    let pitch = (c.size.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT) as usize;
    let row = c.pixels[..pitch * CELL_HEIGHT as usize].to_vec();
    // Cross the initial 64 KiB allocation while the first row stays visible.
    let added = c.step(Step::Data("\r\n😁😂😃😄😅😆😇😈😉😊😋😌😍😎😏😐😑😒😓😔"));
    assert_eq!(added.glyphs, 20);
    assert_eq!(&c.pixels[..row.len()], row);
}

#[test]
#[ignore = "requires Vulkan, fontconfig and Noto Color Emoji"]
fn enlarged_emoji_preserves_detail_beyond_32_rows() {
    let mut c = Compare::new();
    let cell = apus::CellSize::default().zoom(14);
    let (w, h) = (cell.width(), cell.height());
    c.size.width = w * 16;
    c.size.height = h * 5;
    for (path, mode) in c
        .paths
        .iter_mut()
        .zip([Mode::Full, Mode::Direct, Mode::Incremental])
    {
        path.renderer = Renderer::with_cell(&c.device, &c.queue, FORMAT, mode, cell);
        path.motion = Motion::with_cell(cell);
    }
    c.step(Step::Data("\x1b[?25l😀🚀🐱🌈👩‍💻🇨🇳👍🏽❤️"));
    let pitch = (c.size.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT) as usize;
    let rows = c.pixels.chunks_exact(pitch).take(h as usize);
    let distinct: std::collections::HashSet<_> = rows.map(|row| &row[..8 * w as usize]).collect();
    assert!(distinct.len() > 32, "only {} distinct rows", distinct.len());
}

#[test]
#[ignore = "requires Vulkan and fontconfig"]
fn kitty_and_sixel_pixels_survive_incremental_redraw_and_erase() {
    use Step::*;
    let mut c = Compare::new();
    // BGRA readback with the padded row pitch used by Compare.
    let pixel = |c: &Compare, x: usize, y: usize| {
        let pitch = (c.size.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT) as usize;
        let i = y * pitch + 4 * x;
        <[u8; 4]>::try_from(&c.pixels[i..i + 4]).unwrap()
    };
    c.step(Data("\x1b[?25l\x1b[48;2;0;0;0m\x1b[2J\x1b[H"));
    let bg = pixel(&c, 4, 9);
    assert_eq!(bg, [0, 0, 0, 255]);
    let stats = c.step(Data(
        "\x1b_Ga=T,i=4,f=24,s=2,v=1,c=2,r=1,C=1;/wAAAP8A\x1b\\",
    ));
    assert_eq!(stats.shaded_pixels, 0);
    let red_green = pixel(&c, 14, 10);
    c.step(Data(concat!(
        "\x1b[3;1H\x1b_Ga=T,s=1,v=1,c=2,r=1,C=1;/wAAgA==\x1b\\",
        "\x1b[4;1H\x1b_Ga=p,i=4,x=1,X=3,Y=2,c=2,C=1\x1b\\",
        "\x1b[5;1H\x1b_Ga=T,f=100,c=1,r=1,C=1;",
        "iVBORw0KGgoAAAANSUhEUgAAABQAAAAMCAIAAADtbgqsAAAAB3RJTUUH6wEBDAwd8yLVhQAAACVJ",
        "REFUKM9j/M9APmB5ySA+QJpfMEgMRWcPUc0DFtqMDAzkJ1AAyBIMKTjYM5MAAAAASUVORK5CYII=\x1b\\"
    )));
    // Top-left 2 columns x 5 rows of Kitty 0.51.1 on X11 with 10x22 cells,
    // black background and replies suppressed. Allow GPU interpolation rounding.
    let reference: &[u8; 20 * 110 * 3] = include_bytes!("fixtures/kitty-0.51.1.rgb");
    for (i, expected) in reference.as_chunks::<3>().0.iter().enumerate() {
        let (x, y) = (i % 20, i / 20);
        let [b, g, r, a] = pixel(&c, x, y);
        assert_eq!(a, 255);
        assert!(
            [r, g, b]
                .into_iter()
                .zip(expected)
                .all(|(v, &e)| v.abs_diff(e) <= 2),
            "({x},{y}) RGB [{r},{g},{b}] vs {expected:?}"
        );
    }
    assert_eq!(pixel(&c, 20, 4), bg);
    c.step(Data(
        "\x1b[2;2H\x1bP0;1q\"1;1;12;12#1;2;0;0;100!12~-#2;2;100;0;0!12~\x1b\\",
    ));
    assert_eq!(pixel(&c, 12, 24), [255, 0, 0, 255]);
    assert_eq!(pixel(&c, 12, 30), [0, 0, 255, 255]);
    c.step(NoCopy);
    assert_eq!(pixel(&c, 14, 10), red_green);
    c.step(Data("\x1b_Ga=d,d=I,i=4\x1b\\"));
    assert_eq!(pixel(&c, 14, 9), bg);
    assert_eq!(pixel(&c, 12, 30), [0, 0, 255, 255]);
    c.step(Data("\x1b[2J"));
    assert_eq!(pixel(&c, 12, 30), bg);
    // Same placement and dimensions, different pixels. A recycled texture
    // must be overwritten even if the vertex buffer has not changed.
    for (data, expected) in [
        ("/wAA/wAA/wAA/wAA", [0, 0, 255, 255]),
        ("AAD/AAD/AAD/AAD/", [255, 0, 0, 255]),
    ] {
        c.step(Data(&format!(
            "\x1b[H\x1b_Ga=T,i=9,p=1,f=24,s=2,v=2,c=1,r=1,C=1;{data}\x1b\\"
        )));
        assert_eq!(pixel(&c, 5, 11), expected);
    }
}
