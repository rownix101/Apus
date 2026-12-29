use crate::{Renderer, motion::Motion};
use alacritty_terminal::{Term, event::VoidListener, term::test::TermSize, vte::ansi::Processor};
use std::time::{Duration, Instant};
use wgpu::*;

#[test]
#[ignore = "requires Vulkan"]
fn cursor_and_page_pixels() {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (device, queue) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default())).unwrap();
    let format = TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 60,
            height: 44,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for mode in [
        crate::Mode::Full,
        crate::Mode::Direct,
        crate::Mode::Incremental,
    ] {
        let mut renderer = Renderer::new(&device, &queue, format, mode);

        let read = device.create_buffer(&BufferDescriptor {
            label: None,
            size: 256 * 44,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut term = Term::new(Default::default(), &TermSize::new(6, 2), VoidListener);
        let mut motion = Motion::default();
        let mut parser: Processor = Default::default();
        let start = Instant::now();
        let pixels = |mut encoder: CommandEncoder| {
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                TexelCopyBufferInfo {
                    buffer: &read,
                    layout: TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(256),
                        rows_per_image: None,
                    },
                },
                texture.size(),
            );
            queue.submit([encoder.finish()]);
            read.slice(..)
                .map_async(MapMode::Read, |result| result.unwrap());
            device.poll(PollType::wait_indefinitely()).unwrap();
            let data = read.slice(..).get_mapped_range().to_vec();
            read.unmap();
            move |x: usize, y: usize| data[y * 256 + x * 4]
        };
        let mut frame = |ms, nav, bytes: &[u8]| {
            let now = start + Duration::from_millis(ms);
            if nav {
                motion.navigate(&mut term, now);
            }
            parser.advance(&mut term, bytes);
            renderer.capture(&mut term, &mut motion, now);
            renderer.prepare();
            let mut encoder = device.create_command_encoder(&Default::default());
            renderer.encode(&mut encoder, &texture);
            pixels(encoder)
        };
        assert!(frame(0, false, b"")(0, 0) > 180);
        let _ = frame(1, true, b"\x1b[C");
        let mid = frame(31, false, b"");
        assert!(mid(0, 0) < 30 && mid(7, 0) > 180);
        let end = frame(61, false, b"");
        assert!(end(7, 0) < 30 && end(10, 0) > 180);
        let _ = frame(120, true, b"\x1b[41m\x1b[2J\x1b[2;6H");
        let blend = frame(180, false, b"");
        assert!((110..150).contains(&blend(2, 30)));
        let end = frame(320, false, b"");
        assert!(end(2, 30) > 230 && end(50, 30) < 230);

        // Paint a smaller terminal over the red frame. Check all four edges
        // and cursor coordinates in both the cached and direct paths.
        let mut pane = Term::new(Default::default(), &TermSize::new(3, 1), VoidListener);
        let mut input: Processor = Default::default();
        input.advance(&mut pane, b"\x1b[40m\x1b[2J");
        renderer.capture(&mut pane, &mut Motion::default(), start);
        renderer.prepare();
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.encode_area(
            &mut encoder,
            &texture,
            crate::Rect {
                x: 10,
                y: 11,
                width: 30,
                height: 22,
            },
        );
        let pane_pixels = pixels(encoder);
        for y in 0..44 {
            for x in 0..60 {
                let red = pane_pixels(x, y);
                if (10..40).contains(&x) && (11..33).contains(&y) {
                    assert_eq!(red > 180, x < 12, "{mode:?} at {x},{y}");
                } else {
                    assert_eq!(red, end(x, y), "{mode:?} at {x},{y}");
                }
            }
        }
    }
}
