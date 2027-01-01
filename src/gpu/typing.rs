//! Cache one strip of printable ASCII in the active typing style. Use the
//! same atlas, shader and color conversion as normal presentation. No GPU
//! wait is required on a keypress, including the first use of a new style.
use super::*;
use crate::screen::Word;
use std::sync::{Arc, OnceLock};

const FIRST: u32 = 33;
const COUNT: u32 = 94;

pub(super) struct Tiles {
    style: [u32; 3],
    pixels: Arc<OnceLock<Vec<Arc<[u8]>>>>,
}

impl Tiles {
    pub fn get(&self, device: &Device, [ch, fg, bg, flags]: Word) -> Option<Arc<[u8]>> {
        if [fg, bg, flags] != self.style {
            return None;
        }
        if self.pixels.get().is_none() {
            // Run a completed map callback even if the previous presentation
            // was followed only by local edits. Never wait for the buffer.
            let _ = device.poll(PollType::Poll);
        }
        self.pixels
            .get()?
            .get(ch.checked_sub(FIRST)? as usize)
            .cloned()
    }
}

impl Renderer {
    /// Record a separate submission *after* the prompt has been drawn. A
    /// cache miss must not delay presentation of the prompt or the first key.
    pub fn prepare_letters(&mut self, typing: bool) -> Option<CommandBuffer> {
        let style = self.screen.input_style?;
        if self.mode != Mode::Incremental
            || self
                .letters
                .as_ref()
                .is_some_and(|t| !typing || t.style == style)
            || self.fonts.free_slots() < COUNT as usize
            || !matches!(
                self.format,
                TextureFormat::Bgra8UnormSrgb | TextureFormat::Bgra8Unorm
            )
            || self.device.limits().max_texture_dimension_2d < self.cell.width() * COUNT
        {
            return None;
        }
        // All glyphs for the visible frame have already been encoded. These
        // ASCII outlines fit in the atlas without evicting any resident slot.
        self.fonts.begin(&[], 0);
        let [fg, bg, flags] = style;
        let mut grid = Vec::with_capacity(HEADER + COUNT as usize);
        grid.extend(screen::pack_header([
            [COUNT, 1, bg, self.format.is_srgb() as u32],
            [0, u32::MAX, 0, 0],
        ]));
        for c in FIRST..FIRST + COUNT {
            grid.push(screen::glyph(&mut self.fonts, [c, fg, bg, flags]));
        }
        self.scale_outlines();
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.grow_atlas(&mut encoder);
        rasterize(
            &self.device,
            &mut encoder,
            &self.compute,
            self.dispatch,
            &self.fonts,
            &self.atlas,
        );
        let grid = upload(&self.device, &grid);
        let group = bind(
            &self.device,
            self.display.get_bind_group_layout(0),
            &[&grid, &self.atlas, &self.colors],
        );
        let size = Extent3d {
            width: self.cell.width() * COUNT,
            height: self.cell.height(),
            depth_or_array_layers: 1,
        };
        let strip = self.device.create_texture(&TextureDescriptor {
            label: Some("typing tiles"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: self.format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        paint(&mut encoder, &strip, &self.display, &group, Paint::Full);
        let row = self.cell.width() as usize * 4;
        let pixels = Arc::new(OnceLock::new());
        self.letters = Some(Tiles {
            style,
            pixels: pixels.clone(),
        });
        let rect = crate::Rect {
            x: 0,
            y: 0,
            width: size.width,
            height: size.height,
        };
        super::read_bgra(
            &self.device,
            &mut encoder,
            &strip,
            rect,
            move |bytes, pitch| {
                let tiles = (0..COUNT as usize)
                    .map(|i| {
                        let mut data = Vec::with_capacity(row * size.height as usize);
                        for line in bytes.chunks_exact(pitch as usize) {
                            data.extend_from_slice(&line[i * row..(i + 1) * row]);
                        }
                        Arc::from(data)
                    })
                    .collect();
                let _ = pixels.set(tiles);
            },
        );
        Some(encoder.finish())
    }
}
