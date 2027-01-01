//! Bounded, per-screen inline graphics. Decoders never open client-supplied paths.
use super::*;
use std::collections::HashMap;
mod kitty;
mod sixel;

const SIDE: u32 = 4096;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_IMAGES: usize = 256;
const MAX_PLACEMENTS: usize = 512;

pub struct Raster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    order: u64,
}

#[derive(Clone)]
pub struct Placement {
    pub image: Arc<Raster>,
    pub line: i32,
    pub column: usize,
    pub offset: [u32; 2],
    pub size: [u32; 2],
    pub source: [u32; 4],
    pub cell: [u32; 2],
    requested: [u32; 2],
    pub fixed: bool,
    id: u32,
    placement: u32,
    z: i32,
    sixel: bool,
}

impl Placement {
    /// Kitty sizes unspecified axes in source pixels, even after a font change.
    pub fn dimensions(&self, cell: [u32; 2]) -> ([f32; 2], [f32; 2]) {
        let [cw, ch] = cell;
        let [cols, rows] = self.requested;
        let [_, _, w, h] = self.source.map(|v| v as f32);
        let x = self.offset[0].min(cw - 1) as f32;
        let y = self.offset[1].min(ch - 1) as f32;
        let width = cols as f32 * cw as f32 - x;
        let height = rows as f32 * ch as f32 - y;
        let size = match (cols, rows) {
            (0, 0) if self.sixel => [
                self.size[0] as f32 * cw as f32 / self.cell[0] as f32,
                self.size[1] as f32 * ch as f32 / self.cell[1] as f32,
            ],
            (0, 0) => [w, h],
            (0, _) => [height * w / h, height],
            (_, 0) => [width, width * h / w],
            _ => [width, height],
        };
        ([x, y], size)
    }

    // Kitty tracks cursor advance separately from the drawable rectangle.
    fn rows(&self) -> i32 {
        let [cols, rows] = self.requested;
        let [_, _, w, h] = self.source;
        let [cw, ch] = self.cell;
        (match (cols, rows) {
            (0, 0) => (self.offset[1] + self.size[1]).div_ceil(ch),
            (_, 0) => ((cols * cw + self.offset[0]) * h).div_ceil(w * ch),
            _ => rows,
        }) as i32
    }

    fn columns(&self) -> usize {
        let [cols, rows] = self.requested;
        let [_, _, w, h] = self.source;
        let [cw, ch] = self.cell;
        (match (cols, rows) {
            (0, 0) => (self.offset[0] + self.size[0]).div_ceil(cw),
            (0, _) => ((rows * ch + self.offset[1]) * w).div_ceil(h * cw),
            _ => cols,
        }) as usize
    }
}

#[derive(Default)]
pub(super) struct Graphics {
    pub(super) display_mode: bool,
    pub(super) cursor_right: bool,
    pub(super) private_palette: bool,
    next_order: u64,
    numbers: Vec<(u32, u32)>,
    images: HashMap<u32, Arc<Raster>>,
    placements: Vec<Placement>,
    pending: Option<kitty::Transfer>,
    palette: Option<Box<[[u8; 4]; 256]>>,
}

impl Graphics {
    fn store_raster(&mut self, mut image: Raster) -> Arc<Raster> {
        image.order = self.next_order;
        self.next_order += 1;
        Arc::new(image)
    }

    pub(super) fn cancel(&mut self) {
        self.pending = None;
    }
    fn fits(&self, id: u32, bytes: usize) -> bool {
        let named: usize = self
            .images
            .iter()
            .filter(|(key, _)| **key != id)
            .map(|(_, i)| i.rgba.len())
            .sum();
        let anonymous: usize = self
            .placements
            .iter()
            .filter(|p| p.id == 0)
            .map(|p| p.image.rgba.len())
            .sum();
        named + anonymous + bytes <= MAX_BYTES
            && (id == 0 || self.images.contains_key(&id) || self.images.len() < MAX_IMAGES)
    }
    pub(super) fn shift(&mut self, start: i32, end: i32, delta: i32, history: usize) {
        self.placements.retain_mut(|p| {
            if p.fixed {
                return true;
            }
            if p.line < end && (p.line >= start || start == 0) {
                p.line += delta;
                let top = if start == 0 { -(history as i32) } else { start };
                p.line + p.rows() > top && p.line < end
            } else {
                true
            }
        });
    }
    pub(super) fn erase(&mut self, mode: &ansi::ClearMode, cursor: Point) {
        self.placements.retain(|p| match mode {
            ansi::ClearMode::All => p.line + p.rows() <= 0,
            ansi::ClearMode::Saved => p.line >= 0,
            ansi::ClearMode::Below => (p.line, p.column) < (cursor.line.0, cursor.column.0),
            ansi::ClearMode::Above => {
                p.line + p.rows() <= 0 || (p.line, p.column) > (cursor.line.0, cursor.column.0)
            }
        });
    }
}

impl<T> Term<T> {
    pub fn graphics(&self) -> &[Placement] {
        &self.graphics.placements
    }
    /// An incomplete multichunk transmission may require an image upload.
    pub fn receiving_image(&self) -> bool {
        self.graphics.pending.is_some()
    }
    pub fn set_graphics_cell(&mut self, width: u32, height: u32) {
        self.graphics_cell = [width.clamp(1, 65535), height.clamp(1, 65535)];
    }
}

impl<T: EventListener> Term<T> {
    pub(super) fn report_graphics(&self, item: u16, action: u16) {
        let response = match (item, action) {
            (1, 1 | 4) => "0;256",
            (2, 1 | 4) => "0;4096;4096",
            (1 | 2, _) => "2",
            _ => "1",
        };
        self.event_proxy
            .send_event(Event::PtyWrite(format!("\x1b[?{item};{response}S")));
    }

    fn place_image(&mut self, mut p: Placement, stay: bool) {
        let point = self.grid.cursor.point;
        if !p.fixed {
            p.line = point.line.0;
            p.column = point.column.0;
        }
        let rows = p.rows();
        let columns = p.columns();
        let below = p.sixel && !self.graphics.cursor_right;
        let placements = &mut self.graphics.placements;
        if p.id != 0 && p.placement != 0 {
            placements.retain(|old| (old.id, old.placement) != (p.id, p.placement));
        }
        if placements.len() >= MAX_PLACEMENTS {
            placements.remove(0);
        }
        // Equal z indices follow transmission order, even on subsequent puts.
        let index = placements.partition_point(|old| (old.z, old.image.order) <= (p.z, p.image.order));
        placements.insert(index, p);
        if !stay {
            let down = if below { rows } else { rows - 1 };
            for _ in 0..down.min(self.screen_lines() as i32) {
                self.linefeed();
            }
            if !below {
                self.goto_col((point.column.0 + columns).min(self.columns() - 1));
            }
        }
    }
}
