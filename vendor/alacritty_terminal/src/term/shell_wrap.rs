//! Shell line editors wrap by component columns, even when the visible
//! grapheme only occupies two cells. Preserve their row coordinates.
use super::*;

impl<T> Term<T> {
    pub(super) fn shell_editing(&self) -> bool {
        self.config.shell_width != ShellWidth::Native
            && self.mode.contains(TermMode::BRACKETED_PASTE)
            && !self.mode.contains(TermMode::ALT_SCREEN)
    }

    pub(super) fn shell_column(&self) -> usize {
        let p = self.grid.cursor.point;
        let remaining = self
            .shell_inside
            .filter(|(pos, _)| *pos == p)
            .map_or(0, |(_, n)| n);
        let extra = self.grid[p.line][..p.column]
            .iter()
            .map(|cell| Self::shell_extra(self.config.shell_width, cell))
            .sum();
        p.column
            .0
            .saturating_add_signed(extra)
            .saturating_sub(remaining)
    }

    // CUU/CUD preserve the editor's column, not the compressed grid column.
    pub(super) fn shell_vertical(&mut self, line: Line) -> bool
    where
        T: EventListener,
    {
        if !self.shell_editing() {
            return false;
        }
        let col = self.shell_column();
        self.goto(line.0, 0);
        self.shell_move(col as isize)
    }

    // Fish sometimes repaints just the last member of a family before
    // wrapping. Overwrite that suffix instead of appending a separate glyph.
    pub(super) fn shell_overwrite_suffix(&mut self, c: char) {
        let Some((p, remaining)) = self.shell_inside.take() else {
            return;
        };
        if p != self.grid.cursor.point || p.column < 2 || remaining == 0 {
            return;
        }
        let cell = &mut self.grid[p.line][p.column - 2];
        let tail = cell.zerowidth().unwrap_or_default();
        let index = tail
            .windows(2)
            .enumerate()
            .rev()
            .filter(|(_, pair)| pair[0] == '\u{200d}' && pair[1].width() == Some(2))
            .nth(remaining.div_ceil(2) - 1);
        if let Some((i, pair)) = index {
            if pair[1] == c {
                cell.truncate_zerowidth(i + 1);
            }
        }
    }

    // The unused end of a compressed shell row is not part of the text.
    fn shell_pad(&mut self, line: Line, from: usize) {
        let last = self.last_column();
        for cell in &mut self.grid[line][Column(from)..] {
            *cell = Cell::default();
            cell.flags.insert(Flags::SHELL_PADDING);
        }
        self.grid[line][last].flags.insert(Flags::WRAPLINE);
        self.damage
            .damage_line(line.0 as usize, from.min(last.0), last.0);
    }

    // With one spare column fish emits an explicit CR/LF before a wide
    // character. Mark the compressed end too, so it can be reflowed.
    pub(super) fn shell_linefeed(&mut self) {
        let p = self.grid.cursor.point;
        if p.column != 0 || !self.shell_editing() || self.config.shell_width != ShellWidth::Fish {
            return;
        }
        let row = &self.grid[p.line][..];
        let Some(i) = row
            .iter()
            .rposition(|c| c.flags.contains(Flags::WIDE_CHAR_SPACER))
        else {
            return;
        };
        let end = i + 1;
        if end >= row.len() || row[end..].iter().any(|c| c.c != ' ') {
            return;
        }
        let logical = end.saturating_add_signed(
            row[..end]
                .iter()
                .map(|c| Self::shell_extra(ShellWidth::Fish, c))
                .sum(),
        );
        if logical > end && logical + 1 >= row.len() {
            self.shell_pad(p.line, end);
        }
    }

    pub(super) fn shell_wrap_input(&mut self, c: char, width: usize)
    where
        T: EventListener,
    {
        if !self.shell_editing() || !self.mode.contains(TermMode::LINE_WRAP) || self.columns() < 4 {
            return;
        }
        let p = self.grid.cursor.point;
        let columns = self.columns();
        let margin = self.readline_margin.take();
        let filler = width == 2
            && (margin == Some(p)
                || (self.config.shell_width == ShellWidth::Posix
                    && p.column > 0
                    && self.grid[p.line][p.column - 1]
                        .flags
                        .contains(Flags::INVERSE)
                    && self.grid[p.line][p.column - 1].c == ' '
                    && self.shell_column() == columns));
        let modifier =
            self.config.shell_width == ShellWidth::Fish && matches!(c as u32, 0x1f3fb..=0x1f3ff);
        if width > 0
            && !modifier
            && !self.grid.cursor.input_needs_wrap
            && p.column != 0
            && self.shell_column() + width > columns
        {
            self.shell_pad(p.line, p.column.0.saturating_sub(usize::from(filler)));
            self.grid.cursor.point.column = self.last_column();
            self.wrapline();
        }
        let p = self.grid.cursor.point;
        if p.column != 0 || p.line <= 0 {
            return;
        }
        let prev = p.line - 1i32;
        let row = &self.grid[prev][..];
        let Some(end) = row.iter().rposition(|cell| {
            !cell.flags.contains(Flags::SHELL_PADDING)
                && (cell.c != ' ' || cell.flags.contains(Flags::WIDE_CHAR_SPACER))
        }) else {
            return;
        };
        if end == 0 || !row[end].flags.contains(Flags::WIDE_CHAR_SPACER) {
            return;
        }
        let col = end - 1;
        let lead = &row[col];
        let tail = lead.zerowidth().unwrap_or_default();
        let explicit = tail.last() == Some(&'\u{200d}') || c == '\u{200d}';
        // On an exact margin fish 4.9 omits the ZWJ itself. Only recover
        // that missing join when the preceding complete repetition matches.
        let repeated = col >= 2
            && row[columns - 1].flags.contains(Flags::WRAPLINE)
            && row[col - 2].c == lead.c
            && row[col - 2].zerowidth().is_some_and(|marks| {
                marks.starts_with(tail)
                    && marks.get(tail.len()..tail.len() + 2) == Some(&['\u{200d}', c])
            });
        if !explicit && !repeated {
            // A full repaint already supplied a fresh prefix on the previous
            // row. Reuse the old one only for a suffix-only redraw.
            if self.config.shell_width == ShellWidth::Posix
                && self.grid[p].shell_prefix() > 0
                && self.grid[p].resume_shell_prefix(c)
            {
                self.grid.cursor.point.column = Column(2);
            }
            return;
        }
        let style = self.config.shell_width;
        let prefix = 2usize.saturating_add_signed(Self::shell_extra(style, lead));
        let mut carried = lead.clone();
        if !explicit {
            carried.push_zerowidth('\u{200d}');
        }
        carried.set_shell_prefix(prefix);
        self.shell_pad(prev, col);
        self.write_at_cursor(carried.c);
        *self.grid.cursor_cell() = carried;
        self.grid.cursor.point.column = Column(1);
        self.write_at_cursor(' ');
        self.grid
            .cursor_cell()
            .flags
            .insert(Flags::WIDE_CHAR_SPACER);
        self.grid.cursor.point.column = Column(2);
        self.damage.damage_line(p.line.0 as usize, 0, 1);
    }
}

impl<T> Term<T> {
    /// The editor uses its own wrap positions for relative cursor moves.
    /// Repack only for painting and selection, leaving the PTY grid intact.
    pub fn shell_layout(&self) -> Option<Grid<Cell>> {
        let cols = self.columns();
        let rows = self.screen_lines();
        if self.grid.display_offset() != 0
            || self.mode.intersects(TermMode::ALT_SCREEN | TermMode::VI)
            || cols < 2
        {
            return None;
        }
        let soft = |line: Line| {
            self.grid[line][Column(cols - 1)]
                .flags
                .contains(Flags::SHELL_PADDING | Flags::WRAPLINE)
        };
        let first = (0..rows).find(|&i| soft(Line(i as i32)))?;
        let mut view = Grid::<Cell>::new(rows, cols, 0);
        let cursor = self.grid.cursor.point;
        view.cursor = self.grid.cursor.clone();
        for y in 0..first {
            let line = Line(y as i32);
            view[line] = self.grid[line].clone();
        }
        let mut y = first;
        let mut x = 0;
        for i in first..rows {
            let line = Line(i as i32);
            let row = &self.grid[line];
            if x == 0 && !soft(line) {
                view[Line(y as i32)] = row.clone();
                if cursor.line == line {
                    view.cursor.point.line = Line(y as i32);
                }
                y += 1;
                continue;
            }
            let mut end = if soft(line) {
                row[..]
                    .iter()
                    .rposition(|c| !c.flags.contains(Flags::SHELL_PADDING))
                    .map_or(0, |n| n + 1)
            } else {
                let n = row.line_length().0;
                if n > 0 && n < cols && row[Column(n - 1)].flags.contains(Flags::WIDE_CHAR) {
                    n + 1
                } else {
                    n
                }
            };
            if cursor.line == line {
                end = end.max(cursor.column.0);
            }
            for col in 0..=end {
                let at_cursor = cursor.line == line && cursor.column.0 == col;
                if col == end && !at_cursor {
                    break;
                }
                let wide = col < end && row[Column(col)].flags.contains(Flags::WIDE_CHAR);
                if x == cols || (wide && x + 1 == cols) {
                    let last = &mut view[Line(y as i32)][Column(cols - 1)];
                    last.flags.insert(Flags::WRAPLINE);
                    if x < cols {
                        last.flags.insert(Flags::LEADING_WIDE_CHAR_SPACER);
                    }
                    y += 1;
                    if y >= rows {
                        return None;
                    }
                    x = 0;
                }
                if at_cursor {
                    view.cursor.point = Point::new(Line(y as i32), Column(x));
                }
                if col == end {
                    break;
                }
                let dest = &mut view[Line(y as i32)][Column(x)];
                *dest = row[Column(col)].clone();
                dest.flags.remove(Flags::WRAPLINE | Flags::SHELL_PADDING);
                x += 1;
            }
            if !soft(line) {
                y += 1;
                x = 0;
            }
            if y > i + 1 {
                return None;
            }
        }
        // Once the shell scrolls, reclaim the rows from history above the
        // prompt instead of leaving empty rows beneath the live cursor.
        if x != 0 {
            y += 1;
        }
        let shift = rows
            .saturating_sub(y)
            .min(self.history_size())
            .min(rows - 1 - view.cursor.point.line.0 as usize);
        if shift > 0 {
            for i in (0..y).rev() {
                view[Line((i + shift) as i32)] = std::mem::take(&mut view[Line(i as i32)]);
            }
            for i in 0..shift {
                view[Line(i as i32)] = self.grid[Line(i as i32 - shift as i32)].clone();
            }
            view.cursor.point.line += shift;
        }
        Some(view)
    }
}
