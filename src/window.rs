use crate::{
    Session,
    bar::Labels,
    layout::{Id, Pane},
};
use apus::{Mode, Pipeline, Renderer};
use std::sync::Arc;
use std::{collections::HashMap, sync::atomic::Ordering};
use wgpu::{CurrentSurfaceTexture, Device, Instance, Queue, Surface, SurfaceConfiguration};
use winit::window::Window;

pub struct Gpu {
    pipeline: Option<Pipeline>,
    force_pipeline: bool,
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    device: Device,
    queue: Queue,
    labels: Renderer,
    renderers: HashMap<Id, Renderer>,
    mode: Mode,
    stats: bool,
}

impl Gpu {
    pub async fn new(window: Arc<Window>) -> Self {
        let size = window.inner_size();
        let instance = Instance::default();
        let surface = instance.create_surface(window).unwrap();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .expect("Vulkan adapter required");
        eprintln!("Apus GPU: {:?}", adapter.get_info().name);
        let (device, queue) = adapter.request_device(&Default::default()).await.unwrap();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .unwrap();
        config.usage |= surface.get_capabilities(&adapter).usages & wgpu::TextureUsages::COPY_DST;
        surface.configure(&device, &config);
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
        Self {
            pipeline,
            force_pipeline: setting.as_deref() == Ok("1"),
            surface,
            config,
            device,
            queue,
            labels: renderer,
            renderers: HashMap::new(),
            mode,
            stats,
        }
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if let Some(p) = &mut self.pipeline {
            p.finish();
        }
        self.config.width = w.max(1);
        self.config.height = h.max(1);
        self.surface.configure(&self.device, &self.config)
    }

    fn acquire(&self, window: &Window) -> Option<wgpu::SurfaceTexture> {
        use CurrentSurfaceTexture::*;
        match self.surface.get_current_texture() {
            Success(f) | Suboptimal(f) => Some(f),
            Outdated | Lost => {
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
            let renderer = self.renderers.entry(pane.id).or_insert_with(|| {
                Renderer::with_cell(
                    &self.device,
                    &self.queue,
                    self.config.format,
                    self.mode,
                    s.size.2,
                )
            });
            let wakeups = s.wakeups.swap(0, Ordering::Relaxed);
            s.motion.set_theme(labels.theme);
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
            labels.theme.bg,
        );
        for (i, pane) in panes.iter().enumerate() {
            let renderer = self.renderers.get_mut(&pane.id).unwrap();
            let stats = renderer.encode_area(&mut encoder, &frame.texture, pane.body);
            threaded |= Pipeline::worthwhile(&stats);
            if self.stats {
                let wakeups = counts[i];
                eprintln!(
                    "Apus {}x{} wakeups={wakeups} {stats:?}",
                    pane.body.width, pane.body.height
                );
            }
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
