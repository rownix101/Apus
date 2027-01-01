mod updates;
pub(crate) mod wayland;
mod x11;
use crate::{
    Session,
    bar::Labels,
    layout::{Id, Pane},
};
use apus::{CellSize, Mode, Pipeline, Renderer};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    sync::{Arc, Mutex, atomic::AtomicBool},
};
use std::{collections::HashMap, sync::atomic::Ordering};
use updates::{Backend, Updates};
use wgpu::{CurrentSurfaceTexture, Device, Instance, Queue, Surface, SurfaceConfiguration};
use winit::{dpi::PhysicalSize, window::Window};

fn surface_size(size: PhysicalSize<u32>, limit: u32) -> Option<PhysicalSize<u32>> {
    (size.width != 0 && size.height != 0)
        .then(|| PhysicalSize::new(size.width.min(limit), size.height.min(limit)))
}

fn sync_renderers(
    renderers: &mut HashMap<Id, Renderer>,
    panes: &[Pane],
    cell: impl Fn(Id) -> CellSize,
    mut create: impl FnMut(CellSize) -> Renderer,
) {
    // Keep unchanged panes in place. Only reuse resources from panes leaving
    // this frame, so hidden tabs never accumulate a renderer per session.
    let mut spare: Vec<_> = renderers
        .extract_if(|id, r| !panes.iter().any(|p| p.id == *id) || r.cell_size() != cell(*id))
        .map(|(_, r)| r)
        .collect();
    for pane in panes {
        renderers.entry(pane.id).or_insert_with(|| {
            let size = cell(pane.id);
            if let Some(i) = spare.iter().position(|r| r.cell_size() == size) {
                let mut renderer = spare.swap_remove(i);
                renderer.reset_for_pane();
                renderer
            } else {
                create(size)
            }
        });
    }
}

// One submission stream per device. In particular a configure on a newly
// detached window must not race a pending submit from its parent.
struct Graphics {
    instance: Instance,
    adapter: wgpu::Adapter,
    device: Device,
    queue: Queue,
    pipeline: RefCell<Option<Pipeline>>,
    loss: Arc<DeviceLoss>,
}

#[derive(Default)]
struct DeviceLoss {
    lost: AtomicBool,
    windows: Mutex<HashMap<winit::window::WindowId, std::sync::Weak<Window>>>,
}

thread_local! {
    // The last closed window must release the device and submission worker.
    static GRAPHICS: RefCell<Weak<Graphics>> = const { RefCell::new(Weak::new()) };
}

impl Graphics {
    async fn create(
        instance: Instance,
        surface: &Surface<'_>,
    ) -> Result<Rc<Self>, Box<dyn std::error::Error>> {
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(surface),
                ..Default::default()
            })
            .await?;
        eprintln!("Apus GPU: {:?}", adapter.get_info().name);
        let (device, queue) = adapter.request_device(&Default::default()).await?;
        let loss = Arc::new(DeviceLoss::default());
        let signal = loss.clone();
        device.set_device_lost_callback(move |reason, message| {
            if reason == wgpu::DeviceLostReason::Unknown {
                eprintln!("Apus: {}: {message}", apus::config::messages().gpu_lost);
                signal.lost.store(true, Ordering::Release);
                for window in signal
                    .windows
                    .lock()
                    .unwrap()
                    .values()
                    .filter_map(std::sync::Weak::upgrade)
                {
                    window.request_redraw();
                }
            }
        });
        let pipeline = if std::env::var("APUS_PIPELINE").as_deref() != Ok("0") {
            Pipeline::new(queue.clone())
                .map_err(|e| eprintln!("Apus: {}: {e}", apus::config::messages().worker))
                .ok()
        } else {
            None
        };
        let graphics = Rc::new(Self {
            instance,
            adapter,
            device,
            queue,
            loss,
            pipeline: RefCell::new(pipeline),
        });
        GRAPHICS.with_borrow_mut(|cache| *cache = Rc::downgrade(&graphics));
        Ok(graphics)
    }

    fn finish(&self) {
        if let Some(p) = self.pipeline.borrow_mut().as_mut() {
            p.finish();
        }
    }
}

pub struct Gpu {
    graphics: Rc<Graphics>,
    id: winit::window::WindowId,
    surface_lost: bool,
    backend: Option<Backend>,
    updates: Updates,
    force_pipeline: bool,
    prefetched: Option<wgpu::SurfaceTexture>,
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

impl Drop for Gpu {
    fn drop(&mut self) {
        self.graphics.finish();
        self.graphics.loss.windows.lock().unwrap().remove(&self.id);
    }
}

impl Gpu {
    pub fn reload_fonts(&mut self) {
        self.graphics.finish();
        self.invalidate_terminals();
        self.labels = Renderer::new(&self.device, &self.queue, self.config.format, Mode::Full);
    }

    pub fn invalidate_terminals(&mut self) {
        self.renderers.clear();
        self.prefetched = None;
        self.updates.invalidate();
        if let Some(Backend::Wayland(p)) = &mut self.backend {
            p.invalidate();
        }
    }
    pub fn poll_images(&self) {
        if let Some(Backend::Wayland(p)) = &self.backend {
            p.poll_images(&self.device);
        }
    }

    pub fn lost(&self) -> bool {
        self.surface_lost || self.graphics.loss.lost.load(Ordering::Acquire)
    }

    pub async fn new(
        window: Arc<Window>,
        layers: Option<&wayland::Globals>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let size = window.inner_size();
        let id = window.id();
        let cached = GRAPHICS
            .with_borrow(Weak::upgrade)
            .filter(|g| !g.loss.lost.load(Ordering::Acquire));
        let instance = cached
            .as_ref()
            .map(|g| g.instance.clone())
            .unwrap_or_default();
        let surface = instance.create_surface(window.clone())?;
        let (graphics, caps) = if let Some(g) = cached
            && let caps = surface.get_capabilities(&g.adapter)
            && !caps.formats.is_empty()
            && !caps.present_modes.is_empty()
        {
            (g, caps)
        } else {
            let g = Graphics::create(instance, &surface).await?;
            let caps = surface.get_capabilities(&g.adapter);
            (g, caps)
        };
        let device = graphics.device.clone();
        let queue = graphics.queue.clone();
        let extent = surface_size(size, device.limits().max_texture_dimension_2d);
        let size = extent.unwrap_or(PhysicalSize::new(1, 1));
        // Match get_default_config without querying Wayland capabilities twice.
        let unsupported = || apus::config::messages().surface;
        let mode = match std::env::var("APUS_RENDERER").as_deref() {
            Ok("full") => Mode::Full,
            Ok("direct") => Mode::Direct,
            _ => Mode::Incremental,
        };
        let format = *caps.formats.first().ok_or_else(unsupported)?;
        let mut usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | (caps.usages & wgpu::TextureUsages::COPY_DST);
        let backend = if mode != Mode::Incremental {
            None
        } else if let Some(layers) = layers
            && matches!(
                format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            )
        {
            usage |= caps.usages & wgpu::TextureUsages::COPY_SRC;
            wayland::Presenter::new(&window, layers)
                .map(Box::new)
                .map(Backend::Wayland)
        } else {
            x11::Presenter::new(&window).map(Box::new).map(Backend::X11)
        };
        let config = SurfaceConfiguration {
            usage,
            format,
            width: size.width,
            height: size.height,
            desired_maximum_frame_latency: 2,
            present_mode: *caps.present_modes.first().ok_or_else(unsupported)?,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
        };
        if extent.is_some() {
            graphics.finish();
            surface.configure(&device, &config);
        }
        graphics
            .loss
            .windows
            .lock()
            .unwrap()
            .insert(id, Arc::downgrade(&window));
        let stats = std::env::var("APUS_STATS").as_deref() == Ok("1");
        if stats {
            eprintln!("Apus {mode:?} {:?} {:?}", config.format, config.usage);
        }
        let renderer = Renderer::new(&device, &queue, config.format, Mode::Full);
        let setting = std::env::var("APUS_PIPELINE");
        Ok(Self {
            graphics,
            id,
            surface_lost: false,
            backend,
            updates: Default::default(),
            force_pipeline: setting.as_deref() == Ok("1"),
            prefetched: None,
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
        // Reconfiguring can wait for the submission thread and idle the GPU.
        // A restore still needs configuration even if the extent is unchanged.
        if !self.suspended && extent == Some(self.size()) {
            return None;
        }

        self.prefetched = None;
        self.updates.invalidate();
        if let Some(Backend::Wayland(p)) = &mut self.backend {
            p.invalidate();
        }
        self.suspended = extent.is_none();
        let size = extent?;
        self.graphics.finish();
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
        Some(size)
    }

    fn acquire(&mut self, window: &Window) -> Option<wgpu::SurfaceTexture> {
        use CurrentSurfaceTexture::*;
        match self.surface.get_current_texture() {
            Success(f) | Suboptimal(f) => Some(f),
            Lost => {
                self.surface_lost = true;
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
        // A retained window update needs no swapchain image.
        let early = if self.prefetched.is_some()
            || self.backend.is_some()
            || self
                .graphics
                .pipeline
                .borrow()
                .as_ref()
                .is_some_and(Pipeline::pending)
        {
            None
        } else {
            let Some(frame) = self.acquire(window) else {
                return;
            };
            Some(frame)
        };
        let mut animate = false;
        let mut output = false;
        let mut transfer = false;
        let mut counts = Vec::new();
        sync_renderers(
            &mut self.renderers,
            panes,
            |id| sessions[&id].size.2,
            |cell| self.labels.for_pane(&self.queue, self.mode, cell),
        );
        let now = std::time::Instant::now();
        for pane in panes {
            let s = sessions.get_mut(&pane.id).unwrap();
            let renderer = self.renderers.get_mut(&pane.id).unwrap();
            let wakeups = s.wakeups.swap(0, Ordering::Relaxed);
            output |= wakeups != 0;
            s.motion.set_theme(labels.theme);
            s.motion.hide_cursor = pane.id != labels.focus;
            {
                let mut term = s.term.lock();
                transfer |= term.receiving_image();
                renderer.capture(&mut *term, &mut s.motion, now);
            }
            renderer.prepare();
            if self.stats {
                counts.push(wakeups);
            }
            animate |= s.motion.active;
        }
        if let Some(backend) = &mut self.backend {
            let result = backend.ready(window, &mut self.updates).and_then(|ready| {
                let reusable = ready
                    && output
                    && !animate
                    && self.labels.labels_match(
                        labels.cols,
                        labels.lines.len() as u32,
                        &labels.cells,
                        labels.gutter,
                    );
                match self
                    .updates
                    .plan(&labels, panes, &mut self.renderers, reusable)
                {
                    Some(patch) => backend.present(window, &self.graphics, patch),
                    None => Ok(None),
                }
            });
            match result {
                Ok(Some(r)) => {
                    if self.stats {
                        if r.width == 0 {
                            eprintln!("Apus unchanged");
                        } else {
                            eprintln!("Apus {} {}x{}", backend.name(), r.width, r.height);
                        }
                    }
                    // A partial transfer does not change pixels. Overlap
                    // swapchain acquisition with the rest of the PTY read.
                    if transfer && r.width == 0 && self.prefetched.is_none() {
                        self.graphics.finish();
                        self.prefetched = self.acquire(window);
                    }
                    return;
                }
                Ok(None) => (),
                Err(err) => {
                    if self.stats {
                        eprintln!("Apus {}: {err}", backend.name());
                    }
                    self.backend = None;
                }
            }
        }
        let frame = if let Some(frame) = early.or_else(|| self.prefetched.take()) {
            frame
        } else {
            self.graphics.finish();
            let Some(frame) = self.acquire(window) else {
                // Capture consumed damage and allocated glyph IDs. Discard these
                // snapshots so the next successful frame rebuilds every slot.
                self.invalidate_terminals();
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
        self.labels
            .decorate(&mut encoder, &frame.texture, &labels.foreground);
        if labels.overlay > 0 {
            self.labels.overlay_labels(
                &mut encoder,
                &frame.texture,
                &labels.lines[..labels.overlay],
            );
        }
        match &mut self.backend {
            Some(Backend::X11(p)) => p.submitted(),
            Some(Backend::Wayland(p)) => p.submitted(
                &self.device,
                &mut encoder,
                &frame.texture,
                self.updates.first_image,
            ),
            None => (),
        }
        if threaded && let Some(p) = self.graphics.pipeline.borrow_mut().as_mut() {
            p.submit(encoder.finish(), Some((window.clone(), frame)));
        } else {
            self.queue.submit([encoder.finish()]);
            window.pre_present_notify();
            frame.present();
        }
        if self.backend.is_some()
            && output
            && let Some(renderer) = self.renderers.get_mut(&labels.focus)
            && let Some(cmd) = renderer.prepare_letters(sessions[&labels.focus].motion.typing(now))
        {
            self.graphics.finish();
            self.queue.submit([cmd]);
        }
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

#[cfg(test)]
#[path = "window_gpu_test.rs"]
mod gpu_tests;
