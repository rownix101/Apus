use crate::motion::Motion;
use crate::theme::Theme;
use crate::{CellSize, font::Fonts};
use alacritty_terminal::{
    Term,
    event::EventListener,
    grid::{Dimensions, Grid},
    term::{
        LineDamageBounds, TermDamage, TermMode,
        cell::{Cell, Flags},
    },
    vte::ansi::{Color, CursorShape, NamedColor, Rgb},
};
use alacritty_terminal::{index::Line, selection::SelectionRange};
use std::{ops::Range, time::Instant};
const PALETTE: [u32; 256] = {
    let axis = [0, 95, 135, 175, 215, 255];
    let mut palette = [0; 256];
    let mut n = 16;
    while n < 256 {
        palette[n] = match n {
            16..=231 => {
                let i = n - 16;
                axis[i / 36] << 16 | axis[i / 6 % 6] << 8 | axis[i % 6]
            }
            _ => (8 + (n as u32 - 232) * 10) * 0x010101,
        };
        n += 1;
    }
    palette
};

impl Theme {
    pub fn terminal_color(&self, index: usize) -> Rgb {
        let color = match u8::try_from(index) {
            Ok(n) => Color::Indexed(n),
            Err(_) if index == NamedColor::Background as usize => {
                Color::Named(NamedColor::Background)
            }
            Err(_) => Color::Named(NamedColor::Foreground),
        };
        let [_, r, g, b] = rgb(color, self).to_be_bytes();
        Rgb { r, g, b }
    }
}

#[inline]
fn rgb(c: Color, theme: &Theme) -> u32 {
    match c {
        Color::Spec(c) => u32::from_be_bytes([0, c.r, c.g, c.b]),
        Color::Indexed(n @ 0..=15) => theme.ansi[n as usize],
        Color::Indexed(n) => PALETTE[n as usize],
        Color::Named(n) => match n as usize {
            0..=15 => theme.ansi[n as usize],
            16..=255 => PALETTE[n as usize],
            257 => theme.bg,
            _ => theme.fg,
        },
    }
}

pub(crate) mod patch;

pub type Word = [u32; 4];
const META: usize = 2;

// CPU cells contain Unicode scalars or cluster IDs. Once mapped to a 13-bit atlas slot, both
// 24-bit colours and three remaining style flags fit in a single 8-byte GPU cell.
pub type Packed = [u32; 2];
pub const HEADER: usize = 4;
const _: () = assert!(crate::font::SLOTS <= 8192);

pub(crate) fn pack_header([size, [skip, x, y, layout]]: [Word; META]) -> [Packed; HEADER] {
    // Keep the animated cursor in its own word so a tick uploads only 8 bytes.
    [
        [size[0], size[1]],
        [size[2], size[3]],
        [skip, layout],
        [x, y],
    ]
}

#[inline]
fn pack(slot: u32, [_, fg, bg, flags]: Word) -> Packed {
    [
        fg | (slot << 24),
        bg | ((slot >> 8) << 24) | ((flags & 3) << 29) | ((flags & 8) << 28),
    ]
}

// Shape bounded clusters without changing the PTY grid or copied text.
fn display_char(cell: &Cell) -> u32 {
    let Some(marks) = cell.zerowidth().filter(|s| !s.is_empty()) else {
        return cell.c as u32;
    };
    // Sequence IDs survive atlas resets. Compare the complete input on a hit,
    // including selectors and joiners, before skipping NFC and interning.
    struct Entry {
        base: char,
        marks: Vec<char>,
        id: u32,
    }
    thread_local! {
        static RECENT: std::cell::RefCell<[Option<Entry>; 64]> =
            const { std::cell::RefCell::new([const { None }; 64]) };
    }
    let marks = &marks[..marks.len().min(32)];
    let index = (cell.c as usize ^ marks[marks.len() - 1] as usize ^ (marks.len() * 17)) % 64;
    RECENT.with_borrow_mut(|cache| {
        let slot = &mut cache[index];
        if let Some(entry) = slot
            && entry.base == cell.c
            && entry.marks == marks
        {
            return entry.id;
        }
        let id = normalized_id(cell.c, marks);
        let entry = slot.get_or_insert_with(|| Entry {
            base: cell.c,
            marks: Vec::new(),
            id,
        });
        entry.base = cell.c;
        entry.marks.clear();
        entry.marks.extend_from_slice(marks);
        entry.id = id;
        id
    })
}

fn normalized_id(base: char, marks: &[char]) -> u32 {
    use unicode_normalization::UnicodeNormalization;
    let mut chars = std::iter::once(base).chain(marks.iter().copied()).nfc();
    let first = chars.next().unwrap();
    let Some(next) = chars.next() else {
        return first as u32;
    };
    let mut text = String::from(first);
    text.push(next);
    text.extend(chars);
    crate::font::sequence(&text)
}

#[inline]
fn word(cell: &Cell, left: u32, theme: &Theme, selected: bool) -> Word {
    let flags = cell.flags;
    let (mut fg, mut bg) = if selected {
        (theme.bg, theme.accent)
    } else {
        (rgb(cell.fg, theme), rgb(cell.bg, theme))
    };
    if flags.is_empty() {
        return [display_char(cell), fg, bg, 0];
    }
    if !selected && flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg)
    }
    let spacer = flags.contains(Flags::WIDE_CHAR_SPACER);
    let bits = u32::from(spacer)
        | (u32::from(flags.intersects(Flags::ALL_UNDERLINES)) << 1)
        | (u32::from(flags.contains(Flags::BOLD)) << 2)
        | (u32::from(flags.contains(Flags::STRIKEOUT)) << 3);
    let c = if spacer {
        left
    } else if flags.contains(Flags::HIDDEN) {
        ' ' as u32
    } else {
        display_char(cell)
    };
    [c, fg, bg, bits]
}

#[derive(Default, Clone, Copy)]
struct View {
    cell: CellSize,
    selection: Option<SelectionRange>,
    cols: usize,
    rows: usize,
    offset: i32,
    skip: u32,
    cursor: Option<[f32; 2]>,
}

impl View {
    fn sample<T: EventListener>(
        term: &Term<T>,
        grid: &Grid<Cell>,
        motion: &mut Motion,
        now: Instant,
    ) -> Self {
        let (offset, skip) = motion.viewport(grid.display_offset(), grid.history_size(), now);
        let vi = term.mode().contains(TermMode::VI);
        let mut point = if vi {
            term.vi_mode_cursor.point
        } else {
            grid.cursor.point
        };
        // A delete at the left edge can temporarily leave an orphan spacer in
        // column zero. Align a wide cursor without subtracting past the margin.
        if grid[point].flags.contains(Flags::WIDE_CHAR_SPACER) {
            point.column.0 = point.column.0.saturating_sub(1);
        }
        let row = point.line.0 + offset;
        let rows = term.screen_lines();
        let visible = !motion.hide_cursor
            && (vi || term.mode().contains(TermMode::SHOW_CURSOR))
            && term.cursor_style().shape != CursorShape::Hidden
            && (0..rows as i32 + i32::from(skip != 0)).contains(&row);
        // A tween across wrapped emoji runs draws the cursor over earlier
        // glyphs. Track the actual insertion point while appending a cluster.
        if visible
            && !vi
            && term.mode().contains(TermMode::BRACKETED_PASTE)
            && !term.mode().contains(TermMode::ALT_SCREEN)
        {
            let previous = if point.column.0 >= 2 {
                Some(&grid[point.line][point.column - 2])
            } else if point.column.0 == 0 && point.line.0 > 0 {
                let row = &grid[point.line - 1i32][..];
                row.last()
                    .filter(|c| c.flags.contains(Flags::WRAPLINE))
                    .and_then(|_| row.get(row.len().saturating_sub(2)))
            } else {
                None
            };
            if previous.is_some_and(|cell| {
                cell.flags.contains(Flags::WIDE_CHAR)
                    && cell.zerowidth().is_some_and(|marks| !marks.is_empty())
            }) {
                motion.snap_cursor();
            }
        }
        let [x, y] = motion.cursor(
            visible.then_some((point.column.0 as i32, point.line.0)),
            now,
        );
        Self {
            cell: motion.cell,
            selection: term.selection.as_ref().and_then(|s| s.to_range(term)),
            cols: term.columns(),
            rows,
            offset,
            skip,
            cursor: visible.then_some([x, y + offset as f32 * motion.cell.height() as f32]),
        }
    }

    fn selected_columns(self, row: usize, cells: &[Cell]) -> Range<usize> {
        let Some(s) = self.selection else { return 0..0 };
        let line = Line(row as i32 - self.offset);
        if line < s.start.line || line > s.end.line {
            return 0..0;
        }
        let mut start = if line == s.start.line || s.is_block {
            s.start.column.0
        } else {
            0
        };
        let mut end = if line == s.end.line || s.is_block {
            s.end.column.0 + 1
        } else {
            self.cols
        };
        // Both cells share a glyph, including when only its spacer was selected.
        if start > 0 && cells[start].flags.contains(Flags::WIDE_CHAR_SPACER) {
            start -= 1;
        }
        if end < self.cols && cells[end - 1].flags.contains(Flags::WIDE_CHAR) {
            end += 1;
        }
        start..end
    }

    fn cursor_bits(self) -> [u32; 2] {
        self.cursor.map_or([u32::MAX, 0], |p| p.map(f32::to_bits))
    }

    fn visible_rows(self) -> usize {
        self.rows + usize::from(self.skip != 0)
    }
}

// Reference path also used to check the retained grid after arbitrary ANSI input.
pub fn snapshot<T: EventListener>(term: &Term<T>, motion: &mut Motion, now: Instant) -> Vec<Word> {
    let layout = term.shell_layout();
    let grid = layout.as_ref().unwrap_or_else(|| term.grid());
    let v = View::sample(term, grid, motion, now);
    let mut cells = Vec::with_capacity(META + v.cols * v.visible_rows());
    let [x, y] = v.cursor_bits();
    cells.push([v.cols as u32, v.rows as u32, motion.theme.bg, 0]);
    cells.push([v.skip, x, y, 0]);
    for row in 0..v.visible_rows() {
        let mut left = 0;
        let source = &grid[Line(row as i32 - v.offset)][..];
        let selected = v.selected_columns(row, source);
        for (col, cell) in source.iter().enumerate() {
            let data = word(cell, left, &motion.theme, selected.contains(&col));
            left = data[0];
            cells.push(data);
        }
    }
    if let Some(page) =
        motion.page_frame(v.cols, v.visible_rows(), now, |prev| prev == &cells[META..])
    {
        cells[1][3] = page.fade;
        cells.extend_from_slice(page.cells);
    }
    cells
}

pub(crate) fn glyph(fonts: &mut Fonts, mut data: Word) -> Packed {
    let slot = fonts.glyph_slot(crate::font::key(&data));
    // Blank tiles have no second half. Reserve that combination for missing
    // glyphs so atlas overflow never silently turns text into spaces.
    if slot == 0 {
        data[3] = (data[3] & !1) | u32::from(!matches!(data[0], 0 | 9 | 32));
    }
    pack(slot, data)
}

fn pack_cells(fonts: &mut Fonts, raw: &[Word], out: &mut [Packed]) {
    debug_assert_eq!(raw.len(), out.len());
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if raw.len() >= 32 && simd_available() {
        // SAFETY: runtime feature check above.
        return unsafe { pack_runs(fonts, raw, out) };
    }
    for (dst, &data) in out.iter_mut().zip(raw) {
        *dst = glyph(fonts, data);
    }
}

#[cfg(target_arch = "x86_64")]
fn simd_available() -> bool {
    std::is_x86_feature_detected!("avx2")
}

#[cfg(target_arch = "aarch64")]
fn simd_available() -> bool {
    std::arch::is_aarch64_feature_detected!("neon")
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn uniform_block(block: &[Word; 8], expected: &Word) -> bool {
    use std::arch::x86_64::*;
    // SAFETY: each pair of 16-byte words fits in this eight-word block.
    unsafe {
        let ptr = block.as_ptr().cast::<__m256i>();
        let first = _mm256_broadcastsi128_si256(_mm_loadu_si128(expected.as_ptr().cast()));
        let mut diff = _mm256_setzero_si256();
        for j in 0..4 {
            diff = _mm256_or_si256(
                diff,
                _mm256_xor_si256(first, _mm256_loadu_si256(ptr.add(j))),
            );
        }
        _mm256_testz_si256(diff, diff) != 0
    }
}

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
fn uniform_block(block: &[Word; 8], expected: &Word) -> bool {
    use std::arch::aarch64::*;
    // SAFETY: each Word contains exactly four u32 lanes.
    let first = unsafe { vld1q_u32(expected.as_ptr()) };
    let mut diff = vdupq_n_u32(0);
    for word in block {
        let next = unsafe { vld1q_u32(word.as_ptr()) };
        diff = vorrq_u32(diff, veorq_u32(first, next));
    }
    vmaxvq_u32(diff) == 0
}

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[cfg_attr(target_arch = "x86_64", target_feature(enable = "avx2"))]
#[cfg_attr(target_arch = "aarch64", target_feature(enable = "neon"))]
fn pack_runs(fonts: &mut Fonts, raw: &[Word], out: &mut [Packed]) {
    let (blocks, tail) = raw.as_chunks::<8>();
    let (dst, rest) = out.as_chunks_mut::<8>();
    let mut i = 0;
    while i < blocks.len() {
        let block = &blocks[i];
        if uniform_block(block, &block[0]) {
            let packed = glyph(fonts, block[0]);
            dst[i].fill(packed);
            i += 1;
            // Carry the packed value across full blocks of the same run.
            while i < blocks.len() && uniform_block(&blocks[i], &block[0]) {
                dst[i].fill(packed);
                i += 1;
            }
        } else {
            for (d, &w) in dst[i].iter_mut().zip(block) {
                *d = glyph(fonts, w);
            }
            i += 1;
        }
    }
    for (d, &w) in rest.iter_mut().zip(tail) {
        *d = glyph(fonts, w);
    }
}

pub fn prepare_full(fonts: &mut Fonts, raw: &[Word], cells: &mut Vec<Packed>) {
    fonts.begin(&raw[META..], raw.len() - META);
    cells.clear();
    cells.extend(pack_header([raw[0], raw[1]]));
    let source = &raw[META..];
    if source.len() >= 8 {
        fonts.preload(source.iter());
    }
    cells.resize(HEADER + source.len(), [0; 2]);
    pack_cells(fonts, source, &mut cells[HEADER..]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// The CPU character mirror, packed GPU grid and retained pixels use the same ring
/// of physical rows. One extra row covers both edges of a fractional scroll.
#[derive(Default)]
pub struct Screen {
    theme: Theme,
    view: View,
    reflowed: bool,
    head: usize,
    // GPU pages alternate between offsets 0 and one physical grid. The CPU
    // mirror always keeps the current page first.
    active: usize,
    row_ids: Vec<usize>,
    scratch: Vec<Word>,
    raw: Vec<Word>,
    fade: u32,
    bounds: Vec<LineDamageBounds>,
    // Dirty ranges in raw, without the two metadata words.
    spans: Vec<Range<usize>>,
    pub rects: Vec<Rect>,
    pub input_style: Option<[u32; 3]>,
    changed: usize,
    pub reset: bool,
}

impl Screen {
    pub fn invalidate(&mut self) {
        // A zero-sized view forces a full scan and resets the row ring while
        // preserving scratch allocations. Never reuse the old navigation page.
        self.view = View::default();
        self.active = 0;
        self.fade = 0;
    }

    pub fn capture<T: EventListener>(
        &mut self,
        term: &mut Term<T>,
        motion: &mut Motion,
        now: Instant,
    ) {
        self.bounds.clear();
        self.spans.clear();
        self.rects.clear();
        self.changed = 0;
        // Bash may deliver the line clear and the replacement in separate
        // PTY reads. Keep both cursor animation and damage at the last frame.
        if term.readline_repainting(now)
            && (self.view.cols, self.view.rows) == (term.columns(), term.screen_lines())
            && self.theme == motion.theme
        {
            self.reset = false;
            motion.active = true;
            return;
        }
        let old_head = self.head;
        let layout = term.shell_layout();
        let grid = layout.as_ref().unwrap_or_else(|| term.grid());
        let next = View::sample(term, grid, motion, now);
        let rows = next.rows;
        let cols = next.cols;
        let theme_changed = self.theme != motion.theme;
        self.reset = theme_changed || (cols, rows) != (self.view.cols, self.view.rows);
        if theme_changed {
            self.theme = motion.theme.clone();
        }
        // The next character inherits the SGR template, which may differ
        // from the blank cell underneath the caret.
        self.input_style = if next.cursor.is_some() || motion.typing(now) {
            let [_, fg, bg, flags] = word(&grid.cursor.template, 0, &motion.theme, false);
            matches!(flags, 0 | 4).then_some([fg, bg, flags])
        } else {
            None
        };
        self.collect_damage(term, next, layout.is_some() || self.reflowed);
        self.reflowed = layout.is_some();
        // Navigation can arrive while PTY output is still pending. Only reuse
        // the GPU page if the saved snapshot matches the last submitted grid.
        let resident = !self.reset
            && self.head == old_head
            && motion.pending_page().is_some_and(|p| self.matches(p, next));
        self.refresh_rows(layout.as_ref().unwrap_or_else(|| term.grid()), next);
        if !self.reset && (self.view.cursor != next.cursor || old_head != self.head) {
            self.cursor_damage(self.view, old_head);
            self.cursor_damage(next, self.head);
        }
        self.update_page(motion, now, next, old_head, resident);
        self.view = next;
    }

    fn collect_damage<T: EventListener>(&mut self, term: &mut Term<T>, next: View, reflow: bool) {
        let (rows, cols) = (next.rows, next.cols);
        let mut scan = reflow || self.reset || next.offset != self.view.offset;
        match term.damage_at(next.offset as usize) {
            TermDamage::Full => scan = true,
            TermDamage::Partial(lines) if !scan => self.bounds.extend(lines),
            _ => {}
        }
        term.reset_damage();
        // Changing a selection does not damage the terminal grid.
        if !scan && self.view.selection != next.selection {
            for range in [self.view.selection, next.selection].into_iter().flatten() {
                let first = (range.start.line.0 + next.offset).max(0);
                let last = (range.end.line.0 + next.offset).min(rows as i32 - 1);
                self.bounds
                    .extend((first..=last).map(|i| LineDamageBounds::new(i as usize, 0, cols - 1)));
            }
        }
        if scan {
            // Alacritty rotates whole rows on scroll, even when history is full.
            // An allocation address is only a rotation hint: compare every cell
            // below, so a stale/recycled address cannot suppress a change.
            let row_id = |i: usize| {
                term.grid()[Line(i as i32 - next.offset)][..]
                    .as_ptr()
                    .addr()
            };
            if self.reset {
                self.head = 0;
                self.raw.clear();
                self.raw.resize((rows + 1) * cols, [0; 4]);
                self.scratch.resize(cols, [0; 4]);
            } else {
                // Try the edges too: one wakeup can scroll more than half a page.
                for new in [rows / 2, 0, rows - 1] {
                    let id = row_id(new);
                    if let Some(old) = self.row_ids.iter().position(|&prev| prev == id) {
                        self.head = (self.head + old + rows + 1 - new) % (rows + 1);
                        break;
                    }
                }
            }
            self.row_ids.clear();
            self.row_ids.extend((0..rows).map(row_id));
            self.bounds
                .extend((0..rows).map(|i| LineDamageBounds::new(i, 0, cols - 1)));
        }
        // The damage iterator clips this row to the integer viewport.
        if next.skip != 0 {
            self.bounds.push(LineDamageBounds::new(rows, 0, cols - 1));
        }
    }

    fn refresh_rows(&mut self, grid: &Grid<Cell>, next: View) {
        let (rows, cols) = (next.rows, next.cols);
        for b in &self.bounds {
            let row = &grid[Line(b.line as i32 - next.offset)];
            let source = &row[..];
            let base = ((b.line + self.head) % (rows + 1)) * cols;
            // Overwriting either half of a double-width glyph can clear its neighbour.
            let mut start = b.left.saturating_sub(1).min(cols);
            // A combining mark may arrive one frame after a wide base character.
            if start < cols && source[start].flags.contains(Flags::WIDE_CHAR_SPACER) {
                start = start.saturating_sub(1);
            }
            // Wrapping on the last row below a restricted scroll region can
            // move the cursor to column zero on that same line. Its damage hint
            // then omits the suffix written just before wrapping.
            let end = if b.line + 1 == rows && b.left == 0 {
                cols
            } else {
                (b.right + 2).min(cols)
            };
            let mut left = if start > 0 {
                self.raw[base + start - 1][0]
            } else {
                0
            };
            let fresh = &mut self.scratch[start..end];
            let selected = next.selected_columns(b.line, source);
            // Reset leaves a uniform blank suffix. Resolve its colors once
            // unless selection may split it into differently colored runs.
            let stop = row.occupied_len().max(selected.end).clamp(start, end);
            if stop < end {
                fresh[stop - start..].fill(word(&source[stop], 0, &self.theme, false));
            }
            for (i, (cell, out)) in source[start..stop].iter().zip(fresh.iter_mut()).enumerate() {
                *out = word(cell, left, &self.theme, selected.contains(&(start + i)));
                left = out[0];
            }
            let old = &mut self.raw[base + start..base + end];
            if old != fresh {
                let mut first = start;
                let mut last = end;
                while old[first - start] == fresh[first - start] {
                    first += 1
                }
                while old[last - start - 1] == fresh[last - start - 1] {
                    last -= 1
                }
                old[first - start..last - start]
                    .copy_from_slice(&fresh[first - start..last - start]);
                self.changed += last - first;
                self.spans.push(base + first..base + last);
                let rect = Rect {
                    x: first as u32 * next.cell.width(),
                    y: (base / cols) as u32 * next.cell.height(),
                    width: (last - first) as u32 * next.cell.width(),
                    height: next.cell.height(),
                };
                if let Some(last) = self.rects.last_mut()
                    && last.x == rect.x
                    && last.width == rect.width
                    && last.y + last.height == rect.y
                {
                    last.height += rect.height;
                } else {
                    self.rects.push(rect);
                }
            }
        }
    }

    // Round outward to cover fractional edges. A moving cursor may straddle
    // the physical seam of the ring even though it is contiguous on screen.
    fn cursor_damage(&mut self, view: View, head: usize) {
        let Some([x, y]) = view.cursor else { return };
        let ring = (view.rows as u32 + 1) * view.cell.height();
        if y >= ring as f32 {
            return;
        }
        let top = (y as u32 + head as u32 * view.cell.height()) % ring;
        let height = (view.cell.height() + u32::from(y.fract() != 0.)).min(ring - y as u32);
        let rect = Rect {
            x: x as u32,
            y: top,
            width: 2 + u32::from(x.fract() != 0.),
            height: height.min(ring - top),
        };
        self.rects.push(rect);
        if rect.height < height {
            self.rects.push(Rect {
                y: 0,
                height: height - rect.height,
                ..rect
            });
        }
    }

    fn matches(&self, cells: &[Word], view: View) -> bool {
        let cols = view.cols;
        cells.len() == cols * view.visible_rows()
            && cells.chunks_exact(cols).enumerate().all(|(i, line)| {
                let start = (i + self.head) % (view.rows + 1) * cols;
                line == &self.raw[start..start + cols]
            })
    }

    fn update_page(
        &mut self,
        motion: &mut Motion,
        now: Instant,
        next: View,
        old_head: usize,
        resident: bool,
    ) {
        let (rows, cols) = (next.rows, next.cols);
        // A page fade changes every pixel, but its previous grid is immutable.
        let count = (rows + 1) * cols;
        let base = |i: usize| (i + self.head) % (rows + 1) * cols;
        let page = motion.page_frame(cols, next.visible_rows(), now, |prev| {
            self.matches(prev, next)
        });
        if let Some(page) = page {
            if page.first || old_head != self.head || self.raw.len() != 2 * count {
                self.raw.resize(count * 2, [0; 4]);
                for (i, line) in page.cells.chunks_exact(cols).enumerate() {
                    let dst = count + base(i);
                    self.raw[dst..dst + cols].copy_from_slice(line);
                }
                if page.first && resident {
                    // Keep the previous page exactly where it is. Only the new
                    // page needs slot resolution and a host upload.
                    self.active = count - self.active;
                    self.spans.clear();
                    self.spans.push(0..count);
                    self.changed = count;
                } else {
                    self.spans.push(count..2 * count);
                    self.changed += count;
                }
            }
            self.fade = page.fade;
        } else {
            self.fade = 0;
            self.raw.truncate(count);
        }
    }

    pub fn prepare(&mut self, fonts: &mut Fonts, cells: &mut Vec<Packed>) {
        // Atlas rollover invalidates all previous slot numbers, including clean rows.
        let updates = if self.reset {
            self.raw.len()
        } else {
            self.changed
        };
        self.reset |= fonts.begin(&self.raw, updates);
        if self.reset {
            self.active = 0;
            self.spans.clear();
            self.spans.push(0..self.raw.len());
        }
        let count = (self.view.rows + 1) * self.view.cols;
        cells.resize(HEADER + self.raw.len().max(self.active + count), [0; 2]);
        if self.reset || updates >= 8 {
            fonts.preload(
                self.spans
                    .iter()
                    .flat_map(|span| self.raw[span.clone()].iter()),
            );
        }
        for span in &mut self.spans {
            let source = &self.raw[span.clone()];
            if self.active != 0 {
                let start = if span.start < count {
                    span.start + count
                } else {
                    span.start - count
                };
                *span = start..start + source.len();
            }
            pack_cells(
                fonts,
                source,
                &mut cells[HEADER + span.start..HEADER + span.end],
            );
        }
    }

    pub fn header(&self, cached: bool, srgb: bool) -> [Packed; HEADER] {
        let [x, y] = self.view.cursor_bits();
        let skip = if cached { 0 } else { self.view.skip };
        let head = self.head as u32;
        pack_header([
            [
                self.view.cols as u32,
                self.view.rows as u32 + u32::from(cached),
                self.theme.bg,
                (self.active as u32) << 1 | u32::from(srgb),
            ],
            // Low 16 bits hold the ring head, then 14 bits of opacity and two layout flags.
            [
                skip,
                x,
                y,
                head | self.fade | (u32::from(cached) << 30) | (1 << 31),
            ],
        ])
    }

    /// A solid fill must cover exactly the visible cells, excluding the spare ring row.
    pub fn solid_background(&self, area: Rect) -> Option<u32> {
        let v = self.view;
        if v.cursor.is_some()
            || self.fading()
            || v.skip != 0
            || area.width != v.cols as u32 * v.cell.width()
            || area.height != self.height()
        {
            return None;
        }
        let start = self.head * v.cols;
        let end = start + v.rows * v.cols;
        let count = (v.rows + 1) * v.cols;
        let bg = self.raw[start][2];
        self.raw[start..end.min(count)]
            .iter()
            .chain(&self.raw[..end.saturating_sub(count)])
            .all(|&[ch, _, color, flags]| ch == 32 && color == bg && flags == 0)
            .then_some(bg)
    }

    pub fn dense(&self) -> bool {
        self.changed * 2 >= self.view.cols * self.view.rows
    }

    pub fn fading(&self) -> bool {
        self.fade != 0
    }

    pub fn top(&self) -> u32 {
        self.head as u32 * self.view.cell.height() + self.view.skip
    }
    pub fn height(&self) -> u32 {
        self.view.rows as u32 * self.view.cell.height()
    }

    /// Sort by physical row and merge adjacent writes, including across line ends.
    pub fn writes(&mut self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.spans.sort_unstable_by_key(|r| r.start);
        let mut spans = self.spans.iter().peekable();
        std::iter::from_fn(move || {
            let mut range = spans.next()?.clone();
            while spans.peek().is_some_and(|s| s.start <= range.end + 4) {
                range.end = spans.next().unwrap().end;
            }
            Some(HEADER + range.start..HEADER + range.end)
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[test]
fn uniform_block_checks_every_field() {
    if !simd_available() {
        return;
    }
    let mut block = [[65, 0x123456, 0xabcdef, 3]; 8];
    // SAFETY: runtime feature check above.
    unsafe {
        assert!(uniform_block(&block, &block[0]));
        for cell in 0..8 {
            for field in 0..4 {
                block[cell][field] ^= 1 << 31;
                assert!(!uniform_block(&block, &block[0]));
                block[cell][field] ^= 1 << 31;
            }
        }
    }
}

#[test]
#[ignore = "requires fontconfig and CJK fonts"]
fn batch_matches_scalar_in_first_use_order() {
    let mut raw = vec![[0x4e00, 0x123456, 0xabcdef, 3]; 32];
    raw.extend([[0x4e00, 0x123456, 0xabcdef, 2]; 16]);
    raw.extend([[0x4e00, 0x123456, 0xabcdee, 2]; 8]);
    // A change in any lane, including just the style, must break a run.
    for lane in 0..8 {
        let mut block = [[65, 1, 2, 0]; 8];
        block[lane][lane % 4] += 1;
        raw.extend(block);
    }
    for c in 0x4e00..0x4f40 {
        raw.extend([[c, 42, 0, 0], [c, 42, 0, 1]]);
    }
    raw.extend([[0x10ffff, 0, 0, 0], [0xfffd, 1, 0, 0], [32, 0, 0, 0]]);
    let mut serial = Fonts::new();
    let mut batch = Fonts::new();
    for _ in 0..2 {
        serial.begin(&raw, raw.len());
        batch.begin(&raw, raw.len());
        let expected: Vec<_> = raw.iter().map(|&w| glyph(&mut serial, w)).collect();
        batch.preload(raw.iter());
        let mut actual = vec![[0; 2]; raw.len()];
        pack_cells(&mut batch, &raw, &mut actual);
        assert_eq!(actual, expected);
        assert_eq!(batch.jobs, serial.jobs);
        assert_eq!(batch.edges, serial.edges);
    }
}
