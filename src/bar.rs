use crate::{command::Command, layout::*};
use apus::theme::Theme;
use apus::{CELL_HEIGHT as H, CELL_WIDTH as W};
use unicode_width::UnicodeWidthChar;

pub const ERROR_ROWS: u32 = 3;
const SHORTCUT: &str = " Ctrl+Shift+P ";

pub struct Bar {
    pub start: usize,
    pub count: usize,
    pub width: u32,
}
impl Bar {
    pub fn new(tabs: &Tabs, width: u32) -> Self {
        let cols = (width / W).saturating_sub(3).max(1);
        let count = tabs.list.len().min((cols / 12).max(1) as usize);
        let start = tabs
            .bar_start
            .unwrap_or_else(|| tabs.active / count * count)
            .min(tabs.list.len() - count);
        Self {
            start,
            count,
            width: (cols / count as u32).min(22),
        }
    }
    pub fn scroll(&self, len: usize, steps: i32) -> usize {
        self.start
            .saturating_add_signed(-(steps as isize))
            .min(len - self.count)
    }
    pub fn hit(&self, x: u32) -> usize {
        self.start + (x / (self.width * W)) as usize
    }
    fn close_width(&self) -> u32 {
        // Reserve enough cells for the largest visible number before padding the button.
        let digits = (self.start + self.count).ilog10() + 1;
        self.width.saturating_sub(digits.max(3)).min(3)
    }
    pub fn close_hit(&self, x: u32) -> Option<usize> {
        let col = x / W;
        (col < self.plus() && col % self.width >= self.width - self.close_width())
            .then(|| self.hit(x))
    }
    // Snap the dragged tab to the nearest slot, independent of grab position.
    // Relocate expects an insertion index before removing the source tab.
    pub fn reorder(&self, from: usize, left: f64) -> Place {
        let slot = (left / f64::from(self.width * W)).round() as usize;
        let to = self.start + slot.min(self.count - 1);
        Place::Bar(to + usize::from(to > from))
    }
    pub fn insertion(&self, x: u32) -> usize {
        self.hit(x + self.width * W / 2)
            .min(self.start + self.count)
    }
    pub fn shortcut(&self, width: u32, theme: &Theme) -> Option<u32> {
        // Dot, space, theme name, space, padded key hint and right margin.
        let x = (width / W).saturating_sub(4 + theme.name.len() as u32 + SHORTCUT.len() as u32);
        (x >= self.plus() + 4).then_some(x)
    }
    pub fn plus(&self) -> u32 {
        self.width * self.count as u32
    }
}
pub struct Labels<'a> {
    pub split_preview: Option<apus::Rect>,
    pub decorations: Vec<apus::Decoration>,
    pub foreground: Vec<apus::Decoration>,
    pub overlay: usize,
    pub focus: Id,
    pub gutter: u32,
    pub language: apus::config::Language,
    pub theme: &'a Theme,
    pub cells: Vec<[u32; 4]>,
    pub cols: u32,
    pub lines: Vec<u32>,
}
impl<'a> Labels<'a> {
    pub fn label(&mut self, x: u32, y: u32, width: u32, (fg, bg): (u32, u32), text: &str) {
        let start = self.lines.binary_search(&y).unwrap() * self.cols as usize + x as usize;
        let cells = &mut self.cells[start..start + width as usize];
        cells.fill([' ' as u32, fg, bg, 0]);
        let mut i = 0;
        for ch in text.chars() {
            let n = ch.width().unwrap_or(0);
            if n == 0 {
                continue;
            }
            if i + n > cells.len() {
                break;
            }
            cells[i][0] = ch as u32;
            if n == 2 {
                cells[i + 1] = [ch as u32, fg, bg, 1]
            }
            i += n;
        }
    }
    pub fn build(
        tabs: &Tabs,
        width: u32,
        panes: &[Pane],
        hint: Option<Place>,
        theme: &'a Theme,
        command: Option<(&Command, &[Theme])>,
        title: impl Fn(Id) -> String,
    ) -> Self {
        let cols = width.div_ceil(W).max(1);
        // Dragging the last tab across windows leaves a mapped, blank origin.
        let current = tabs.list.get(tabs.active);
        let show_tabs = !tabs.hide_bar && current.is_some();
        let mut lines = Vec::new();
        if show_tabs {
            lines.push(0);
        }
        if current.is_some_and(Tab::headers) {
            lines.extend(panes.iter().map(|p| p.body.y / H - 1));
        }
        let overlay = command.map_or(0, |(_, themes)| themes.len() + 2);
        lines.extend(0..overlay as u32);
        lines.sort_unstable();
        lines.dedup();
        let rows = lines.len() as u32;
        let language = apus::config::get().language;
        let mut labels = Self {
            language,
            decorations: Vec::new(),
            foreground: Vec::new(),
            split_preview: None,
            focus: current.map_or(0, |tab| tab.focus),
            gutter: if current.is_some_and(Tab::headers) {
                theme.bar
            } else {
                theme.bg
            },
            overlay,
            theme,
            cols,
            lines,
            cells: vec![[' ' as u32, theme.fg, theme.bar, 0]; (cols * rows) as usize],
        };
        let bar = show_tabs.then(|| Bar::new(tabs, width));
        if let Some(bar) = &bar {
            let close_width = bar.close_width();
            let content = bar.width - close_width;
            let close = if close_width == 3 { " × " } else { "×" };
            for i in bar.start..bar.start + bar.count {
                let tab = &tabs.list[i];
                let id = tab.focus;
                let x = (i - bar.start) as u32 * bar.width;
                let active = i == tabs.active;
                let bg = if active { theme.bg } else { theme.bar };
                let fg = if active { theme.fg } else { theme.muted };
                let badge = if active { (theme.accent, bg) } else { (fg, bg) };
                let num = format!(" {} ", i + 1);
                let digits = num.trim();
                let (text, n) = if digits.len() > content as usize {
                    ("…", content)
                } else if digits.len() == content as usize {
                    (digits, content)
                } else {
                    (num.as_str(), (num.len() as u32).min(content))
                };
                labels.label(x, 0, n, badge, text);
                let prefix = if tab.maximized {
                    "↗ "
                } else if tab.split() {
                    "│ "
                } else {
                    ""
                };
                labels.label(
                    x + n,
                    0,
                    content - n,
                    (fg, bg),
                    &format!("{prefix}{}", title(id)),
                );
                labels.label(x + content, 0, close_width, (theme.muted, bg), close);
            }
            let plus = bar.plus();
            labels.label(
                plus,
                0,
                (cols - plus).min(3),
                (theme.accent, theme.bar),
                " + ",
            );
            if let Some(x) = bar.shortcut(width, theme) {
                let len = theme.name.len() as u32;
                labels.label(x, 0, 1, (theme.accent, theme.bar), "●");
                labels.label(x + 2, 0, len, (theme.fg, theme.bar), &theme.name);
                labels.label(
                    x + 3 + len,
                    0,
                    SHORTCUT.len() as u32,
                    (theme.muted, theme.surface),
                    SHORTCUT,
                );
            }
            if let Some(Place::Bar(i)) = hint {
                let x = (i.saturating_sub(bar.start) as u32 * bar.width).min(cols - 1);
                labels.label(x, 0, 1, (theme.bar, theme.accent), "|");
            }
        }
        for p in panes {
            let id = p.id;
            let preview = match hint {
                Some(Place::Split(target, side)) if target == id => Some(match side {
                    Side::Left => language.messages().left,
                    Side::Right => language.messages().right,
                    Side::Top => language.messages().above,
                    Side::Bottom => language.messages().below,
                }),
                _ => None,
            };
            let r = p.body;
            if current.is_some_and(Tab::headers) {
                let c = p.content;
                let dx = c.x - r.x;
                let dy = c.y - r.y;
                for (x, y, width, height) in [
                    (r.x, r.y, r.width, dy),
                    (r.x, c.y + c.height, r.width, dy),
                    (r.x, c.y, dx, c.height),
                    (c.x + c.width, c.y, dx, c.height),
                ] {
                    labels.decorations.push(apus::Decoration::Fill(
                        apus::Rect {
                            x,
                            y,
                            width,
                            height,
                        },
                        theme.bg,
                    ));
                }
                let x = r.x / W;
                let y = r.y / H - 1;
                let width = r.width.div_ceil(W);
                if let Some(text) = preview {
                    labels.label(x, y, width, (theme.bar, theme.accent), &format!(" {text}"));
                } else {
                    let focused = id == labels.focus;
                    let (fg, bg, marker) = if focused {
                        (theme.fg, theme.surface, "●")
                    } else {
                        (theme.muted, theme.bar, "○")
                    };
                    labels.label(x, y, width, (fg, bg), &format!("   {}", title(id)));
                    labels.label(
                        x + 1,
                        y,
                        1,
                        (if focused { theme.accent } else { fg }, bg),
                        marker,
                    );
                }
            } else if let Some(bar) = &bar
                && (bar.start..bar.start + bar.count).contains(&tabs.active)
                && let Some(text) = preview
            {
                labels.label(
                    (tabs.active - bar.start) as u32 * bar.width,
                    0,
                    bar.width,
                    (theme.bar, theme.accent),
                    text,
                );
            }
        }
        if let Some((cmd, themes)) = command {
            labels.menu(cmd, themes);
        }
        labels
    }

    pub fn config_error(&mut self, errors: &[String], m: &apus::i18n::Messages) {
        let Some(first) = errors.first() else { return };
        let rows = ERROR_ROWS;
        // Overlay the warning after the panes, keeping other split headers intact.
        let replace = self.lines.partition_point(|&line| line < rows);
        self.lines.splice(..replace, 0..rows);
        let w = self.cols;
        let colors = (0xfff3ed, 0x762a36);
        self.cells.splice(
            ..replace * w as usize,
            std::iter::repeat_n([' ' as u32, colors.0, colors.1, 0], (rows * w) as usize),
        );
        self.overlay = rows as usize;
        let (file, reason) = first.split_once(": ").unwrap_or(("config.toml", first));
        let file = file.rsplit('/').next().unwrap_or(file);
        self.label(
            0,
            0,
            w,
            colors,
            &format!(" {} ({})  {file}", m.config_error, errors.len()),
        );
        self.label(0, 1, w, colors, &format!(" {reason}"));
        self.label(0, 2, w, colors, m.dismiss);
    }

    fn menu(&mut self, cmd: &Command, themes: &[Theme]) {
        let t = self.theme;
        let w = self.cols;
        let input = &cmd.input[cmd.input.len().saturating_sub(w.saturating_sub(4) as usize)..];
        self.label(0, 0, w, (t.accent, t.surface), &format!(" > {input}"));
        let cursor = (3 + input.len() as u32).min(w - 1);
        self.label(cursor, 0, 1, (t.bg, t.accent), " ");
        if cmd.input.is_empty() && w > 20 {
            self.label(
                5,
                0,
                w - 5,
                (t.muted, t.surface),
                self.language.messages().placeholder,
            );
        }
        for (i, item) in themes.iter().enumerate() {
            let y = i as u32 + 1;
            let selected = item == &cmd.selected;
            let colors = if selected {
                (t.accent, t.surface)
            } else {
                (t.fg, t.bar)
            };
            let mark = if selected { ">" } else { " " };
            self.label(0, y, w, colors, &format!(" {mark} {}", item.name));
            let swatches = 13.max(item.name.len() as u32 + 4);
            if w >= swatches + 17 {
                for (j, c) in [
                    item.bg,
                    item.ansi[1],
                    item.ansi[3],
                    item.ansi[2],
                    item.ansi[6],
                    item.ansi[4],
                    item.ansi[5],
                    item.fg,
                ]
                .into_iter()
                .enumerate()
                {
                    self.label(swatches + j as u32 * 2, y, 1, (c, colors.1), "●");
                }
            }
            if w >= swatches + 47 {
                let x = w - 28;
                self.label(x, y, 28, (item.fg, item.bg), "   ~/apus   cargo test");
                self.label(x + 3, y, 6, (item.ansi[2], item.bg), "~/apus");
                self.label(x + 10, y, 1, (item.accent, item.bg), "$");
            }
        }
        let (fg, hint) = if cmd.error {
            (t.ansi[1], self.language.messages().bad_command)
        } else {
            (t.muted, self.language.messages().hint)
        };
        self.label(0, themes.len() as u32 + 1, w, (fg, t.surface), hint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cross_window_drag_hides_the_tab_and_its_panes_until_cancel() {
        let mut source = Tabs::default();
        source.put(Tab::single(1), Place::Bar(0));
        source.put(Tab::single(2), Place::Split(1, Side::Right));
        source.put(Tab::single(3), Place::Bar(1));
        let preview = source.without_tab(3);
        assert_eq!(preview.list.len(), 1);
        assert_eq!(preview.current().focus, 2);
        assert_eq!(preview.panes(800, 600).len(), 2);
        assert_eq!(source.current().focus, 3);
        assert_eq!(source.list.len(), 2);

        let empty = preview.without_tab(2);
        assert!(empty.panes(800, 600).is_empty());
        let labels = Labels::build(&empty, 800, &[], None, Default::default(), None, |_| {
            panic!("dragged tab must not be painted")
        });
        assert!(labels.lines.is_empty());
        assert!(labels.cells.is_empty());
        assert_eq!(preview.panes(800, 600).len(), 2);
    }

    #[test]
    fn hidden_bar_reclaims_row_and_keeps_menu_and_split_headers() {
        let mut tabs = Tabs::default();
        tabs.put(Tab::single(1), Place::Bar(0));
        let before = tabs.panes(800, 600)[0].content;
        let min_height = tabs.minimum().1;
        assert!(tabs.on_bar(10.));
        tabs.hide_bar = true;
        assert!(!tabs.on_bar(0.) && !tabs.on_bar(10.));
        assert_eq!(tabs.minimum().1 + H, min_height);
        let build = |tabs: &Tabs, command: Option<&Command>| {
            Labels::build(
                tabs,
                800,
                &tabs.panes(800, 600),
                None,
                Default::default(),
                command.map(|cmd| (cmd, apus::theme::THEMES.as_slice())),
                |id| id.to_string(),
            )
        };
        let after = tabs.panes(800, 600)[0].content;
        assert_eq!(after.y + H, before.y);
        assert_eq!(after.height, before.height + H);
        let mut labels = build(&tabs, None);
        assert!(labels.lines.is_empty());
        labels.config_error(
            &["/tmp/themes/dusk.toml: line 5: invalid color".into()],
            labels.language.messages(),
        );
        assert_eq!(labels.lines, [0, 1, 2]);
        assert_eq!(labels.overlay, 3);
        let message: String = labels
            .cells
            .iter()
            .map(|c| char::from_u32(c[0]).unwrap())
            .collect();
        assert!(message.contains("dusk.toml") && message.contains("line 5: invalid color"));
        let cmd = Command::new(Default::default());
        let menu = build(&tabs, Some(&cmd));
        assert_eq!(menu.overlay, apus::theme::THEMES.len() + 2);
        assert_eq!(menu.cells[1][0], '>' as u32);

        tabs.put(Tab::single(2), Place::Split(1, Side::Right));
        assert_eq!(build(&tabs, None).lines, [0]);
        assert!(tabs.panes(800, 600).iter().all(|p| p.body.y == H));
    }

    #[test]
    fn narrow_tabs_keep_numbers_distinct() {
        for (number, cols, expected) in [
            (99, 6, " 99 × "),
            (100, 6, "100 × "),
            (100, 7, " 100 × "),
            (100, 3, "100"),
            (100, 2, "… "),
            (1000, 6, "1000× "),
        ] {
            let tabs = Tabs {
                hide_bar: false,
                bar_start: None,
                list: (1..=number).map(Tab::single).collect(),
                active: number - 1,
            };
            let width = (cols + 3) * W;
            let bar = Bar::new(&tabs, width);
            let labels = Labels::build(&tabs, width, &[], None, Default::default(), None, |_| {
                "title".into()
            });
            let text: String = labels.cells[..cols as usize]
                .iter()
                .map(|cell| char::from_u32(cell[0]).unwrap())
                .collect();
            assert_eq!(text, expected);
            for (col, ch) in text.chars().enumerate() {
                let hit = bar.close_hit(col as u32 * W);
                if ch == '×' {
                    assert_eq!(hit, Some(tabs.active));
                } else if ch.is_ascii_digit() {
                    assert_eq!(hit, None);
                }
            }
        }
    }

    #[test]
    fn close_targets_match_visible_buttons() {
        let tabs = Tabs {
            hide_bar: false,
            bar_start: None,
            list: (1..=10).map(Tab::single).collect(),
            active: 9,
        };
        for width in [1, 4, 5, 15, 48, 240].map(|cols| cols * W) {
            let bar = Bar::new(&tabs, width);
            let labels = Labels::build(&tabs, width, &[], None, Default::default(), None, |_| {
                "中文".repeat(20)
            });
            for i in 0..bar.count as u32 {
                let start = i * bar.width;
                assert_eq!(bar.close_hit(start * W), None);
                if bar.width > 3 {
                    let col = start + bar.width - bar.close_width();
                    assert_eq!(bar.close_hit(col * W - 1), None);
                    let icon = col + u32::from(bar.close_width() == 3);
                    assert_eq!(labels.cells[icon as usize][0], '×' as u32);
                    assert_eq!(bar.close_hit(icon * W), Some(bar.start + i as usize));
                }
            }
            assert_eq!(bar.close_hit(bar.plus() * W), None);
        }
    }
    #[test]
    fn overflow_keeps_active_tab_visible() {
        for active in 0..30 {
            let tabs = Tabs {
                hide_bar: false,
                bar_start: None,
                list: (0..30).map(Tab::single).collect(),
                active,
            };
            for width in [1, 160, 391, 900] {
                let b = Bar::new(&tabs, width);
                assert!((b.start..b.start + b.count).contains(&active));
                assert_eq!(b.hit((active - b.start) as u32 * b.width * W), active);
                Labels::build(
                    &tabs,
                    width,
                    &tabs.panes(width, 300),
                    Some(Place::Bar(0)),
                    Default::default(),
                    None,
                    |_| "中文".into(),
                );
            }
        }
    }
}
