mod typing;
use crate::font::{EDGE_CACHE_BYTES, Fonts, SLOTS};
use crate::screen::{self, HEADER, Packed};
use crate::{CellSize, UploadMode, upload::Uploads};
use alacritty_terminal::{Term, event::EventListener, grid::Dimensions};
use wgpu::{util::DeviceExt, *};

#[derive(Clone, Copy, Default, Debug)]
pub struct FrameStats {
    /// Host-to-GPU grid payload, including metadata and sparse destination indices.
    pub grid_bytes: usize,
    /// Staging slot use including alignment padding.
    pub staged_bytes: u64,
    pub grid_writes: usize,
    pub glyphs: usize,
    pub glyph_bytes: usize,
    /// Sum of scissor areas. Overlaps count twice, actual driver work may vary.
    pub shaded_pixels: u64,
    pub copied_pixels: u64,
}

/// Full redraws the whole screen, Direct isolates incremental uploads, and
/// Incremental also retains pixels on targets supporting texture copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Full,
    Direct,
    Incremental,
    #[cfg(feature = "bench-ab")]
    NaiveRaster,
    #[cfg(feature = "bench-ab")]
    Unbatched,
}

// The benchmark reference shader stores f32 instead of packed sample counts.
impl Mode {
    fn naive(self) -> bool {
        match self {
            #[cfg(feature = "bench-ab")]
            Mode::NaiveRaster => true,
            _ => false,
        }
    }
}

fn glyph_bytes(mode: Mode, cell: CellSize) -> u64 {
    u64::from(cell.stride() * cell.height()) * if mode.naive() { 4 } else { 1 }
}
const INITIAL_SLOTS: usize = 128;

fn glyph_atlas(device: &Device, slots: usize, mode: Mode, cell: CellSize) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("glyph atlas"),
        size: slots as u64 * glyph_bytes(mode, cell),
        usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Copy a region of an 8-bit BGRA texture without waiting for the GPU.
/// The callback receives the padded rows and their stride, in bytes.
pub fn read_bgra(
    device: &Device,
    encoder: &mut CommandEncoder,
    texture: &Texture,
    rect: screen::Rect,
    ready: impl FnOnce(&[u8], u32) + Send + 'static,
) {
    let pitch = (rect.width * 4).next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&BufferDescriptor {
        label: Some("window pixels"),
        size: u64::from(pitch) * u64::from(rect.height),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            origin: Origin3d {
                x: rect.x,
                y: rect.y,
                z: 0,
            },
            ..texture.as_image_copy()
        },
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                bytes_per_row: Some(pitch),
                ..Default::default()
            },
        },
        Extent3d {
            width: rect.width,
            height: rect.height,
            depth_or_array_layers: 1,
        },
    );
    let read = buffer.clone();
    encoder.map_buffer_on_submit(&buffer, MapMode::Read, .., move |result| {
        if result.is_ok() {
            ready(&read.slice(..).get_mapped_range(), pitch);
        }
    });
}

pub struct Renderer {
    cell: CellSize,
    mode: Mode,
    screen: screen::Screen,
    images: crate::images::Images,
    letters: Option<typing::Tiles>,
    retained: Option<Texture>,
    valid: bool,
    grid_stale: bool,
    device: Device,
    staging: Uploads,
    glyph_inputs: Option<GlyphInputs>,
    compute: ComputePipeline,
    dispatch: [u32; 2],
    scatter_threshold: usize,
    display: RenderPipeline,
    atlas: Buffer,
    colors: Buffer,
    fonts: Fonts,
    grid: Option<(Buffer, BindGroup)>,
    uploads: Vec<std::ops::Range<usize>>,
    scatter: Option<Scatter>,
    labels_resident: bool,
    full_snapshot: Vec<screen::Word>,
    cells: Vec<Packed>,
    format: TextureFormat,
}

impl Renderer {
    pub fn new(device: &Device, queue: &Queue, format: TextureFormat, mode: Mode) -> Self {
        Self::with_cell(device, queue, format, mode, CellSize::default())
    }

    pub fn with_cell(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        mode: Mode,
        cell: CellSize,
    ) -> Self {
        let upload = match std::env::var("APUS_UPLOAD").as_deref() {
            Ok("legacy") => UploadMode::Legacy,
            Ok("reuse") => UploadMode::Reuse,
            _ => UploadMode::Ring,
        };
        Self::build(device, queue, format, mode, upload, cell, None)
    }

    pub fn with_upload(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        mode: Mode,
        upload: UploadMode,
    ) -> Self {
        Self::build(
            device,
            queue,
            format,
            mode,
            upload,
            CellSize::default(),
            None,
        )
    }

    /// Panes share the window's raster pipeline. Cell size only changes
    /// dispatch dimensions and glyph data, and each atlas stays independent.
    pub fn for_pane(&self, queue: &Queue, mode: Mode, cell: CellSize) -> Self {
        Self::build(
            &self.device,
            queue,
            self.format,
            mode,
            self.staging.mode,
            cell,
            (!self.mode.naive()).then_some(&self.compute),
        )
    }

    /// Reassign a renderer on the same device, font family and cell size.
    /// The next capture must ignore damage hints from the previous terminal.
    pub fn reset_for_pane(&mut self) {
        self.images.clear();
        self.screen.invalidate();
        self.full_snapshot.clear();
        self.labels_resident = false;
        self.valid = false;
        self.grid_stale = true;
    }

    /// Plan an update from the last completed window frame. A failed plan
    /// still records this frame as the next potential source for reuse.
    pub fn window_patch(
        &mut self,
        area: screen::Rect,
        previous: &mut Option<crate::Presented>,
        reusable: bool,
        ops: &mut Vec<crate::Blit>,
    ) -> Option<screen::Rect> {
        let old = previous.take();
        let sprite = self.images.frame(area)?;
        *previous = self.screen.frame(area, sprite);
        if !reusable
            || self.mode != Mode::Incremental
            || self.screen.reset
            || !self.fonts.jobs.is_empty()
            || self.fonts.new_colors != 0
        {
            return None;
        }
        let bounds = self.screen.patch(&old?, previous.as_ref()?, ops, |word| {
            self.letters.as_ref()?.get(&self.device, word)
        })?;
        // CPU cells were prepared as usual. A subsequent Vulkan frame must
        // resync any text or cursor damage that bypassed its retained grid.
        if !self.screen.rects.is_empty() {
            self.grid_stale = true;
            self.valid = false;
        }
        Some(bounds)
    }

    pub fn labels_match(&self, cols: u32, rows: u32, words: &[screen::Word], bg: u32) -> bool {
        self.labels_resident
            && self.full_snapshot[0] == [cols, rows, bg, self.format.is_srgb() as u32]
            && &self.full_snapshot[2..] == words
    }

    pub fn cell_size(&self) -> CellSize {
        self.cell
    }

    fn build(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        mode: Mode,
        upload: UploadMode,
        cell: CellSize,
        shared: Option<&ComputePipeline>,
    ) -> Self {
        if mode.naive() {
            assert_eq!(cell, CellSize::default());
        }
        let atlas = glyph_atlas(device, INITIAL_SLOTS, mode, cell);
        let mut fonts = Fonts::new();
        fonts.cell = cell;
        fonts.edge_limit =
            device.limits().max_storage_buffer_binding_size as usize / size_of::<[f32; 4]>();
        let raster = || shared.cloned().unwrap_or_else(|| pipeline(device));
        let groups = [cell.stride().div_ceil(20), cell.height()];
        #[cfg(feature = "bench-ab")]
        let (compute, dispatch, scatter_threshold) = match mode {
            Mode::NaiveRaster => (
                compute_pipeline(device, include_wgsl!("../tests/fixtures/naive.wgsl")),
                [3, 3],
                4,
            ),
            Mode::Unbatched => (raster(), groups, usize::MAX),
            _ => (raster(), groups, 4),
        };
        #[cfg(not(feature = "bench-ab"))]
        let (compute, dispatch, scatter_threshold) = (raster(), groups, 4);
        let shader = device.create_shader_module(include_wgsl!("display.wgsl"));
        let display = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: None,
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: None,
                targets: &[Some(ColorTargetState {
                    format,
                    blend: (mode == Mode::Full).then_some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions {
                    constants: &[
                        ("cell_width", cell.width() as f64),
                        ("cell_height", cell.height() as f64),
                        ("naive_atlas", u8::from(mode.naive()) as f64),
                    ],
                    ..Default::default()
                },
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            cell,
            mode,
            screen: Default::default(),
            images: crate::images::Images::new(queue),
            letters: None,
            retained: None,
            valid: false,
            grid_stale: false,
            device: device.clone(),
            staging: Uploads::new(device, queue, upload),
            glyph_inputs: None,
            format,
            compute,
            dispatch,
            scatter_threshold,
            display,
            atlas,
            colors: self::upload(device, &[0u32]),
            fonts,
            grid: None,
            uploads: vec![],
            scatter: None,
            labels_resident: false,
            full_snapshot: vec![],
            cells: vec![],
        }
    }

    /// Call this while holding the PTY lock. Release it before prepare or encode.
    pub fn capture<T: EventListener>(
        &mut self,
        term: &mut Term<T>,
        motion: &mut crate::motion::Motion,
        now: std::time::Instant,
    ) {
        if motion.cell != self.cell {
            let theme = motion.theme.clone();
            *motion = crate::motion::Motion::with_cell(self.cell);
            motion.theme = theme;
        }
        let scroll = if term.graphics().is_empty() {
            0
        } else {
            let (offset, skip) =
                motion.viewport(term.grid().display_offset(), term.history_size(), now);
            offset * self.cell.height() as i32 - skip as i32
        };
        self.images.capture(
            term.graphics(),
            scroll,
            (term.screen_lines() as u32 * self.cell.height()) as i32,
            self.cell,
        );
        if self.mode == Mode::Full {
            if term.readline_repainting(now)
                && self.full_snapshot.first().is_some_and(|header| {
                    header[..2] == [term.columns() as u32, term.screen_lines() as u32]
                })
            {
                motion.active = true;
                return;
            }
            self.labels_resident = false;
            self.full_snapshot = screen::snapshot(term, motion, now);
        } else {
            self.screen.capture(term, motion, now);
        }
    }

    /// Resolve glyphs for dirty spans, never under the PTY lock.
    pub fn prepare(&mut self) {
        if self.mode == Mode::Full {
            self.full_snapshot[0][3] = self.format.is_srgb() as u32;
            screen::prepare_full(&mut self.fonts, &self.full_snapshot, &mut self.cells);
        } else {
            self.screen.prepare(&mut self.fonts, &mut self.cells);
            if self.screen.reset {
                self.letters = None;
            }
        }
        self.scale_outlines();
    }

    fn scale_outlines(&mut self) {
        // Transform only newly outlined glyphs, before supersampling.
        if self.cell != CellSize::default() {
            let sx = self.cell.width() as f32 / crate::CELL_WIDTH as f32;
            let sy = self.cell.height() as f32 / crate::CELL_HEIGHT as f32;
            for [x0, y0, x1, y1] in &mut self.fonts.edges {
                *x0 *= sx;
                *x1 *= sx;
                *y0 *= sy;
                *y1 *= sy;
            }
            for job in &mut self.fonts.jobs {
                job[3] = self.cell.stride() / 4;
            }
        }
    }

    /// Encode one frame. Submit this encoder before encoding the next frame.
    pub fn encode(&mut self, encoder: &mut CommandEncoder, target: &Texture) -> FrameStats {
        let stats = self.encode_frame(encoder, target, Paint::Full);
        let bounds = screen::Rect {
            x: 0,
            y: 0,
            width: target.width(),
            height: target.height(),
        };
        self.images.draw(&self.device, encoder, target, bounds);
        stats
    }

    /// Draw a pane on an already initialized frame.
    pub fn encode_area(
        &mut self,
        encoder: &mut CommandEncoder,
        target: &Texture,
        area: screen::Rect,
    ) -> FrameStats {
        let stats = self.encode_frame(encoder, target, Paint::Pane(area));
        self.images.draw(&self.device, encoder, target, area);
        stats
    }

    fn grow_atlas(&mut self, encoder: &mut CommandEncoder) {
        // Jobs are appended in slot order. Slot zero is reserved for blanks.
        let Some(&[last, ..]) = self.fonts.jobs.last() else {
            return;
        };
        let needed = last as usize + 1;
        if needed as u64 * glyph_bytes(self.mode, self.cell) <= self.atlas.size() {
            return;
        }
        let next = glyph_atlas(
            &self.device,
            needed.next_power_of_two().min(SLOTS),
            self.mode,
            self.cell,
        );
        encoder.copy_buffer_to_buffer(&self.atlas, 0, &next, 0, self.atlas.size());
        self.atlas = next;
        // Both compute and display bind the atlas. Keep the resident grid intact.
        self.glyph_inputs = None;
        if let Some((buf, group)) = &mut self.grid {
            *group = bind(
                &self.device,
                self.display.get_bind_group_layout(0),
                &[buf, &self.atlas, &self.colors],
            );
        }
    }

    fn update_colors(&mut self, encoder: &mut CommandEncoder, stats: &mut FrameStats) {
        let pixels = &self.fonts.colors;
        let start = self.fonts.color_start;
        if pixels.is_empty() {
            if self.colors.size() == 4 {
                return;
            }
            // Atlas reset without any new emoji. Drop stale slot mappings.
            self.colors = upload(&self.device, &[0u32]);
        } else {
            if start == pixels.len() {
                return;
            }
            let bytes = bytemuck::cast_slice(pixels);
            let grow = self.colors.size() < bytes.len() as u64;
            if grow {
                let next = self.device.create_buffer(&BufferDescriptor {
                    label: Some("color glyphs"),
                    size: bytes.len().next_power_of_two() as u64,
                    usage: BufferUsages::STORAGE | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                });
                if start > 0 {
                    // Keep this copy disjoint from queue writes to the new header.
                    let offset = (SLOTS * 4) as u64;
                    encoder.copy_buffer_to_buffer(
                        &self.colors,
                        offset,
                        &next,
                        offset,
                        ((start - SLOTS) * 4) as u64,
                    );
                }
                self.colors = next;
            }
            // Reusing a buffer after an atlas reset requires clearing stale mappings.
            // Otherwise only the newly assigned slots and tiles have changed.
            if start == 0 {
                self.staging.write(encoder, &self.colors, 0, bytes);
                stats.glyph_bytes += bytes.len();
            } else {
                let slots = if grow {
                    0..SLOTS
                } else {
                    self.fonts.color_slots.clone()
                };
                let header = &bytes[slots.start * 4..slots.end * 4];
                self.staging
                    .write(encoder, &self.colors, (slots.start * 4) as u64, header);
                self.staging.write(
                    encoder,
                    &self.colors,
                    (start * 4) as u64,
                    &bytes[start * 4..],
                );
                stats.glyph_bytes += header.len() + bytes.len() - start * 4;
            }
            stats.glyphs += self.fonts.new_colors;
            if !grow {
                return;
            }
        }
        if let Some((buf, group)) = &mut self.grid {
            *group = bind(
                &self.device,
                self.display.get_bind_group_layout(0),
                &[buf, &self.atlas, &self.colors],
            );
        }
    }

    fn encode_frame(
        &mut self,
        encoder: &mut CommandEncoder,
        target: &Texture,
        paint_mode: Paint,
    ) -> FrameStats {
        let bounds = if let Paint::Pane(area) = paint_mode {
            area
        } else {
            screen::Rect {
                x: 0,
                y: 0,
                width: target.width(),
                height: target.height(),
            }
        };
        let size = Extent3d {
            width: bounds.width,
            height: bounds.height,
            depth_or_array_layers: 1,
        };
        let mut stats = FrameStats {
            glyphs: self.fonts.jobs.len(),
            glyph_bytes: (self.fonts.jobs.len() + self.fonts.edges.len()) * 16,
            ..Default::default()
        };
        self.grow_atlas(encoder);
        self.staging.begin(stats.glyph_bytes);
        if self.staging.mode == UploadMode::Legacy {
            rasterize(
                &self.device,
                encoder,
                &self.compute,
                self.dispatch,
                &self.fonts,
                &self.atlas,
            );
        } else if stats.glyphs > 0 {
            let jobs = bytemuck::cast_slice(&self.fonts.jobs);
            let edges = bytemuck::cast_slice(&self.fonts.edges);
            if self
                .glyph_inputs
                .as_ref()
                .is_none_or(|g| g.edges.size() < edges.len() as u64)
            {
                self.glyph_inputs = Some(GlyphInputs::new(
                    &self.device,
                    &self.compute,
                    &self.atlas,
                    self.atlas.size() / glyph_bytes(self.mode, self.cell),
                    edges.len() as u64,
                ));
            }
            let g = self.glyph_inputs.as_ref().unwrap();
            self.staging.write(encoder, &g.jobs, 0, jobs);
            self.staging.write(encoder, &g.edges, 0, edges);
            dispatch_glyphs(
                encoder,
                &self.compute,
                self.dispatch,
                &g.group,
                stats.glyphs as u32,
            );
            // The encoder holds the buffers until this dispatch completes.
            if g.edges.size() > EDGE_CACHE_BYTES as u64 {
                self.glyph_inputs = None;
            }
        }
        self.update_colors(encoder, &mut stats);
        let dense = self.screen.dense();
        // Clearing a pane needs only the fill colour. Keep the CPU grid current
        // and upload it in full when text or a cursor becomes visible again.
        if self.mode == Mode::Incremental
            && dense
            && !self.screen.reset
            && let Paint::Pane(area) = paint_mode
            && let Some((_, group)) = &self.grid
            && let Some(bg) = self.screen.solid_background(area)
        {
            stats.staged_bytes = self.staging.finish(encoder);
            stats.shaded_pixels = paint(
                encoder,
                target,
                &self.display,
                group,
                Paint::Decorations(&[Decoration::Fill(area, bg)]),
            );
            self.valid = false;
            self.grid_stale = true;
            return stats;
        }
        let cached = !matches!(self.mode, Mode::Full | Mode::Direct)
            && !self.screen.fading()
            && (!dense || self.screen.reset)
            && target.usage().contains(TextureUsages::COPY_DST)
            && size.height >= self.screen.height()
            && size.height + self.cell.height() <= self.device.limits().max_texture_dimension_2d;
        self.update_grid(encoder, cached, dense, &mut stats);
        stats.staged_bytes = self.staging.finish(encoder);
        let (_, group) = self.grid.as_ref().unwrap();
        if cached {
            let size = Extent3d {
                height: size.height + self.cell.height(),
                ..size
            };
            if self.retained.as_ref().is_none_or(|t| t.size() != size) {
                self.retained = Some(self.device.create_texture(&TextureDescriptor {
                    label: Some("retained terminal rows"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: self.format,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                    view_formats: &[],
                }));
                self.valid = false;
            }
            let cache = self.retained.as_ref().unwrap();
            let dirty = (self.valid && !self.screen.reset).then_some(self.screen.rects.as_slice());
            stats.shaded_pixels = paint(
                encoder,
                cache,
                &self.display,
                group,
                dirty.map_or(Paint::Full, Paint::Dirty),
            );
            self.valid = true;
            present_rows(
                encoder,
                cache,
                target,
                bounds,
                self.screen.top(),
                self.screen.height(),
                self.cell.height(),
            );
            stats.copied_pixels = u64::from(bounds.width) * u64::from(bounds.height);
        } else {
            self.valid = false;
            stats.shaded_pixels = paint(encoder, target, &self.display, group, paint_mode);
        }
        stats
    }

    /// Tab and pane labels use the same glyph atlas format as terminal text.
    pub fn encode_labels(
        &mut self,
        encoder: &mut CommandEncoder,
        target: &Texture,
        cols: u32,
        lines: &[u32],
        words: &[screen::Word],
    ) {
        self.encode_labels_on(encoder, target, cols, lines, words, 0)
    }

    pub fn encode_labels_on(
        &mut self,
        encoder: &mut CommandEncoder,
        target: &Texture,
        cols: u32,
        lines: &[u32],
        words: &[screen::Word],
        bg: u32,
    ) {
        let rows = lines.len() as u32;
        assert_eq!(self.mode, Mode::Full);
        assert_eq!(words.len(), (cols * rows) as usize);
        // Clear the gutters in the same colour space as display.wgsl.
        let channel = |shift: u32| {
            let x = f64::from((bg >> shift) & 255) / 255.;
            if !self.format.is_srgb() {
                x
            } else if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        let clear = Color {
            r: channel(16),
            g: channel(8),
            b: channel(0),
            a: 1.,
        };
        let mode = Paint::Labels(lines, Some(clear));
        let header = [cols, rows, bg, self.format.is_srgb() as u32];
        // Line positions and decorations are draw parameters. Moving a tab
        // or repainting a pane need not rebuild or upload unchanged text.
        if self.labels_match(cols, rows, words, bg) {
            let (_, group) = self.grid.as_ref().unwrap();
            paint(encoder, target, &self.display, group, mode);
            return;
        }
        self.full_snapshot.clear();
        self.full_snapshot.extend([header, [0, u32::MAX, 0, 0]]);
        self.full_snapshot.extend_from_slice(words);
        self.prepare();
        self.encode_frame(encoder, target, mode);
        self.labels_resident = true;
    }

    /// Draw chrome using the prepared label grid, without another upload.
    pub fn decorate(&self, encoder: &mut CommandEncoder, target: &Texture, items: &[Decoration]) {
        if items.is_empty() {
            return;
        }
        let (_, group) = self.grid.as_ref().unwrap();
        paint(
            encoder,
            target,
            &self.display,
            group,
            Paint::Decorations(items),
        );
    }

    /// Reuse the prepared label grid above pane bodies without a second upload.
    pub fn overlay_labels(&self, encoder: &mut CommandEncoder, target: &Texture, lines: &[u32]) {
        let (_, group) = self.grid.as_ref().unwrap();
        paint(
            encoder,
            target,
            &self.display,
            group,
            Paint::Labels(lines, None),
        );
    }

    fn update_grid(
        &mut self,
        encoder: &mut CommandEncoder,
        cached: bool,
        dense: bool,
        stats: &mut FrameStats,
    ) {
        let byte_size = std::mem::size_of_val(self.cells.as_slice()) as u64;
        let allocate = self
            .grid
            .as_ref()
            .is_none_or(|(buf, _)| buf.size() < byte_size);
        if allocate {
            let buf = self.device.create_buffer(&BufferDescriptor {
                label: Some("terminal grid"),
                size: byte_size.next_power_of_two(),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = bind(
                &self.device,
                self.display.get_bind_group_layout(0),
                &[&buf, &self.atlas, &self.colors],
            );
            self.scatter = None;
            self.grid = Some((buf, group));
        }
        let (buf, _) = self.grid.as_ref().unwrap();
        self.uploads.clear();
        if self.mode != Mode::Full {
            let header = self.screen.header(cached, self.format.is_srgb());
            let prev = &mut self.cells[..HEADER];
            let mut dirty = HEADER..HEADER;
            for (i, (old, new)) in prev.iter_mut().zip(header).enumerate() {
                if *old != new {
                    dirty.start = dirty.start.min(i);
                    dirty.end = i + 1;
                    *old = new;
                }
            }
            if !dirty.is_empty() {
                self.uploads.push(dirty);
            }
        }
        if std::mem::take(&mut self.grid_stale)
            || allocate
            || self.mode == Mode::Full
            || self.screen.reset
        {
            self.uploads.clear();
            self.uploads.push(0..self.cells.len());
        } else {
            self.uploads.extend(self.screen.writes());
            if dense && self.uploads.len() > 1 {
                // Avoid bridging an entire resident page between the header
                // and the current page when coalescing dense updates.
                let first = usize::from(
                    self.uploads[0].end <= HEADER && self.uploads[1].start > HEADER + 64,
                );
                let end = self.uploads.last().unwrap().end;
                self.uploads[first].end = end;
                self.uploads.truncate(first + 1);
            }
        }
        let records: usize = self.uploads.iter().map(|r| r.len()).sum();
        stats.grid_bytes = records * size_of::<Packed>();
        if self.uploads.len() > self.scatter_threshold && records <= MAX_PATCHES {
            let scatter = self
                .scatter
                .get_or_insert_with(|| Scatter::new(&self.device, buf));
            stats.grid_bytes =
                scatter.encode(&mut self.staging, encoder, &self.cells, &self.uploads);
            stats.grid_writes = 1;
        } else {
            for range in &self.uploads {
                self.staging.write(
                    encoder,
                    buf,
                    (range.start * size_of::<Packed>()) as u64,
                    bytemuck::cast_slice(&self.cells[range.clone()]),
                );
            }
            stats.grid_writes = self.uploads.len();
        }
    }
}

const MAX_PATCHES: usize = 8192;

/// Many tiny DMA copies have substantial command overhead. Pack those cells into
/// one host upload and scatter them in parallel on the GPU.
struct Scatter {
    pipeline: ComputePipeline,
    group: BindGroup,
    patches: Buffer,
    data: Vec<u32>,
}
impl Scatter {
    fn new(device: &Device, grid: &Buffer) -> Self {
        let patches = device.create_buffer(&BufferDescriptor {
            label: Some("sparse grid patches"),
            size: (4 + MAX_PATCHES * 12) as u64,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let pipeline = compute_pipeline(device, include_wgsl!("scatter.wgsl"));
        let group = bind(device, pipeline.get_bind_group_layout(0), &[&patches, grid]);
        Self {
            pipeline,
            group,
            patches,
            data: Vec::new(),
        }
    }
    fn encode(
        &mut self,
        staging: &mut Uploads,
        encoder: &mut CommandEncoder,
        cells: &[Packed],
        ranges: &[std::ops::Range<usize>],
    ) -> usize {
        self.data.clear();
        self.data.push(0);
        for range in ranges {
            for i in range.clone() {
                self.data.push(i as u32);
                self.data.extend_from_slice(&cells[i]);
            }
        }
        let count = ((self.data.len() - 1) / 3) as u32;
        self.data[0] = count;
        let bytes = bytemuck::cast_slice(&self.data);
        staging.write(encoder, &self.patches, 0, bytes);
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.dispatch_workgroups(count.div_ceil(64), 1, 1);
        bytes.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decoration {
    Fill(screen::Rect, u32),
    Tint(screen::Rect, u32),
    Wave(screen::Rect, u32),
    /// Bounds, RGB and cubic superellipse corner extent in pixels.
    Superellipse(screen::Rect, u32, u8),
    Panel {
        bounds: screen::Rect,
        source_y: u32,
    },
    Tab {
        bounds: screen::Rect,
        source_x: u32,
    },
}

#[derive(Clone, Copy)]
enum Paint<'a> {
    Full,
    Dirty(&'a [screen::Rect]),
    Pane(screen::Rect),
    Labels(&'a [u32], Option<Color>),
    Decorations(&'a [Decoration]),
}

fn paint(
    encoder: &mut CommandEncoder,
    target: &Texture,
    pipeline: &RenderPipeline,
    group: &BindGroup,
    mode: Paint,
) -> u64 {
    if matches!(mode, Paint::Dirty([])) {
        return 0;
    }
    let view = target.create_view(&Default::default());
    let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
        color_attachments: &[Some(RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: match mode {
                    Paint::Full => LoadOp::Clear(Color::BLACK),
                    Paint::Labels(_, Some(bg)) => LoadOp::Clear(bg),
                    _ => LoadOp::Load,
                },
                store: StoreOp::Store,
            },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    if let Paint::Decorations(items) = mode {
        let mut area = 0;
        for &item in items {
            // Triangle 1 is a solid RGB fill, triangle 2 shifts the label row.
            let (r, vertices, data) = match item {
                Decoration::Superellipse(r, rgb, radius) => {
                    // Keep the draw self-contained: triangle index carries the
                    // dimensions, instance index carries corner extent and colour.
                    debug_assert!(r.width < 4096 && r.height < 4096);
                    let first = 12 + 3 * (r.width | (r.height << 12));
                    (
                        r,
                        first..first + 3,
                        (rgb & 0xffffff) | (u32::from(radius.clamp(1, 31)) << 24),
                    )
                }
                Decoration::Wave(r, rgb) => {
                    (r, 3..6, (rgb & 0xffffff) | 0x4000000 | ((r.y & 3) << 27))
                }
                Decoration::Panel { bounds, source_y } => (
                    bounds,
                    9..12,
                    ((bounds.x % crate::CELL_WIDTH) << 17) | (65536 + bounds.y - source_y),
                ),
                Decoration::Tint(r, rgb) => (r, 3..6, (rgb & 0xffffff) | 0x2000000),
                Decoration::Fill(r, rgb) => (r, 3..6, rgb & 0xffffff),
                Decoration::Tab { bounds, source_x } => (bounds, 6..9, 65536 + bounds.x - source_x),
            };
            let w = r.width.min(target.width().saturating_sub(r.x));
            let h = r.height.min(target.height().saturating_sub(r.y));
            if w == 0 || h == 0 {
                continue;
            }
            pass.set_scissor_rect(r.x, r.y, w, h);
            if matches!(item, Decoration::Superellipse(..)) {
                pass.set_viewport(r.x as f32, r.y as f32, w as f32, h as f32, 0., 1.);
                pass.draw(vertices, data..data + 1);
                pass.set_viewport(
                    0.,
                    0.,
                    target.width() as f32,
                    target.height() as f32,
                    0.,
                    1.,
                );
            } else {
                pass.draw(vertices, data..data + 1);
            }
            area += u64::from(w) * u64::from(h);
        }
        area
    } else if let Paint::Labels(lines, _) = mode {
        // Pack only header rows. Skip the terminal bodies even for nested splits.
        for (row, &line) in lines.iter().enumerate() {
            let y = line * crate::CELL_HEIGHT;
            if y >= target.height() {
                break;
            }
            pass.set_scissor_rect(
                0,
                y,
                target.width(),
                crate::CELL_HEIGHT.min(target.height() - y),
            );
            let origin = (y - row as u32 * crate::CELL_HEIGHT) << 16;
            pass.draw(0..3, origin..origin + 1);
        }
        u64::from(target.width()) * u64::from(crate::CELL_HEIGHT) * lines.len() as u64
    } else if let Paint::Pane(r) = mode {
        pass.set_scissor_rect(r.x, r.y, r.width, r.height);
        // The shader subtracts the pane origin from framebuffer coordinates.
        let origin = r.x | (r.y << 16);
        pass.draw(0..3, origin..origin + 1);
        u64::from(r.width) * u64::from(r.height)
    } else if let Paint::Dirty(rects) = mode {
        let mut area = 0;
        for r in rects {
            let width = r.width.min(target.width().saturating_sub(r.x));
            let height = r.height.min(target.height().saturating_sub(r.y));
            if width == 0 || height == 0 {
                continue;
            }
            pass.set_scissor_rect(r.x, r.y, width, height);
            pass.draw(0..3, 0..1);
            area += u64::from(width) * u64::from(height);
        }
        area
    } else {
        pass.draw(0..3, 0..1);
        u64::from(target.width()) * u64::from(target.height())
    }
}

// A swapchain image has no guaranteed history. Assemble a complete image from
// the retained rows, wrapping at the ring seam, then copy any bottom padding.
fn present_rows(
    encoder: &mut CommandEncoder,
    cache: &Texture,
    target: &Texture,
    bounds: screen::Rect,
    top: u32,
    height: u32,
    row_height: u32,
) {
    let ring = height + row_height;
    let mut copy = |src, dst, h| {
        if h == 0 {
            return;
        }
        let mut from = cache.as_image_copy();
        from.origin.y = src;
        let mut to = target.as_image_copy();
        to.origin.x = bounds.x;
        to.origin.y = bounds.y + dst;
        encoder.copy_texture_to_texture(
            from,
            to,
            Extent3d {
                height: h,
                width: bounds.width,
                ..target.size()
            },
        );
    };
    let first = height.min(ring - top);
    copy(top, 0, first);
    copy(0, first, height - first);
    copy(ring, height, bounds.height - height);
}

fn pipeline(device: &Device) -> ComputePipeline {
    compute_pipeline(device, include_wgsl!("raster.wgsl"))
}
fn compute_pipeline(device: &Device, shader: ShaderModuleDescriptor) -> ComputePipeline {
    let raster = device.create_shader_module(shader);
    device.create_compute_pipeline(&ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &raster,
        entry_point: None,
        compilation_options: Default::default(),
        cache: None,
    })
}
fn upload<T: bytemuck::Pod>(device: &Device, data: &[T]) -> Buffer {
    device.create_buffer_init(&util::BufferInitDescriptor {
        label: None,
        contents: bytemuck::cast_slice(data),
        usage: BufferUsages::STORAGE,
    })
}
fn bind(device: &Device, layout: BindGroupLayout, buffers: &[&Buffer]) -> BindGroup {
    let entries: Vec<_> = buffers
        .iter()
        .enumerate()
        .map(|(i, b)| BindGroupEntry {
            binding: i as u32,
            resource: b.as_entire_binding(),
        })
        .collect();
    device.create_bind_group(&BindGroupDescriptor {
        label: None,
        layout: &layout,
        entries: &entries,
    })
}
struct GlyphInputs {
    jobs: Buffer,
    edges: Buffer,
    group: BindGroup,
}

impl GlyphInputs {
    fn new(
        device: &Device,
        compute: &ComputePipeline,
        atlas: &Buffer,
        slots: u64,
        bytes: u64,
    ) -> Self {
        let storage = |size| {
            device.create_buffer(&BufferDescriptor {
                label: Some("glyph inputs"),
                size,
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let jobs = storage(slots * 16);
        let edges = storage(
            bytes
                .next_power_of_two()
                .min(device.limits().max_storage_buffer_binding_size),
        );
        let group = bind(
            device,
            compute.get_bind_group_layout(0),
            &[&jobs, &edges, atlas],
        );
        Self { jobs, edges, group }
    }
}

fn dispatch_glyphs(
    encoder: &mut CommandEncoder,
    compute: &ComputePipeline,
    dispatch: [u32; 2],
    group: &BindGroup,
    count: u32,
) {
    let mut pass = encoder.begin_compute_pass(&Default::default());
    pass.set_pipeline(compute);
    pass.set_bind_group(0, group, &[]);
    pass.dispatch_workgroups(dispatch[0], dispatch[1], count);
}

fn rasterize(
    device: &Device,
    encoder: &mut CommandEncoder,
    compute: &ComputePipeline,
    dispatch: [u32; 2],
    fonts: &Fonts,
    atlas: &Buffer,
) {
    if !fonts.jobs.is_empty() {
        let group = bind(
            device,
            compute.get_bind_group_layout(0),
            &[
                &upload(device, &fonts.jobs),
                &upload(device, &fonts.edges),
                atlas,
            ],
        );
        dispatch_glyphs(encoder, compute, dispatch, &group, fonts.jobs.len() as u32);
    }
}

#[test]
#[ignore = "requires Vulkan, fontconfig and CJK fonts"]
fn raster_and_reuse() {
    let adapter =
        crate::block_on(Instance::default().request_adapter(&Default::default())).unwrap();
    let (device, queue) = crate::block_on(adapter.request_device(&Default::default())).unwrap();
    let mut fonts = Fonts::new();
    assert_eq!(fonts.glyph('A'), 1);
    assert_eq!(fonts.glyph('中'), 2);
    assert_ne!(fonts.glyph('�'), 2);
    for c in "09Wg@█测试输入法體鬱龍漢字渲染終端".chars() {
        fonts.glyph(c);
    }
    // 140 crossing edges hit the shared-list overflow path. Boundaries lie
    // exactly on sample centres to test the half-open winding rule.
    let start = fonts.edges.len() as u32;
    for _ in 0..70 {
        fonts.edges.extend([
            [1.125, 0.125, 1.125, 21.875],
            [18.875, 21.875, 18.875, 0.125],
        ]);
    }
    let slot = fonts.jobs.len() as u32 + 1;
    fonts.jobs.push([slot, start, fonts.edges.len() as u32, 0]);
    let size = 440 * 4 * u64::from(slot + 1);
    let buffer = |usage, size| {
        device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    let atlas = buffer(
        BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        size,
    );
    let read = buffer(BufferUsages::MAP_READ | BufferUsages::COPY_DST, 2 * size);
    let mut encoder = device.create_command_encoder(&Default::default());
    rasterize(
        &device,
        &mut encoder,
        &pipeline(&device),
        [1, 22],
        &fonts,
        &atlas,
    );
    encoder.copy_buffer_to_buffer(&atlas, 0, &read, 0, size);
    encoder.clear_buffer(&atlas, 0, None);
    let naive = compute_pipeline(&device, include_wgsl!("../tests/fixtures/naive.wgsl"));
    rasterize(&device, &mut encoder, &naive, [3, 3], &fonts, &atlas);
    encoder.copy_buffer_to_buffer(&atlas, 0, &read, size, size);
    queue.submit([encoder.finish()]);
    read.slice(..)
        .map_async(MapMode::Read, |result| result.unwrap());
    device.poll(PollType::wait_indefinitely()).unwrap();
    let bytes = read.slice(..).get_mapped_range();
    let reference = bytemuck::cast_slice::<_, f32>(&bytes[size as usize..]);
    let pixels: Vec<f32> = bytes[..size as usize / 4]
        .iter()
        .map(|&v| f32::from(v) / 16.)
        .collect();
    for (i, (actual, expected)) in pixels.iter().zip(reference).enumerate() {
        assert_eq!(
            actual,
            expected,
            "glyph {}, pixel {},{}",
            i / 440,
            i % 20,
            i % 440 / 20
        );
    }
    assert_eq!(pixels[slot as usize * 440 + 5], 1.);
    assert!(pixels[..440].iter().all(|&v| v == 0.));
    for glyph in pixels[440..1320].chunks(440) {
        assert!(glyph.iter().any(|&a| a > 0.5));
        assert!(glyph.iter().any(|&a| a > 0. && a < 1.));
    }
    assert!(
        pixels[880..1320]
            .chunks(20)
            .any(|row| row[10..].iter().any(|&a| a > 0.5))
    );
    fonts.begin(&[], 0);
    assert_eq!(fonts.glyph('中'), 2);
    assert!(fonts.jobs.is_empty());
}
