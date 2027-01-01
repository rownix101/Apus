//! Present small, self-contained changes using the redirected XWayland
//! drawable. Vulkan remains the source of all glyphs and sampled images.
//! Never mix draws with an outstanding Present request on the same window.
use super::updates::{Edit, Patch, Updates};
use apus::{Blit, Rect};
use winit::{
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};
use x11rb::{
    connection::Connection,
    errors::ReplyOrIdError,
    protocol::{
        Event,
        present::{self, ConnectionExt as _},
        xproto::{
            ChangeGCAux, ChangeWindowAttributesAux, ConnectionExt, CreateGCAux, EventMask,
            ImageFormat, ImageOrder, MapState, Rectangle, Visibility, VisualClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

const MAX_PIXELS: u32 = 4 * 1024 * 1024;

pub(super) struct Presenter {
    conn: RustConnection,
    window: u32,
    gc: u32,
    depth: u8,
    pending: usize,
    visible: bool,
    scratch: Option<(u32, u16, u16)>,
    dirty: bool,
}

impl Presenter {
    pub fn new(w: &Window) -> Option<Self> {
        let RawWindowHandle::Xlib(h) = w.window_handle().ok()?.as_raw() else {
            return None;
        };
        if std::env::var("APUS_X11_BLIT").as_deref() == Ok("0") {
            return None;
        }
        // A separate connection owns the GC and pixmap and receives Present
        // completion events without consuming winit's or the driver's events.
        let (conn, screen) = x11rb::connect(None).ok()?;
        if !conn
            .query_extension(b"XWAYLAND")
            .ok()?
            .reply()
            .ok()?
            .present
        {
            return None;
        }
        let window = h.window as u32;
        let mask = EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY | EventMask::VISIBILITY_CHANGE;
        conn.change_window_attributes(window, &ChangeWindowAttributesAux::new().event_mask(mask))
            .ok()?
            .check()
            .ok()?;
        let attrs = conn.get_window_attributes(window).ok()?.reply().ok()?;
        let depth = conn.setup().roots[screen]
            .allowed_depths
            .iter()
            .find(|d| {
                matches!(d.depth, 24 | 32)
                    && d.visuals.iter().any(|v| {
                        v.visual_id == attrs.visual
                            && v.class == VisualClass::TRUE_COLOR
                            && (v.red_mask, v.green_mask, v.blue_mask) == (0xff0000, 0xff00, 0xff)
                    })
            })?
            .depth;
        conn.present_query_version(1, 0).ok()?.reply().ok()?;
        conn.present_select_input(
            conn.generate_id().ok()?,
            window,
            present::EventMask::COMPLETE_NOTIFY,
        )
        .ok()?
        .check()
        .ok()?;
        let setup = conn.setup();
        if setup.image_byte_order != ImageOrder::LSB_FIRST
            || !setup
                .pixmap_formats
                .iter()
                .any(|f| f.depth == depth && f.bits_per_pixel == 32 && f.scanline_pad <= 32)
        {
            return None;
        }
        let gc = conn.generate_id().ok()?;
        conn.create_gc(gc, window, &CreateGCAux::new().graphics_exposures(0))
            .ok()?
            .check()
            .ok()?;
        Some(Self {
            conn,
            window,
            gc,
            depth,
            pending: 0,
            visible: attrs.map_state == MapState::VIEWABLE,
            scratch: None,
            dirty: false,
        })
    }

    pub fn ready(&mut self, updates: &mut Updates) -> Result<bool, ReplyOrIdError> {
        while let Some(e) = self.conn.poll_for_event()? {
            match e {
                Event::PresentCompleteNotify(e) if e.kind == present::CompleteKind::PIXMAP => {
                    if self.pending == 0 || e.mode == present::CompleteMode::SKIP {
                        updates.invalidate();
                    }
                    self.pending = self.pending.saturating_sub(1);
                }
                Event::VisibilityNotify(e) => {
                    self.visible = e.state == Visibility::UNOBSCURED;
                    updates.invalidate();
                }
                Event::UnmapNotify(_) => {
                    self.visible = false;
                    updates.invalidate();
                }
                Event::MapNotify(_) => {
                    self.visible = true;
                    updates.invalidate();
                }
                Event::Error(e) => return Err(e.into()),
                _ => updates.invalidate(),
            }
        }

        if !self.visible {
            updates.invalidate();
        }
        Ok(self.visible && self.pending == 0)
    }

    pub fn present(&mut self, patch: Patch<'_>) -> Result<Option<Rect>, ReplyOrIdError> {
        let Patch { area, bounds, ops } = patch;
        // A short row edit with a caret fits in a single atomic PutImage.
        // No scratch pixmap or server round trip on the first key.
        if ops.len() > 1
            && bounds.width * bounds.height <= 4096
            && let Some(edit) = Edit::apply(None, patch)
        {
            let r = edit.rect;
            self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                self.window,
                self.gc,
                r.width as u16,
                r.height as u16,
                r.x as i16,
                r.y as i16,
                0,
                self.depth,
                bytemuck::cast_slice(&edit.pixels),
            )?;
            self.conn.flush()?;
            self.dirty = true;
            return Ok(Some(bounds));
        }
        // A single operation can update the window directly. For overlapping
        // moves and edits, compose off screen so readers only see whole frames.
        let w = bounds.width as u16;
        let h = bounds.height as u16;
        let (dst, dx, dy) = if ops.len() == 1 {
            (self.window, area.x as i32, area.y as i32)
        } else {
            if bounds.width * bounds.height > MAX_PIXELS {
                return Ok(None);
            }
            (self.pixmap(w, h)?, -(bounds.x as i32), -(bounds.y as i32))
        };
        let dest = |r: Rect| Rectangle {
            x: (r.x as i32 + dx) as i16,
            y: (r.y as i32 + dy) as i16,
            width: r.width as u16,
            height: r.height as u16,
        };
        for op in ops {
            match *op {
                Blit::Fill(r, rgb) => self.fill(dst, dest(r), rgb)?,
                Blit::Pixels(r, ref bytes) => {
                    let r = dest(r);
                    self.conn.put_image(
                        ImageFormat::Z_PIXMAP,
                        dst,
                        self.gc,
                        r.width,
                        r.height,
                        r.x,
                        r.y,
                        0,
                        self.depth,
                        bytes,
                    )?;
                }
                Blit::Copy { from, x, y } => {
                    let to = dest(Rect { x, y, ..from });
                    self.conn.copy_area(
                        self.window,
                        dst,
                        self.gc,
                        (from.x + area.x) as i16,
                        (from.y + area.y) as i16,
                        to.x,
                        to.y,
                        to.width,
                        to.height,
                    )?;
                }
            }
        }
        if dst != self.window {
            let x = (area.x + bounds.x) as i16;
            let y = (area.y + bounds.y) as i16;
            self.conn
                .copy_area(dst, self.window, self.gc, 0, 0, x, y, w, h)?;
        }
        self.conn.flush()?;
        self.dirty = true;
        Ok(Some(bounds))
    }

    fn pixmap(&mut self, width: u16, height: u16) -> Result<u32, ReplyOrIdError> {
        if let Some((id, w, h)) = self.scratch {
            if width <= w && height <= h {
                return Ok(id);
            }
            self.conn.free_pixmap(id)?;
            self.scratch = None;
        }
        let id = self.conn.generate_id()?;
        self.conn
            .create_pixmap(self.depth, id, self.window, width, height)?
            .check()?;
        self.scratch = Some((id, width, height));
        Ok(id)
    }

    fn fill(&self, target: u32, r: Rectangle, color: u32) -> Result<(), ReplyOrIdError> {
        self.conn
            .change_gc(self.gc, &ChangeGCAux::new().foreground(color | 0xff000000))?;
        self.conn.poly_fill_rectangle(target, self.gc, &[r])?;
        Ok(())
    }

    pub fn submitted(&mut self) {
        // Order outstanding X requests before switching back to Vulkan, whose
        // swapchain presents through a different connection.
        if std::mem::take(&mut self.dirty) {
            let _ = self.conn.sync();
        }
        self.pending += 1;
    }
}
