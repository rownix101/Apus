use crate::{command::Command, layout::*};
use apus::theme::{THEMES, Theme};
use apus::{CELL_HEIGHT as H, CELL_WIDTH as W};
use unicode_width::UnicodeWidthChar;

pub struct Bar {
    pub start: usize,
    pub count: usize,
    width: u32,
}
impl Bar {
    pub fn new(tabs: &Tabs, width: u32) -> Self {
        let cols = (width / W).saturating_sub(3).max(1);
        let count = tabs.list.len().min((cols / 6).max(1) as usize);
        let start = (tabs.active / count * count).min(tabs.list.len() - count);
        Self {
            start,
            count,
            width: (cols / count as u32).min(22),
        }
    }
    pub fn hit(&self, x: u32) -> usize {
        self.start + (x / (self.width * W)) as usize
    }
    fn close_width(&self) -> u32 {
        self.width.saturating_sub(3).min(3)
    }
    pub fn close_hit(&self, x: u32) -> Option<usize> {
        let col = x / W;
        (col < self.plus() && col % self.width >= self.width - self.close_width())
            .then(|| self.hit(x))
    }
    pub fn insertion(&self, x: u32) -> usize {
        self.hit(x + self.width * W / 2)
            .min(self.start + self.count)
    }
    pub fn shortcut(&self, width: u32) -> Option<u32> {
        let x = (width / W).saturating_sub(23);
        (x >= self.plus() + 5).then_some(x)
    }
    pub fn plus(&self) -> u32 {
        self.width * self.count as u32
    }
}
pub struct Labels {
    pub overlay: usize,
    pub theme: &'static Theme,
    pub cells: Vec<[u32; 4]>,
    pub cols: u32,
    pub lines: Vec<u32>,
}
impl Labels {
    fn label(&mut self, x: u32, y: u32, width: u32, (fg, bg): (u32, u32), text: &str) {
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
        theme: &'static Theme,
        command: Option<&Command>,
        title: impl Fn(Id) -> String,
    ) -> Self {
        let cols = width.div_ceil(W).max(1);
        let mut lines = vec![0];
        lines.extend(panes.iter().map(|p| p.body.y / H - 1));
        if command.is_some() {
            lines.extend(0..THEMES.len() as u32 + 2);
        }
        lines.sort_unstable();
        lines.dedup();
        let rows = lines.len() as u32;
        let mut labels = Self {
            overlay: if command.is_some() {
                THEMES.len() + 2
            } else {
                0
            },
            theme,
            cols,
            lines,
            cells: vec![[' ' as u32, theme.fg, theme.bg, 0]; (cols * rows) as usize],
        };
        labels.label(0, 0, cols, (theme.fg, theme.bar), "");
        let bar = Bar::new(tabs, width);
        for i in bar.start..bar.start + bar.count {
            let tab = &tabs.list[i];
            let id = tab.focus;
            let x = (i - bar.start) as u32 * bar.width;
            let active = i == tabs.active;
            let bg = if active { theme.surface } else { theme.bar };
            let fg = if active { theme.fg } else { theme.muted };
            let badge = if active {
                (theme.bar, theme.accent)
            } else {
                (fg, bg)
            };
            let num = format!(" {} ", i + 1);
            let content = bar.width - bar.close_width();
            let n = (num.len() as u32).min(content);
            labels.label(x, 0, n, badge, &num);
            let prefix = if tab.split() { " = " } else { " " };
            labels.label(
                x + n,
                0,
                content - n,
                (fg, bg),
                &format!("{prefix}{}", title(id)),
            );
            let close = if bar.close_width() == 3 { " × " } else { "×" };
            labels.label(x + content, 0, bar.close_width(), (fg, bg), close);
        }
        let plus = bar.plus();
        labels.label(
            plus,
            0,
            (cols - plus).min(3),
            (theme.accent, theme.bar),
            " + ",
        );
        if let Some(x) = bar.shortcut(width) {
            labels.label(
                x,
                0,
                cols - x,
                (theme.muted, theme.bar),
                &format!("{:>8}  Ctrl+Shift+P", theme.name),
            );
            labels.label(x - 2, 0, 1, (theme.accent, theme.bar), "●");
        }
        if let Some(Place::Bar(i)) = hint {
            let x = (i.saturating_sub(bar.start) as u32 * bar.width).min(cols - 1);
            labels.label(x, 0, 1, (theme.bar, theme.accent), "|");
        }
        for p in panes {
            let id = p.id;
            let preview = match hint {
                Some(Place::Split(target, side)) if target == id => Some(match side {
                    Side::Left => "← 左分屏",
                    Side::Right => "→ 右分屏",
                    Side::Top => "↑ 上分屏",
                    Side::Bottom => "↓ 下分屏",
                }),
                _ => None,
            };
            let r = p.body;
            if tabs.current().split() {
                let bg = if preview.is_some() {
                    (theme.bar, theme.accent)
                } else if id == tabs.current().focus {
                    (theme.accent, theme.surface)
                } else {
                    (theme.muted, theme.bar)
                };
                labels.label(
                    r.x / W,
                    r.y / H - 1,
                    r.width / W,
                    bg,
                    &format!(
                        " :: {}",
                        preview.map(String::from).unwrap_or_else(|| title(id))
                    ),
                );
            } else if let Some(text) = preview {
                labels.label(
                    (tabs.active - bar.start) as u32 * bar.width,
                    0,
                    bar.width,
                    (theme.bar, theme.accent),
                    text,
                );
            }
        }
        if let Some(cmd) = command {
            labels.menu(cmd);
        }
        labels
    }

    fn menu(&mut self, cmd: &Command) {
        let t = self.theme;
        let w = self.cols;
        let input = &cmd.input[cmd.input.len().saturating_sub(w.saturating_sub(4) as usize)..];
        self.label(0, 0, w, (t.accent, t.surface), &format!(" > {input}"));
        let cursor = (3 + input.len() as u32).min(w - 1);
        self.label(cursor, 0, 1, (t.bg, t.accent), " ");
        if cmd.input.is_empty() && w > 20 {
            self.label(5, 0, w - 5, (t.muted, t.surface), "theme <name>");
        }
        for (i, item) in THEMES.iter().enumerate() {
            let y = i as u32 + 1;
            let selected = item == cmd.selected;
            let colors = if selected {
                (t.accent, t.surface)
            } else {
                (t.fg, t.bar)
            };
            let mark = if selected { ">" } else { " " };
            self.label(0, y, w, colors, &format!(" {mark} {}", item.name));
            if w >= 30 {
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
                    self.label(13 + j as u32 * 2, y, 1, (c, colors.1), "●");
                }
            }
            if w >= 60 {
                let x = w - 28;
                self.label(x, y, 28, (item.fg, item.bg), "   ~/apus   cargo test");
                self.label(x + 3, y, 6, (item.ansi[2], item.bg), "~/apus");
                self.label(x + 10, y, 1, (item.accent, item.bg), "$");
            }
        }
        let (fg, hint) = if cmd.error {
            (t.ansi[1], " Invalid command   theme <name>")
        } else {
            (
                t.muted,
                " ↑↓ Preview    Tab Complete    Enter Save    Esc Cancel",
            )
        };
        self.label(0, THEMES.len() as u32 + 1, w, (fg, t.surface), hint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn close_targets_match_visible_buttons() {
        let tabs = Tabs {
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
