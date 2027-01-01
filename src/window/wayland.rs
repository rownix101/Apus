//! Synchronized, input-transparent subsurfaces for changes to an otherwise
//! unchanged Vulkan frame. The parent always belongs to the swapchain. A
//! parent commit makes position, content and removal visible atomically.
use super::updates::{EDIT_PIXELS, Edit, Patch, absolute};
use crate::wayland_drag::{State, surface_id};
use apus::{Blit, Rect};
use rustix::fs::{MemfdFlags, memfd_create};
use std::{
    fs::File,
    io::Write,
    os::{fd::AsFd, unix::fs::FileExt},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::GlobalList,
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_region::WlRegion,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
        wl_subcompositor::WlSubcompositor,
        wl_subsurface::WlSubsurface,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::wp::viewporter::client::{
    wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wgpu::{CommandEncoder, Device, Texture, TextureUsages};
use winit::window::Window;

wayland_client::delegate_noop!(State: ignore WlCompositor);
wayland_client::delegate_noop!(State: ignore WlSubcompositor);
wayland_client::delegate_noop!(State: ignore WlShm);
wayland_client::delegate_noop!(State: ignore WlShmPool);
wayland_client::delegate_noop!(State: ignore WlSurface);
wayland_client::delegate_noop!(State: ignore WlSubsurface);
wayland_client::delegate_noop!(State: ignore WlRegion);
wayland_client::delegate_noop!(State: ignore WpViewporter);
wayland_client::delegate_noop!(State: ignore WpViewport);

#[derive(Clone)]
pub(crate) struct Globals {
    conn: Connection,
    qh: QueueHandle<State>,
    compositor: WlCompositor,
    subcompositor: WlSubcompositor,
    viewporter: WpViewporter,
    shm: WlShm,
}

impl Globals {
    // Share the display and registry used for native input and drag events.
    pub fn bind(conn: &Connection, list: &GlobalList, qh: &QueueHandle<State>) -> Option<Self> {
        if std::env::var("APUS_WAYLAND_LAYERS").as_deref() == Ok("0") {
            return None;
        }
        Some(Self {
            conn: conn.clone(),
            qh: qh.clone(),
            compositor: list.bind(qh, 1..=4, ()).ok()?,
            subcompositor: list.bind(qh, 1..=1, ()).ok()?,
            viewporter: list.bind(qh, 1..=1, ()).ok()?,
            shm: list.bind(qh, 1..=1, ()).ok()?,
        })
    }
}

// Compositor ownership extends past the client's commit. Each edit uses
// only a released slot. If all three are busy, fall back to Vulkan.
impl Dispatch<WlBuffer, AtomicBool> for State {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        free: &AtomicBool,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            free.store(true, Ordering::Release);
        }
    }
}

const SLOT_BYTES: u32 = EDIT_PIXELS * 4;
const SLOTS: usize = 3;

struct Buffers {
    file: File,
    pool: WlShmPool,
    slots: [Option<(WlBuffer, u32, u32)>; SLOTS],
}

impl Buffers {
    fn new(g: &Globals) -> Option<Self> {
        let file = File::from(memfd_create(c"apus-edits", MemfdFlags::CLOEXEC).ok()?);
        let size = SLOT_BYTES * SLOTS as u32;
        file.set_len(u64::from(size)).ok()?;
        let pool = g.shm.create_pool(file.as_fd(), size as i32, &g.qh, ());
        Some(Self {
            file,
            pool,
            slots: Default::default(),
        })
    }

    fn upload(&mut self, g: &Globals, rect: Rect, data: &[u32]) -> Option<&WlBuffer> {
        let (width, height) = if data.len() == 1 {
            (1, 1)
        } else {
            (rect.width, rect.height)
        };
        let (i, slot) = self.slots.iter_mut().enumerate().find(|(_, s)| {
            s.as_ref()
                .is_none_or(|(b, _, _)| b.data::<AtomicBool>().unwrap().load(Ordering::Acquire))
        })?;
        let offset = i as u32 * SLOT_BYTES;
        self.file
            .write_all_at(bytemuck::cast_slice(data), u64::from(offset))
            .ok()?;
        if let Some((buf, _, _)) = slot.take_if(|(_, w, h)| (*w, *h) != (width, height)) {
            buf.destroy();
        }
        let (buf, _, _) = slot.get_or_insert_with(|| {
            let buf = self.pool.create_buffer(
                offset as i32,
                width as i32,
                height as i32,
                (width * 4) as i32,
                Format::Xrgb8888,
                &g.qh,
                AtomicBool::new(false),
            );
            (buf, width, height)
        });
        buf.data::<AtomicBool>()
            .unwrap()
            .store(false, Ordering::Release);
        Some(buf)
    }
}

impl Drop for Buffers {
    fn drop(&mut self) {
        for (buf, _, _) in self.slots.iter().flatten() {
            buf.destroy();
        }
        self.pool.destroy();
    }
}

struct Layer {
    surface: WlSurface,
    sub: WlSubsurface,
    viewport: WpViewport,
    visible: Option<Rect>,
}

impl Layer {
    fn new(g: &Globals, parent: &WlSurface) -> Self {
        let surface = g.compositor.create_surface(&g.qh, ());
        let sub = g.subcompositor.get_subsurface(&surface, parent, &g.qh, ());
        let viewport = g.viewporter.get_viewport(&surface, &g.qh, ());
        let empty = g.compositor.create_region(&g.qh, ());
        surface.set_input_region(Some(&empty));
        empty.destroy();
        Self {
            surface,
            sub,
            viewport,
            visible: None,
        }
    }

    fn show(&mut self, rect: Rect, buffer: &WlBuffer) {
        if self.visible.is_none_or(|r| (r.x, r.y) != (rect.x, rect.y)) {
            self.sub.set_position(rect.x as i32, rect.y as i32);
        }
        if self
            .visible
            .is_none_or(|r| (r.width, r.height) != (rect.width, rect.height))
        {
            self.viewport
                .set_destination(rect.width as i32, rect.height as i32);
        }
        self.visible = Some(rect);
        self.surface.attach(Some(buffer), 0, 0);
        self.surface
            .damage(0, 0, rect.width as i32, rect.height as i32);
        self.surface.commit();
    }

    fn hide(&mut self) {
        if self.visible.take().is_some() {
            self.surface.attach(None, 0, 0);
            self.surface.commit();
        }
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        self.sub.destroy();
        self.viewport.destroy();
        self.surface.destroy();
    }
}

fn storage(bytes: &[u8]) -> Option<File> {
    let mut file = File::from(memfd_create(c"apus-frame", MemfdFlags::CLOEXEC).ok()?);
    file.write_all(bytes).ok()?;
    Some(file)
}

// Subsurface positions and viewport destinations are integral surface
// coordinates. Reject any patch that would require rounding physical pixels.
fn logical(r: Rect, scale: u32) -> Option<Rect> {
    if scale == 1 {
        return Some(r);
    }
    if scale == 0
        || [r.x, r.y, r.width, r.height]
            .iter()
            .any(|n| !n.is_multiple_of(scale))
    {
        return None;
    }
    Some(Rect {
        x: r.x / scale,
        y: r.y / scale,
        width: r.width / scale,
        height: r.height / scale,
    })
}

struct Sprite {
    rect: Rect,
    pixels: Arc<OnceLock<(File, u32)>>,
    buffer: Option<WlBuffer>,
}

impl Drop for Sprite {
    fn drop(&mut self) {
        if let Some(buffer) = self.buffer.take() {
            buffer.destroy();
        }
    }
}

pub(super) struct Presenter {
    globals: Globals,
    scale: u32,
    parent: WlSurface,
    base: Option<Layer>,
    buffers: Option<Buffers>,
    image: Option<Layer>,
    edit: Option<Edit>,
    sprite: Option<Sprite>,
    capture: Option<Rect>,
}

impl Presenter {
    pub fn new(window: &Window, g: &Globals) -> Option<Self> {
        Some(Self {
            globals: g.clone(),
            scale: 0,
            parent: WlSurface::from_id(&g.conn, surface_id(window)?).ok()?,
            base: None,
            buffers: None,
            image: None,
            edit: None,
            sprite: None,
            capture: None,
        })
    }

    pub fn ready(&mut self, window: &Window) -> bool {
        let factor = window.scale_factor();
        let scale = if factor.fract() == 0. {
            factor as u32
        } else {
            0
        };
        let previous = std::mem::replace(&mut self.scale, scale);
        if previous != scale || scale == 0 {
            return false;
        }
        if scale == 1 {
            return true;
        }
        let size = window.inner_size();
        size.width.is_multiple_of(scale) && size.height.is_multiple_of(scale)
    }

    pub fn present(&mut self, window: &Window, device: &Device, patch: Patch<'_>) -> Option<Rect> {
        let bounds = patch.bounds;
        let g = &self.globals;
        if self.buffers.is_none() {
            self.buffers = Some(Buffers::new(g)?);
        }
        let buffers = self.buffers.as_mut()?;
        let movement = match patch.ops {
            [Blit::Fill(r, bg), Blit::Copy { from, x, y }] if *r == bounds => {
                Some((bg, from, x, y))
            }
            // The gap may contain text. The unmodified parent preserves it.
            [
                Blit::Copy { from: r, .. },
                Blit::Fill(erase, bg),
                Blit::Copy { from, x, y },
            ] if *r == bounds && erase == from => Some((bg, from, x, y)),
            _ => None,
        };
        if let Some((bg, from, x, y)) = movement {
            let to = absolute(
                patch.area,
                Rect {
                    x: *x,
                    y: *y,
                    ..*from
                },
            );
            let from = absolute(patch.area, *from);
            if to.width * to.height > 4 * 1024 * 1024 {
                return None;
            }
            let dest = logical(to, self.scale)?;
            let source = logical(from, self.scale)?;
            let Some(sprite) = self.sprite.as_mut().filter(|s| s.rect == from) else {
                // After invalidation or a large placement, use this GPU
                // frame to cache the fully sampled and blended pixels.
                self.capture = Some(to);
                return None;
            };
            if let Some(layer) = self.image.as_mut().filter(|l| l.visible.is_some()) {
                layer.sub.set_position(dest.x as i32, dest.y as i32);
                layer.visible = Some(dest);
            } else {
                if sprite.pixels.get().is_none() {
                    let _ = device.poll(wgpu::PollType::Poll);
                }
                let (pixels, pitch) = sprite.pixels.get()?;
                let bg = buffers.upload(g, from, &[*bg | 0xff000000])?;
                // New subsurfaces stack above older ones. Cover the image in
                // the parent once and keep the moving copy above that mask.
                let base = self.base.get_or_insert_with(|| Layer::new(g, &self.parent));
                base.show(source, bg);
                let layer = self
                    .image
                    .get_or_insert_with(|| Layer::new(g, &self.parent));
                let pool =
                    g.shm
                        .create_pool(pixels.as_fd(), (*pitch * to.height) as i32, &g.qh, ());
                let buffer = pool.create_buffer(
                    0,
                    to.width as i32,
                    to.height as i32,
                    *pitch as i32,
                    Format::Xrgb8888,
                    &g.qh,
                    AtomicBool::new(false),
                );
                pool.destroy();
                layer.show(dest, &buffer);
                sprite.buffer = Some(buffer);
            }
            sprite.rect = to;
        } else {
            if self.sprite.as_ref().is_some_and(|s| s.buffer.is_some()) {
                return None;
            }
            // A primed image with no active layer is still in the parent.
            self.sprite = None;
            let edit = Edit::apply(self.edit.as_ref(), patch)?;
            let dest = logical(edit.rect, self.scale)?;
            let buffer = buffers.upload(g, edit.rect, &edit.pixels)?;
            let layer = self.base.get_or_insert_with(|| Layer::new(g, &self.parent));
            layer.show(dest, buffer);
            self.edit = Some(edit);
        }
        window.pre_present_notify();
        self.parent.commit();
        let _ = g.conn.flush();
        Some(bounds)
    }

    // In particular, handle a completed readback on the compositor's frame
    // callback, before the PTY produces another placement.
    pub fn poll_images(&self, device: &Device) {
        if self
            .sprite
            .as_ref()
            .is_some_and(|s| s.pixels.get().is_none() && Arc::strong_count(&s.pixels) > 1)
        {
            let _ = device.poll(wgpu::PollType::Poll);
        }
    }

    pub fn submitted(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder,
        target: &Texture,
        first: Option<Rect>,
    ) {
        // Removal is synchronized with the swapchain's next parent commit.
        if let Some(base) = &mut self.base {
            base.hide();
        }
        if let Some(image) = &mut self.image {
            image.hide();
        }
        self.edit = None;
        self.sprite = None;
        // Prime small newly placed images on the initial GPU frame. Avoid
        // repeated readbacks on video-like retransmissions or large pictures.
        if let Some(rect) = self
            .capture
            .take()
            .or_else(|| first.filter(|r| r.width * r.height <= 1024 * 1024))
            && logical(rect, self.scale).is_some()
            && rect.x + rect.width <= target.width()
            && rect.y + rect.height <= target.height()
            && target.usage().contains(TextureUsages::COPY_SRC)
        {
            let pixels = Arc::new(OnceLock::new());
            self.sprite = Some(Sprite {
                rect,
                pixels: pixels.clone(),
                buffer: None,
            });
            apus::read_bgra(device, encoder, target, rect, move |bytes, pitch| {
                if Arc::strong_count(&pixels) > 1
                    && let Some(file) = storage(bytes)
                {
                    let _ = pixels.set((file, pitch));
                }
            });
        }
    }

    pub fn invalidate(&mut self) {
        self.capture = None;
    }
}
