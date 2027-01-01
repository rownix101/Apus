use rayon::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    os::unix::fs::MetadataExt,
    sync::{Arc, OnceLock},
};
use ttf_parser::{Face, OutlineBuilder};

pub const SLOTS: usize = 8192;
// Retain scratch space for ordinary frames, not a whole screen of new CJK glyphs.
pub const EDGE_CACHE_BYTES: usize = 512 * 1024;

const BOLD: u32 = 1 << 30;
const FIRST_SEQUENCE: u32 = 0x110000;

pub fn key(cell: &[u32; 4]) -> u32 {
    cell[0] | if cell[3] & 4 != 0 { BOLD } else { 0 }
}

// Stable across renderers, navigation snapshots and atlas resets. Cap memory
// even when an application streams unique combinations indefinitely.
#[derive(Default)]
struct Sequences {
    ids: HashMap<Arc<str>, u32>,
    texts: Vec<Arc<str>>,
}
static SEQUENCES: OnceLock<std::sync::RwLock<Sequences>> = OnceLock::new();
pub fn sequence(text: &str) -> u32 {
    let mut table = SEQUENCES.get_or_init(Default::default).write().unwrap();
    if let Some(&id) = table.ids.get(text) {
        return id;
    }
    if table.texts.len() >= 16384 {
        return text.chars().next().unwrap() as u32;
    }
    let id = FIRST_SEQUENCE + table.texts.len() as u32;
    let text: Arc<str> = text.into();
    table.texts.push(text.clone());
    table.ids.insert(text, id);
    id
}
pub fn resolve(code: u32) -> (char, Option<Arc<str>>) {
    let code = code & !BOLD;
    if code < FIRST_SEQUENCE {
        return (char::from_u32(code).unwrap_or('�'), None);
    }
    let text = SEQUENCES.get().and_then(|t| {
        t.read()
            .unwrap()
            .texts
            .get((code - FIRST_SEQUENCE) as usize)
            .cloned()
    });
    (
        text.as_ref().and_then(|s| s.chars().next()).unwrap_or('�'),
        text,
    )
}
fn shape(face: &Face<'_>, text: &str) -> rustybuzz::GlyphBuffer {
    let mut input = rustybuzz::UnicodeBuffer::new();
    input.push_str(text);
    input.guess_segment_properties();
    rustybuzz::shape(&rustybuzz::Face::from_face(face.clone()), &[], input)
}

fn color_strike<'a>(
    faces: &'a [FontSource],
    text: &str,
) -> Option<ttf_parser::RasterGlyphImage<'a>> {
    faces
        .iter()
        .filter(|s| !s.bold)
        .filter_map(FontSource::face)
        .find_map(|face| {
            face.tables().cbdt?;
            let buf = shape(face, text);
            let [info] = buf.glyph_infos() else {
                return None;
            };
            if info.glyph_id == 0 {
                return None;
            }
            face.glyph_raster_image(ttf_parser::GlyphId(info.glyph_id as u16), 128)
        })
}

fn shaped_outline<'a>(
    faces: impl Iterator<Item = &'a Face<'a>>,
    text: &str,
    edges: &mut Vec<[f32; 4]>,
) -> bool {
    let start = edges.len();
    for face in faces {
        let buf = shape(face, text);
        if buf.glyph_infos().iter().any(|i| i.glyph_id == 0) {
            continue;
        }
        let scale = 16. / face.units_per_em() as f32;
        let width = buf
            .glyph_positions()
            .iter()
            .map(|p| p.x_advance as f32)
            .sum::<f32>()
            * scale;
        let mut x = ((if width > 12. { 20. } else { 10. }) - width) * 0.5;
        for (info, pos) in buf.glyph_infos().iter().zip(buf.glyph_positions()) {
            let mut path = Path {
                scale,
                offset: x + pos.x_offset as f32 * scale,
                baseline: 17. - pos.y_offset as f32 * scale,
                last: [0.; 2],
                first: [0.; 2],
                lines: edges,
            };
            face.outline_glyph(ttf_parser::GlyphId(info.glyph_id as u16), &mut path);
            x += pos.x_advance as f32 * scale;
        }
        if edges.len() > start {
            return true;
        }
    }
    false
}

enum FontData {
    Mapped(memmap2::Mmap),
    Owned(Vec<u8>),
}

impl FontData {
    fn load(path: &str) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        // Only trust package-managed, root-owned system fonts. User fonts
        // may be edited in place, so always snapshot those into owned bytes.
        if std::path::Path::new(path).starts_with("/usr/share/fonts")
            && meta.is_file() && meta.uid() == 0 && meta.mode() & 0o022 == 0
            // SAFETY: system font files must be replaced by rename/unlink,
            // never rewritten or truncated in place while in use.
            && let Ok(map) = unsafe { memmap2::MmapOptions::new().map_copy_read_only(&file) }
        {
            return Some(Self::Mapped(map));
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        Some(Self::Owned(bytes))
    }

    fn bytes(&self) -> &[u8] {
        match self {
            Self::Mapped(map) => map,
            Self::Owned(bytes) => bytes,
        }
    }
}

#[derive(Default)]
struct FontFile {
    bytes: OnceLock<Option<FontData>>,
}

self_cell::self_cell! {
    struct ParsedFace {
        owner: Arc<FontFile>,
        #[covariant]
        dependent: Face,
    }
}

struct FontSource {
    bold: bool,
    path: String,
    file: Arc<FontFile>,
    index: u32,
    parsed: OnceLock<Option<ParsedFace>>,
}

impl FontSource {
    fn face(&self) -> Option<&Face<'_>> {
        self.parsed
            .get_or_init(|| {
                ParsedFace::try_new(self.file.clone(), |file| {
                    let bytes = file.bytes.get_or_init(|| FontData::load(&self.path));
                    Face::parse(bytes.as_ref().ok_or(())?.bytes(), self.index).map_err(|_| ())
                })
                .ok()
            })
            .as_ref()
            .map(ParsedFace::borrow_dependent)
    }
}

struct ColorGlyph {
    pixels: Vec<u32>,
    wide: bool,
}

pub struct Fonts {
    faces: Arc<[FontSource]>,
    cache: HashMap<u32, u32>,
    // Direct-mapped front cache for hot Unicode scalars. Slot 0 is valid for NUL.
    recent: [(u32, u32); 512],
    // Slot-to-pixel offsets followed by tightly packed RGBA tiles. Empty until used.
    pub colors: Vec<u32>,
    pub cell: crate::CellSize,
    pub new_colors: usize,
    pub color_start: usize,
    pub color_slots: std::ops::Range<usize>,
    pub jobs: Vec<[u32; 4]>,
    pub edges: Vec<[f32; 4]>,
    pub edge_limit: usize,
}

/// Overlap font discovery with window and Vulkan initialization. The first
/// renderer shares the cache lock and finishes discovery itself if needed.
pub fn prewarm_fonts() {
    let _ = std::thread::Builder::new()
        .name("apus-fonts".into())
        .spawn(|| {
            Fonts::sources();
        });
}

impl Fonts {
    fn sources() -> Arc<[FontSource]> {
        // Keep the previous family alive until all renderers have switched.
        type Cache = Option<(String, Arc<[FontSource]>)>;
        static FACES: std::sync::Mutex<Cache> = std::sync::Mutex::new(None);
        let mut cache = FACES.lock().unwrap();
        let family = &crate::config::active().font;
        if let Some((name, faces)) = &*cache
            && name == family
        {
            return faces.clone();
        }
        let mut faces = Vec::new();
        let mut files = HashMap::<String, Arc<FontFile>>::new();

        let bold = format!("{family}:bold");
        for (pattern, is_bold) in [
            (bold.as_str(), true),
            ("monospace:lang=zh-cn:charset=4e2d:weight=bold", true),
            (family.as_str(), false),
            ("monospace:lang=zh-cn:charset=4e2d", false),
            ("sans:charset=2500", false),
            ("emoji:charset=1f600", false),
            ("sans:charset=1f600", false),
            ("sans:charset=1f5a5", false),
            ("sans:charset=1d400", false),
        ] {
            let Ok(name) = crate::fontconfig::query(pattern, c"%{index} %{file}") else {
                continue;
            };
            let Some((idx, path)) = name.split_once(' ') else {
                continue;
            };
            faces.push(FontSource {
                bold: is_bold,
                path: path.to_owned(),
                file: files.entry(path.to_owned()).or_default().clone(),
                index: idx.parse().unwrap_or(0),
                parsed: OnceLock::new(),
            });
        }
        let faces: Arc<[FontSource]> = faces.into();
        *cache = Some((family.clone(), faces.clone()));
        faces
    }

    pub fn new() -> Self {
        let faces = Self::sources();
        assert!(
            faces.iter().any(|source| source.face().is_some()),
            "{}",
            crate::config::messages().fonts
        );
        Self {
            faces,
            cache: HashMap::new(),
            recent: [(0, 0); 512],
            colors: vec![],
            cell: Default::default(),
            new_colors: 0,
            color_start: 0,
            color_slots: 0..0,
            jobs: vec![],
            edges: vec![],
            edge_limit: usize::MAX,
        }
    }
    pub fn free_slots(&self) -> usize {
        SLOTS - 1 - self.cache.len()
    }

    // Only invalidate existing IDs if the current grid could actually free a slot.
    // Bound scratch space even when the input contains far more glyphs than fit.
    fn needs_rebuild(&self, cells: &[[u32; 4]]) -> bool {
        let mut unused = self.cache.len();
        let free = SLOTS - 1 - unused;
        let mut used = [false; SLOTS];
        let mut missing = HashSet::new();
        for cell in cells {
            let c = key(cell);
            match self.lookup(c) {
                Some(0) => {}
                Some(id) => {
                    if !std::mem::replace(&mut used[id as usize], true) {
                        unused -= 1;
                        if unused == 0 {
                            return false;
                        }
                    }
                }
                None if missing.len() <= free => {
                    missing.insert(c);
                }
                None => {}
            }
        }
        missing.len() > free
    }

    pub fn begin(&mut self, cells: &[[u32; 4]], updates: usize) -> bool {
        let reset = !self.cache.is_empty()
            && updates >= SLOTS - self.cache.len()
            && self.needs_rebuild(cells);
        if reset {
            self.colors.clear();
            self.cache.clear();
            self.recent.fill((0, 0));
        }
        self.color_start = self.colors.len();
        self.color_slots = 0..0;
        self.new_colors = 0;
        self.jobs.clear();
        self.edges.clear();
        if self.edges.capacity() * size_of::<[f32; 4]>() > EDGE_CACHE_BYTES {
            self.edges = Vec::new();
        }
        reset
    }
    fn lookup(&self, c: u32) -> Option<u32> {
        let (key, id) = self.recent[c as usize % self.recent.len()];
        if key == c {
            return Some(id);
        }
        self.lookup_atlas(c)
    }

    fn lookup_atlas(&self, c: u32) -> Option<u32> {
        if matches!(c & !BOLD, 32 | 0 | 9) {
            return Some(0);
        }
        self.cache.get(&c).copied()
    }

    #[inline]
    pub fn glyph(&mut self, c: char) -> u32 {
        self.glyph_slot(c as u32)
    }

    #[inline]
    pub fn glyph_slot(&mut self, code: u32) -> u32 {
        let index = code as usize % self.recent.len();
        let (key, id) = self.recent[index];
        if key == code {
            return id;
        }
        let Some(id) = self.lookup_atlas(code) else {
            return self.insert(code);
        };
        self.recent[index] = (code, id);
        id
    }
    fn insert(&mut self, c: u32) -> u32 {
        let id = self.cache.len() as u32 + 1;
        if id >= SLOTS as u32 {
            return 0;
        }
        let start = self.edges.len();
        let color = Self::prepare(&self.faces, self.cell, c, &mut self.edges);
        self.commit(c, start, color)
    }

    fn prepare(
        faces: &[FontSource],
        cell: crate::CellSize,
        code: u32,
        edges: &mut Vec<[f32; 4]>,
    ) -> Option<ColorGlyph> {
        let (c, sequence) = resolve(code);
        let text = sequence.as_deref();
        let wide = unicode_width::UnicodeWidthChar::width(c) == Some(2);
        let bitmap = matches!(c as u32, 0x2300..=0x2bff | 0x1f000..=0x1faff)
            && !text.is_some_and(|s| s.contains('\u{fe0e}'));
        let base = || {
            faces
                .iter()
                .filter(|s| !s.bold)
                .filter_map(FontSource::face)
                .find_map(|face| face.glyph_raster_image(face.glyph_index(c)?, 128))
        };
        let decode = |strike, wide| {
            let width = cell.width() * if wide { 2 } else { 1 };
            crate::emoji::decode(strike, width, cell.height())
                .map(|pixels| ColorGlyph { pixels, wide })
        };
        // Prefer a complete sequence, then the base of an incomplete ZWJ.
        let strike = text
            .filter(|s| !s.contains('\u{fe0e}'))
            .and_then(|text| color_strike(faces, text));
        if let Some(strike) = strike {
            if let Some(color) = decode(
                strike,
                wide || text.is_some_and(|s| unicode_width::UnicodeWidthStr::width(s) >= 2),
            ) {
                return Some(color);
            }
        } else if wide
            && bitmap
            && let Some(color) = base().and_then(|s| decode(s, true))
        {
            return Some(color);
        }
        let start = edges.len();
        Self::outline(faces, code, c, text, edges);
        // Narrow symbols retain their text presentation when an outline exists.
        if !wide && bitmap && strike.is_none() && edges.len() == start {
            return base().and_then(|s| decode(s, false));
        }
        None
    }

    fn outline(
        faces: &[FontSource],
        code: u32,
        c: char,
        sequence: Option<&str>,
        edges: &mut Vec<[f32; 4]>,
    ) {
        let bold = code & BOLD != 0;
        let mut sources = faces
            .iter()
            .filter(|s| bold || !s.bold)
            .filter_map(FontSource::face);
        if let Some(text) = sequence
            && shaped_outline(sources.clone(), text, edges)
        {
            return;
        }
        for face in &mut sources {
            let Some(g) = face.glyph_index(c) else {
                continue;
            };
            let scale = 16. / face.units_per_em() as f32;
            let width = face.glyph_hor_advance(g).unwrap_or_default() as f32 * scale;
            let offset = ((if width > 12. { 20. } else { 10. }) - width) * 0.5;
            let mut path = Path {
                baseline: 17.,
                scale,
                offset,
                last: [0.; 2],
                first: [0.; 2],
                lines: edges,
            };
            if face.outline_glyph(g, &mut path).is_some() {
                break;
            }
        }
    }

    // Only probe a short prefix on hot ASCII frames. A missed batch still
    // goes through the ordinary on-demand path.
    pub fn preload<'a>(&mut self, cells: impl Iterator<Item = &'a [u32; 4]> + Clone) {
        let chars = cells.map(key);
        if !chars
            .clone()
            .take(32)
            .any(|c| c >= 128 && self.lookup(c).is_none())
        {
            return;
        }
        let mut seen = HashSet::new();
        let pending: Vec<_> = chars
            .filter(|&c| self.lookup(c).is_none() && seen.insert(c))
            .take(self.free_slots())
            .collect();
        if pending.len() < 64
            && pending
                .iter()
                .filter(|&&code| matches!(code & !BOLD, 0x1f000..=0x1faff | FIRST_SEQUENCE..))
                .take(4)
                .count()
                < 4
        {
            return;
        }
        static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
        let Some(pool) = POOL.get_or_init(|| {
            let n = std::thread::available_parallelism().ok()?.get().min(8);
            if n < 2 {
                return None;
            }
            rayon::ThreadPoolBuilder::new().num_threads(n).build().ok()
        }) else {
            return;
        };
        let faces = self.faces.clone();
        let cell = self.cell;
        // Indexed collection preserves first-use order for slot assignment.
        for pending in pending.chunks(256) {
            let prepared: Vec<_> = pool.install(|| {
                pending
                    .par_iter()
                    .map(|&c| {
                        let mut lines = Vec::new();
                        let color = Self::prepare(&faces, cell, c, &mut lines);
                        (lines, color)
                    })
                    .collect()
            });
            for (&c, (lines, color)) in pending.iter().zip(prepared) {
                if self.lookup(c).is_some() || self.cache.len() >= SLOTS - 1 {
                    continue;
                }
                let start = self.edges.len();
                self.edges.extend(lines);
                self.commit(c, start, color);
            }
        }
    }

    fn commit(&mut self, code: u32, start: usize, color: Option<ColorGlyph>) -> u32 {
        let id = self.cache.len() as u32 + 1;
        if let Some(ColorGlyph { pixels, wide }) = color {
            if self.new_colors == 0 {
                self.color_slots.start = id as usize;
            }
            self.color_slots.end = id as usize + 1;
            self.new_colors += 1;
            self.edges.truncate(start);
            if self.colors.is_empty() {
                self.colors.resize(SLOTS, 0);
            }
            self.colors[id as usize] = self.colors.len() as u32 | if wide { 0 } else { 1 << 31 };
            self.colors.extend(pixels);
        } else if self.edges.len() > self.edge_limit {
            // A screen full of complex combining marks may exceed the storage
            // binding limit before the atlas runs out of slots.
            self.edges.truncate(start);
            return 0;
        } else if self.edges.len() == start && code != '�' as u32 {
            return self.glyph('�');
        } else if self.edges.len() == start {
            return 0;
        } else {
            self.jobs
                .push([id, start as u32, self.edges.len() as u32, 0]);
        }
        self.cache.insert(code, id);
        self.recent[code as usize % self.recent.len()] = (code, id);
        id
    }
}

struct Path<'a> {
    baseline: f32,
    scale: f32,
    offset: f32,
    last: [f32; 2],
    first: [f32; 2],
    lines: &'a mut Vec<[f32; 4]>,
}
impl OutlineBuilder for Path<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.first = [x, y];
        self.last = self.first
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let [a, b] = self.last;
        let s = self.scale;
        if b != y {
            self.lines.push([
                a * s + self.offset,
                self.baseline - b * s,
                x * s + self.offset,
                self.baseline - y * s,
            ])
        }
        self.last = [x, y];
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        let [u, v] = self.last;
        for i in 1..=5 {
            let t = i as f32 / 5.;
            let k = 1. - t;
            self.line_to(
                k * k * u + 2. * t * k * a + t * t * x,
                k * k * v + 2. * t * k * b + t * t * y,
            )
        }
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        let [u, v] = self.last;
        for i in 1..=8 {
            let t = i as f32 / 8.;
            let k = 1. - t;
            let mix = |p, q, r, z| {
                k * k * k * p + 3. * k * k * t * q + 3. * k * t * t * r + t * t * t * z
            };
            self.line_to(mix(u, a, c, x), mix(v, b, d, y))
        }
    }
    fn close(&mut self) {
        self.line_to(self.first[0], self.first[1])
    }
}

#[test]
fn recent_slots_handle_collisions_and_atlas_reset() {
    let mut fonts = Fonts {
        faces: Arc::default(),
        cache: HashMap::from([
            ('A' as u32, 1),
            ('一' as u32, 2),
            ('倀' as u32, 3),
            ('�' as u32, 4),
        ]),
        recent: [(0, 0); 512],
        colors: vec![],
        cell: Default::default(),
        new_colors: 0,
        color_start: 0,
        color_slots: 0..0,
        jobs: vec![],
        edges: vec![],
        edge_limit: usize::MAX,
    };
    for _ in 0..2 {
        assert_eq!(fonts.glyph('一'), 2);
        assert_eq!(fonts.glyph('倀'), 3);
        assert_eq!(fonts.glyph('\0'), 0);
        assert_eq!(fonts.glyph_slot(u32::MAX), 4);
        assert_eq!(fonts.glyph('A'), 1);
    }
    let cells: Vec<_> = (0x6000..0x6000 + SLOTS as u32)
        .map(|c| [c, 0, 0, 0])
        .collect();
    assert!(fonts.begin(&cells, cells.len()));
    assert_eq!(fonts.lookup('A' as u32), None);
    assert_eq!(fonts.lookup('�' as u32), None);
    fonts.cache.insert('A' as u32, 7);
    assert_eq!(fonts.glyph('A'), 7);
}

#[test]
fn saturated_atlas_only_rebuilds_when_a_slot_can_be_reclaimed() {
    let mut fonts = Fonts {
        faces: Arc::default(),
        cache: (1..SLOTS as u32).map(|id| (0x4e00 + id, id)).collect(),
        recent: [(0, 0); 512],
        colors: vec![],
        cell: Default::default(),
        new_colors: 0,
        color_start: 0,
        color_slots: 0..0,
        jobs: vec![],
        edges: vec![],
        edge_limit: usize::MAX,
    };
    let mut cells: Vec<_> = (0..SLOTS as u32).map(|i| [0x4e00 + i, 0, 0, 0]).collect();
    for updates in [1, cells.len(), 0] {
        assert!(!fonts.begin(&cells, updates));
        assert_eq!(fonts.glyph('一'), 0);
        assert_eq!(fonts.glyph('丁'), 1);
    }
    cells.pop();
    assert!(fonts.begin(&cells, 1));
    assert_eq!(fonts.lookup('丁' as u32), None);
}

#[test]
#[ignore = "requires fontconfig and CJK fonts"]
fn oversized_cjk_frame_recovers_without_rebuilding_on_every_edit() {
    let mut fonts = Fonts::new();
    let mut cells: Vec<_> = (0..SLOTS as u32 + 64)
        .map(|i| [0x4e00 + i, 0, 0, 0])
        .collect();
    fonts.begin(&cells, cells.len());
    fonts.preload(cells.iter());
    for cell in &cells {
        fonts.glyph_slot(cell[0]);
    }
    assert_eq!(fonts.jobs.len(), SLOTS - 1);
    for i in 0..16 {
        cells[i][1] += 1;
        assert!(!fonts.begin(&cells, 1));
        assert_ne!(fonts.glyph_slot(cells[i][0]), 0);
        assert_eq!(fonts.glyph_slot(cells.last().unwrap()[0]), 0);
        assert!(fonts.jobs.is_empty());
    }
    let tail = &cells[SLOTS..];
    assert!(fonts.begin(tail, tail.len()));
    for cell in tail {
        assert_ne!(fonts.glyph_slot(cell[0]), 0);
    }
}

#[test]
#[ignore = "requires fontconfig, a bold face and combining marks"]
fn real_bold_and_noncomposing_mark_have_distinct_outlines() {
    let mut fonts = Fonts::new();
    let normal = fonts.glyph('x');
    let regular = fonts.edges.clone();
    let bold = fonts.glyph_slot(BOLD | 'x' as u32);
    assert_ne!(normal, bold);
    assert_ne!(regular, &fonts.edges[regular.len()..]);
    let start = fonts.edges.len();
    let marked = fonts.glyph_slot(sequence("x\u{301}"));
    assert_ne!(normal, marked);
    assert!(fonts.edges.len() - start > regular.len());
}

#[test]
#[ignore = "requires fontconfig and Noto Color Emoji, run in release mode"]
fn emoji_cold_atlas() {
    let cells: Vec<_> = (0x1f600..=0x1f64f)
        .chain(["👩‍💻", "🏳️‍🌈", "👍🏽", "🇨🇳"].map(sequence))
        .map(|code| [code, 0, 0, 0])
        .collect();
    let mut reference = Fonts::new();
    for cell in &cells {
        reference.glyph_slot(cell[0]);
    }
    assert_eq!(reference.new_colors, cells.len());
    for batch in [&cells[..12], &cells[..]] {
        let mut times = Vec::new();
        for _ in 0..15 {
            let mut fonts = Fonts::new();
            let start = std::time::Instant::now();
            fonts.preload(batch.iter());
            for cell in batch {
                fonts.glyph_slot(cell[0]);
            }
            times.push(start.elapsed());
            if batch.len() == cells.len() {
                assert_eq!(fonts.colors, reference.colors);
                assert_eq!(fonts.cache, reference.cache);
            }
        }
        times.sort();
        eprintln!("{} cold emoji: {:?}", batch.len(), times[7]);
    }
}
