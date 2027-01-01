use crate::{
    Session,
    bar::Labels,
    layout::{Id, Pane},
};
use apus::{Mode, Pipeline, Renderer};
use std::sync::{Arc, atomic::AtomicBool};
use std::{collections::HashMap, sync::atomic::Ordering};
use wgpu::{CurrentSurfaceTexture, Device, Instance, Queue, Surface, SurfaceConfiguration};
use winit::{dpi::PhysicalSize, window::Window};

fn surface_size(size: PhysicalSize<u32>, limit: u32) -> Option<PhysicalSize<u32>> {
    (size.width != 0 && size.height != 0)
        .then(|| PhysicalSize::new(size.width.min(limit), size.height.min(limit)))
}

pub struct Gpu {
    lost: Arc<AtomicBool>,
    pipeline: Option<Pipeline>,
    force_pipeline: bool,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    suspended: bool,
    device: Device,
    queue: Queue,
    labels: Renderer,
    renderers: HashMap<Id, Renderer>,
    mode: Mode,
    stats: bool,
}

impl Gpu {
    pub fn reload_fonts(&mut self) {
        if let Some(p) = &mut self.pipeline {
            p.finish();
        }
        self.invalidate_terminals();
        self.labels = Renderer::new(&self.device, &self.queue, self.config.format, Mode::Full);
    }

    pub fn invalidate_terminals(&mut self) {
        self.renderers.clear();
    }
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    pub async fn new(window: Arc<Window>) -> Result<Self, Box<dyn std::error::Error>> {
        let weak = Arc::downgrade(&window);
        let size = window.inner_size();
        let instance = Instance::default();
        let surface = instance.create_surface(window)?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await?;
        eprintln!("Apus GPU: {:?}", adapter.get_info().name);
        let (device, queue) = adapter.request_device(&Default::default()).await?;
        let lost = Arc::new(AtomicBool::new(false));
        let signal = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            if reason == wgpu::DeviceLostReason::Unknown {
                eprintln!("Apus GPU lost: {message}");
                signal.store(true, Ordering::Release);
                if let Some(window) = weak.upgrade() {
                    window.request_redraw();
                }
            }
        });
        let extent = surface_size(size, device.limits().max_texture_dimension_2d);
        let size = extent.unwrap_or(PhysicalSize::new(1, 1));
        let mut config = surface
            .get_default_config(&adapter, size.width, size.height)
            .ok_or("No compatible surface format")?;
        config.usage |= surface.get_capabilities(&adapter).usages & wgpu::TextureUsages::COPY_DST;
        if extent.is_some() {
            surface.configure(&device, &config);
        }
        let stats = std::env::var("APUS_STATS").as_deref() == Ok("1");
        let mode = match std::env::var("APUS_RENDERER").as_deref() {
            Ok("full") => Mode::Full,
            Ok("direct") => Mode::Direct,
            _ => Mode::Incremental,
        };
        if stats {
            eprintln!("Apus {mode:?} {:?} {:?}", config.format, config.usage);
        }
        let renderer = Renderer::new(&device, &queue, config.format, Mode::Full);
        let setting = std::env::var("APUS_PIPELINE");
        let pipeline = if setting.as_deref() != Ok("0") {
            Pipeline::new(queue.clone())
                .map_err(|e| eprintln!("Apus: submission thread unavailable: {e}"))
                .ok()
        } else {
            None
        };
        Ok(Self {
            lost,
            pipeline,
            force_pipeline: setting.as_deref() == Ok("1"),
            surface,
            config,
            suspended: extent.is_none(),
            device,
            queue,
            labels: renderer,
            renderers: HashMap::new(),
            mode,
            stats,
        })
    }

    pub fn size(&self) -> PhysicalSize<u32> {
        PhysicalSize::new(self.config.width, self.config.height)
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) -> Option<PhysicalSize<u32>> {
        let extent = surface_size(size, self.device.limits().max_texture_dimension_2d);
        self.suspended = extent.is_none();
        let size = extent?;
        if let Some(p) = &mut self.pipeline {
            p.finish();
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
        Some(size)
    }

    fn acquire(&self, window: &Window) -> Option<wgpu::SurfaceTexture> {
        use CurrentSurfaceTexture::*;
        match self.surface.get_current_texture() {
            Success(f) | Suboptimal(f) => Some(f),
            Lost => {
                self.lost.store(true, Ordering::Release);
                window.request_redraw();
                None
            }
            Outdated => {
                self.surface.configure(&self.device, &self.config);
                window.request_redraw();
                None
            }
            Timeout => {
                window.request_redraw();
                None
            }
            Occluded | Validation => None,
        }
    }

    pub fn draw(
        &mut self,
        window: &Arc<Window>,
        labels: Labels,
        panes: &[Pane],
        sessions: &mut HashMap<Id, Session>,
    ) {
        if self.suspended {
            return;
        }
        // Overlap CPU-only work with the previous submission and presentation.
        // No terminal lock is held while waiting for the worker or swapchain.
        let early = if self.pipeline.as_ref().is_some_and(Pipeline::pending) {
            None
        } else {
            let Some(frame) = self.acquire(window) else {
                return;
            };
            Some(frame)
        };
        let mut animate = false;
        let mut counts = Vec::new();
        self.renderers.retain(|id, renderer| {
            panes.iter().any(|p| p.id == *id) && renderer.cell_size() == sessions[id].size.2
        });
        let now = std::time::Instant::now();
        for pane in panes {
            let s = sessions.get_mut(&pane.id).unwrap();
            let renderer = self
                .renderers
                .entry(pane.id)
                .or_insert_with(|| self.labels.for_pane(&self.queue, self.mode, s.size.2));
            let wakeups = s.wakeups.swap(0, Ordering::Relaxed);
            s.motion.set_theme(labels.theme);
            s.motion.hide_cursor = pane.id != labels.focus;
            renderer.capture(&mut *s.term.lock(), &mut s.motion, now);
            renderer.prepare();
            if self.stats {
                counts.push(wakeups);
            }
            animate |= s.motion.active;
        }
        let frame = if let Some(frame) = early {
            frame
        } else {
            self.pipeline.as_mut().unwrap().finish();
            let Some(frame) = self.acquire(window) else {
                // Capture consumed damage and allocated glyph IDs. Discard these
                // snapshots so the next successful frame rebuilds every slot.
                self.renderers.clear();
                return;
            };
            frame
        };
        if animate {
            window.request_redraw();
        }
        let mut threaded = self.force_pipeline;
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.labels.encode_labels_on(
            &mut encoder,
            &frame.texture,
            labels.cols,
            &labels.lines,
            &labels.cells,
            labels.gutter,
        );
        self.labels
            .decorate(&mut encoder, &frame.texture, &labels.decorations);
        for (i, pane) in panes.iter().enumerate() {
            let renderer = self.renderers.get_mut(&pane.id).unwrap();
            let stats = renderer.encode_area(&mut encoder, &frame.texture, pane.content);
            threaded |= Pipeline::worthwhile(&stats);
            if self.stats {
                let wakeups = counts[i];
                eprintln!(
                    "Apus {}x{} wakeups={wakeups} {stats:?}",
                    pane.content.width, pane.content.height
                );
            }
        }
        if let Some(r) = labels.split_preview {
            use apus::{
                Decoration::{Fill, Tint},
                Rect,
            };
            let color = labels.theme.accent;
            let n = 2.min(r.width / 2).min(r.height / 2);
            self.labels.decorate(
                &mut encoder,
                &frame.texture,
                &[
                    Tint(r, color),
                    Fill(Rect { height: n, ..r }, color),
                    Fill(
                        Rect {
                            y: r.y + r.height - n,
                            height: n,
                            ..r
                        },
                        color,
                    ),
                    Fill(Rect { width: n, ..r }, color),
                    Fill(
                        Rect {
                            x: r.x + r.width - n,
                            width: n,
                            ..r
                        },
                        color,
                    ),
                ],
            );
        }
        if labels.overlay > 0 {
            self.labels.overlay_labels(
                &mut encoder,
                &frame.texture,
                &labels.lines[..labels.overlay],
            );
        }
        if threaded && let Some(p) = &mut self.pipeline {
            p.submit(encoder.finish(), Some((window.clone(), frame)));
            return;
        }
        self.queue.submit([encoder.finish()]);
        window.pre_present_notify();
        frame.present();
    }
}

#[test]
fn surface_extent_handles_minimize_oversize_and_restore() {
    for (w, h) in [(0, 0), (0, 800), (800, 0)] {
        assert_eq!(surface_size(PhysicalSize::new(w, h), 8192), None);
    }
    for (w, h) in [(1, 1), (1920, 1080), (u32::MAX, 900), (800, u32::MAX)] {
        let size = surface_size(PhysicalSize::new(w, h), 8192).unwrap();
        assert_eq!(size, PhysicalSize::new(w.min(8192), h.min(8192)));
    }
}
