use super::*;
use alacritty_terminal::{Term, event::VoidListener, term::test::TermSize, vte::ansi::Processor};
use std::time::Instant;
use wgpu::*;

#[test]
#[ignore = "requires Vulkan and fontconfig"]
fn tab_switch_reuses_only_visible_renderers() {
    let adapter =
        pollster::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    let format = TextureFormat::Bgra8UnormSrgb;
    let labels = Renderer::new(&device, &queue, format, Mode::Full);
    let mut renderers = HashMap::new();
    let rect = apus::Rect {
        x: 0,
        y: 0,
        width: 1280,
        height: 660,
    };
    let target = device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width: rect.width,
            height: rect.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let read = device.create_buffer(&BufferDescriptor {
        label: None,
        size: u64::from(rect.width * rect.height * 4),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut terms = [
        "\x1b[?25l\x1b[41mA quick brown fox 123 中文",
        "\x1b[?25l\x1b[44mSecond tab 456",
    ]
    .map(|line| {
        let mut term = Term::new(Default::default(), &TermSize::new(128, 30), VoidListener);
        let mut parser: Processor = Default::default();
        parser.advance(&mut term, line.repeat(150).as_bytes());
        term
    });
    let mut reference = [Vec::new(), Vec::new()];
    let mut samples = Vec::new();
    let mut created = 0;
    let allocated = || {
        device
            .generate_allocator_report()
            .map(|r| r.total_allocated_bytes)
    };
    let baseline = allocated();
    let mut warm = None;
    for i in 0..64 {
        let id = i % 2;
        let pane = Pane {
            id,
            body: rect,
            content: rect,
        };
        let start = Instant::now();
        sync_renderers(
            &mut renderers,
            &[pane],
            |_| CellSize::default(),
            |cell| {
                created += 1;
                labels.for_pane(&queue, Mode::Incremental, cell)
            },
        );
        assert_eq!(renderers.len(), 1);
        let renderer = renderers.get_mut(&id).unwrap();
        renderer.capture(&mut terms[id], &mut Default::default(), start);
        renderer.prepare();
        let mut encoder = device.create_command_encoder(&Default::default());
        renderer.encode_area(&mut encoder, &target, rect);
        if i >= 4 {
            samples.push(start.elapsed().as_micros());
        }
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            TexelCopyBufferInfo {
                buffer: &read,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(rect.width * 4),
                    rows_per_image: None,
                },
            },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(MapMode::Read, |r| r.unwrap());
        device.poll(PollType::wait_indefinitely()).unwrap();
        {
            let pixels = read.slice(..).get_mapped_range();
            if i < 2 {
                reference[id] = pixels.to_vec();
            } else {
                assert!(reference[id] == pixels[..], "stale pixels at switch {i}");
            }
        }
        read.unmap();
        if i == 7 {
            warm = allocated();
        }
    }
    assert!(reference[0] != reference[1]);
    samples.sort_unstable();
    eprintln!(
        "created={created} CPU prepare+encode us p50={} p95={} max={}",
        samples[30], samples[57], samples[59]
    );
    let final_frame = allocated();
    eprintln!("live GPU bytes at frame 7={warm:?}, frame 63={final_frame:?}");
    // Allow small driver bookkeeping differences, but not a retained frame.
    let frame_bytes = u64::from(rect.width * rect.height * 4);
    if let (Some(start), Some(end)) = (warm, final_frame) {
        assert!(end < start + frame_bytes, "GPU allocations kept growing");
    }
    sync_renderers(&mut renderers, &[], |_| unreachable!(), |_| unreachable!());
    assert!(renderers.is_empty());
    device.poll(PollType::wait_indefinitely()).unwrap();
    let after = allocated();
    eprintln!("before={baseline:?} after={after:?}");
    if let (Some(before), Some(after)) = (baseline, after) {
        assert!(after < before + frame_bytes, "pane texture still allocated");
    }
    assert_eq!(created, 1);
}

#[test]
#[ignore = "requires an X11 or XWayland display and Vulkan"]
fn duplicate_resize_skips_swapchain_rebuild_but_restore_does_not() {
    use winit::{event_loop::EventLoop, platform::x11::EventLoopBuilderExtX11};
    let event_loop = EventLoop::builder()
        .with_x11()
        .with_any_thread(true)
        .build()
        .unwrap();
    #[allow(deprecated)]
    let window = Arc::new(
        event_loop
            .create_window(
                Window::default_attributes()
                    .with_visible(false)
                    .with_inner_size(PhysicalSize::new(800, 600)),
            )
            .unwrap(),
    );
    let weak = Arc::downgrade(&window);
    let mut gpu = pollster::block_on(Gpu::new(window)).unwrap();
    let size = gpu.size();
    let start = Instant::now();
    let changes = (0..32).filter(|_| gpu.resize(size).is_some()).count();
    eprintln!(
        "32 duplicate resize events: {changes} changes in {:?}",
        start.elapsed()
    );
    assert_eq!(changes, 0);
    assert!(gpu.resize(PhysicalSize::new(0, 0)).is_none());
    assert_eq!(gpu.resize(size), Some(size));
    let next = PhysicalSize::new(size.width + 1, size.height);
    assert_eq!(gpu.resize(next), Some(next));
    assert_eq!(gpu.size(), next);
    drop(gpu);
    assert!(weak.upgrade().is_none());
}

#[test]
#[ignore = "requires Wayland and Vulkan"]
fn wayland_previews_share_device_and_release_windows() {
    use winit::{event_loop::EventLoop, platform::wayland::EventLoopBuilderExtWayland};
    // winit allows only one event loop per process, including our X11 test.
    const CHILD: &str = "APUS_WAYLAND_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .env(CHILD, "1")
            .args([
                "--ignored",
                "--nocapture",
                "wayland_previews_share_device_and_release_windows",
            ])
            .status()
            .unwrap();
        assert!(result.success());
        return;
    }
    let el = EventLoop::builder()
        .with_wayland()
        .with_any_thread(true)
        .build()
        .unwrap();
    let create = || {
        #[allow(deprecated)]
        let window = Arc::new(
            el.create_window(
                Window::default_attributes()
                    .with_visible(false)
                    .with_inner_size(PhysicalSize::new(800, 600)),
            )
            .unwrap(),
        );
        let weak = Arc::downgrade(&window);
        (pollster::block_on(Gpu::new(window)).unwrap(), weak)
    };
    let (main, owner) = create();
    let lifetime = Rc::downgrade(&main.graphics);
    let start = Instant::now();
    let mut extra_devices = 0;
    let allocated = || {
        main.device
            .generate_allocator_report()
            .map(|r| r.total_allocated_bytes)
    };
    let baseline = allocated();
    for _ in 0..12 {
        // A new swapchain must wait for the previous window's submission.
        if let Some(p) = main.graphics.pipeline.borrow_mut().as_mut() {
            let encoder = main.device.create_command_encoder(&Default::default());
            p.submit(encoder.finish(), None);
        }
        let (mut preview, weak) = create();
        assert!(Rc::ptr_eq(&main.graphics, &preview.graphics));
        assert!(
            !main
                .graphics
                .pipeline
                .borrow()
                .as_ref()
                .is_some_and(Pipeline::pending)
        );
        // Device IDs alone can coincide across different wgpu instances.
        let before = allocated();
        let probe = preview.device.create_buffer(&BufferDescriptor {
            label: Some("shared device probe"),
            size: 1048576,
            usage: BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let (Some(a), Some(b)) = (before, allocated()) {
            extra_devices += usize::from(b < a + probe.size());
        }
        drop(probe);
        preview.resize(PhysicalSize::new(810, 610));
        preview.surface_lost = true;
        assert!(preview.lost());
        assert!(!main.lost());
        drop(preview);
        assert_eq!(main.graphics.loss.windows.lock().unwrap().len(), 1);
        assert!(weak.upgrade().is_none());
        assert!(!main.lost());
        main.device.poll(PollType::wait_indefinitely()).unwrap();
        if let Some(report) = main.graphics.instance.generate_report() {
            assert_eq!(report.surfaces.num_kept_from_user, 1);
            assert_eq!(report.hub.devices.num_kept_from_user, 1);
            assert_eq!(report.hub.queues.num_kept_from_user, 1);
        }
        if let (Some(initial), Some(now)) = (baseline, allocated()) {
            assert!(
                now < initial + 1024 * 1024,
                "retained preview buffers: {initial} -> {now}"
            );
        }
    }
    eprintln!(
        "12 Wayland previews in {:?}, {extra_devices} extra devices",
        start.elapsed()
    );
    // Simulate loss while another surface still references the old device.
    let (other, _) = create();
    main.graphics.loss.lost.store(true, Ordering::Release);
    assert!(main.lost() && other.lost());
    let (replacement, _) = create();
    assert!(!replacement.lost());
    assert!(!Rc::ptr_eq(&main.graphics, &replacement.graphics));
    drop(other);
    drop(main);
    assert!(owner.upgrade().is_none());
    assert!(lifetime.upgrade().is_none());
    drop(replacement);
    assert!(GRAPHICS.with_borrow(Weak::upgrade).is_none());
    assert_eq!(extra_devices, 0);
}
