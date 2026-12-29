use rayon::prelude::*;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    os::unix::fs::MetadataExt,
    process::Command,
    sync::{Arc, OnceLock},
};
use ttf_parser::{Face, OutlineBuilder};

pub const SLOTS: usize = 4096;
// Retain scratch space for ordinary frames, not a whole screen of new CJK glyphs.
pub const EDGE_CACHE_BYTES: usize = 512 * 1024;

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

struct FontSource {
    path: String,
    file: Arc<FontFile>,
    index: u32,
    parsed: OnceLock<Option<Face<'static>>>,
}

impl FontSource {
    fn face(&'static self) -> Option<&'static Face<'static>> {
        self.parsed
            .get_or_init(|| {
                let bytes = self.file.bytes.get_or_init(|| FontData::load(&self.path));
                Face::parse(bytes.as_ref()?.bytes(), self.index).ok()
            })
            .as_ref()
    }
}

pub struct Fonts {
    faces: &'static [FontSource],
    cache: HashMap<char, u32>,
    ascii: [u32; 128],
    pub jobs: Vec<[u32; 4]>,
    pub edges: Vec<[f32; 4]>,
}

impl Fonts {
    pub fn new() -> Self {
        // A TTC can supply multiple fallback faces. Read it once, on first use.
        static FACES: OnceLock<Vec<FontSource>> = OnceLock::new();
        let faces = FACES.get_or_init(|| {
            let mut faces = Vec::new();
            let mut files = HashMap::<String, Arc<FontFile>>::new();
            for pattern in [
                "monospace",
                "monospace:lang=zh-cn:charset=4e2d",
                "sans:charset=2500",
            ] {
                let Ok(out) = Command::new("fc-match")
                    .args(["-f", "%{index} %{file}", pattern])
                    .output()
                else {
                    continue;
                };
                let name = String::from_utf8_lossy(&out.stdout);
                let Some((idx, path)) = name.split_once(' ') else {
                    continue;
                };
                faces.push(FontSource {
                    path: path.to_owned(),
                    file: files.entry(path.to_owned()).or_default().clone(),
                    index: idx.parse().unwrap_or(0),
                    parsed: OnceLock::new(),
                });
            }
            faces
        });
        assert!(
            faces.iter().any(|source| source.face().is_some()),
            "Install fontconfig and a monospace font"
        );
        Self {
            faces,
            cache: HashMap::new(),
            ascii: [0; 128],
            jobs: vec![],
            edges: vec![],
        }
    }
    pub fn begin(&mut self, cells: &[[u32; 4]], updates: usize) -> bool {
        // Rebuild before assigning IDs if this frame would exhaust the atlas.
        let reset = self.cache.len() + updates >= SLOTS
            && self.cache.len()
                + cells
                    .iter()
                    .filter_map(|cell| char::from_u32(cell[0]))
                    .filter(|&c| self.lookup(c).is_none())
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                >= SLOTS;
        if reset {
            self.cache.clear();
            self.ascii.fill(0);
        }
        self.jobs.clear();
        self.edges.clear();
        if self.edges.capacity() * size_of::<[f32; 4]>() > EDGE_CACHE_BYTES {
            self.edges = Vec::new();
        }
        reset
    }
    #[inline]
    fn lookup(&self, c: char) -> Option<u32> {
        if matches!(c, ' ' | '\0' | '\t') {
            return Some(0);
        }
        if c.is_ascii() {
            let id = self.ascii[c as usize];
            return (id != 0).then_some(id);
        }
        self.cache.get(&c).copied()
    }
    #[inline]
    pub fn glyph(&mut self, c: char) -> u32 {
        self.lookup(c).unwrap_or_else(|| self.insert(c))
    }
    fn insert(&mut self, c: char) -> u32 {
        let id = self.cache.len() as u32 + 1;
        if id >= SLOTS as u32 {
            return 0;
        }
        let start = self.edges.len();
        Self::outline(self.faces, c, &mut self.edges);
        self.commit(c, start)
    }

    fn outline(faces: &'static [FontSource], c: char, edges: &mut Vec<[f32; 4]>) {
        for face in faces.iter().filter_map(FontSource::face) {
            let Some(g) = face.glyph_index(c) else {
                continue;
            };
            let scale = 16. / face.units_per_em() as f32;
            let width = face.glyph_hor_advance(g).unwrap_or_default() as f32 * scale;
            let offset = ((if width > 12. { 20. } else { 10. }) - width) * 0.5;
            let mut path = Path {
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
        let chars = cells.filter_map(|w| char::from_u32(w[0]));
        if !chars
            .clone()
            .take(32)
            .any(|c| !c.is_ascii() && self.lookup(c).is_none())
        {
            return;
        }
        let mut seen = HashSet::new();
        let pending: Vec<_> = chars
            .filter(|&c| self.lookup(c).is_none() && seen.insert(c))
            .take(SLOTS - 1 - self.cache.len())
            .collect();
        if pending.len() < 64 {
            return;
        }
        static POOL: OnceLock<Option<rayon::ThreadPool>> = OnceLock::new();
        let Some(pool) = POOL.get_or_init(|| {
            let n = std::thread::available_parallelism().ok()?.get().min(4);
            if n < 2 {
                return None;
            }
            rayon::ThreadPoolBuilder::new().num_threads(n).build().ok()
        }) else {
            return;
        };
        let faces = self.faces;
        // Indexed collection preserves first-use order for slot assignment.
        let outlines: Vec<_> = pool.install(|| {
            pending
                .par_iter()
                .map(|&c| {
                    let mut lines = Vec::new();
                    Self::outline(faces, c, &mut lines);
                    lines
                })
                .collect()
        });
        for (c, lines) in pending.into_iter().zip(outlines) {
            if self.lookup(c).is_some() || self.cache.len() >= SLOTS - 1 {
                continue;
            }
            let start = self.edges.len();
            self.edges.extend(lines);
            self.commit(c, start);
        }
    }

    fn commit(&mut self, c: char, start: usize) -> u32 {
        let id = self.cache.len() as u32 + 1;
        if self.edges.len() == start && c != '�' {
            return self.glyph('�');
        }
        if self.edges.len() == start {
            return 0;
        }
        self.jobs
            .push([id, start as u32, self.edges.len() as u32, 0]);
        self.cache.insert(c, id);
        if c.is_ascii() {
            self.ascii[c as usize] = id;
        }
        id
    }
}

struct Path<'a> {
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
                17. - b * s,
                x * s + self.offset,
                17. - y * s,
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
