use rayon::prelude::*;
use std::{collections::HashMap, collections::HashSet, process::Command, sync::OnceLock};
use ttf_parser::{Face, OutlineBuilder};

pub const SLOTS: usize = 4096;
type Faces = Vec<(Vec<u8>, u32)>;
pub struct Fonts {
    faces: &'static [Face<'static>],
    cache: HashMap<char, u32>,
    ascii: [u32; 128],
    pub jobs: Vec<[u32; 4]>,
    pub edges: Vec<[f32; 4]>,
}

impl Fonts {
    pub fn new() -> Self {
        // Pane renderers share immutable font files, but own separate GPU atlases.
        static FACES: std::sync::OnceLock<Faces> = std::sync::OnceLock::new();
        let faces = FACES.get_or_init(|| {
            let mut faces = Vec::new();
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
                let idx = idx.parse().unwrap_or(0);
                if let Ok(bytes) = std::fs::read(path)
                    && Face::parse(&bytes, idx).is_ok()
                {
                    faces.push((bytes, idx))
                }
            }
            assert!(!faces.is_empty(), "Install fontconfig and a monospace font");
            faces
        });
        static PARSED: OnceLock<Vec<Face<'static>>> = OnceLock::new();
        let faces = PARSED.get_or_init(|| {
            faces
                .iter()
                .map(|(bytes, index)| Face::parse(bytes, *index).unwrap())
                .collect()
        });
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

    fn outline(faces: &[Face<'_>], c: char, edges: &mut Vec<[f32; 4]>) {
        for face in faces {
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
