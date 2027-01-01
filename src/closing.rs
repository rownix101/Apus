//! Window-close guard. Inspect the PTY leader only on close, never during rendering.
use crate::{Point, bar::Labels};
use apus::{CELL_HEIGHT as H, CELL_WIDTH as W, Decoration, Rect};
use std::fs;
use winit::dpi::PhysicalSize;

pub struct Leader {
    pid: u32,
    shell: bool,
}

impl Leader {
    fn is_shell(path: &str) -> bool {
        const SHELLS: &[&str] = &[
            "bash", "sh", "dash", "zsh", "fish", "ksh", "nu", "tcsh", "csh", "ash", "yash",
        ];
        SHELLS.contains(&path.rsplit('/').next().unwrap_or_default())
    }

    pub fn interactive(program: Option<&str>, args: &[String]) -> bool {
        program.is_none_or(Self::is_shell)
            && !args.iter().any(|a| {
                a == "--command"
                    || a.strip_prefix('-')
                        .is_some_and(|s| !s.starts_with('-') && s.contains('c'))
                    || !a.starts_with('-')
            })
    }

    pub fn new(pid: u32, shell: bool) -> Self {
        Self { pid, shell }
    }

    pub fn busy(&self) -> bool {
        let pid = self.pid;
        if !self.shell {
            return true;
        }
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            return true;
        };
        let Some((name, fields)) = stat.rsplit_once(") ") else {
            return true;
        };
        let name = name
            .split_once('(')
            .map_or("", |(_, n)| n)
            .trim_start_matches('-');
        // exec replaces the shell in place. A foreground job may also be in a
        // different process group even when it isn't a direct child.
        if !Self::is_shell(name) {
            return true;
        }
        let mut fields = fields.split_ascii_whitespace();
        let group = fields.nth(2);
        let foreground = fields.nth(2);
        if group != foreground && foreground != Some("-1") {
            return true;
        }
        // Include background and stopped jobs, including those launched by
        // worker threads in multi-threaded shells.
        let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else {
            return true;
        };
        for task in tasks {
            let Ok(task) = task else { return true };
            if !fs::read_to_string(task.path().join("children")).is_ok_and(|s| s.trim().is_empty())
            {
                return true;
            }
        }
        false
    }
}

#[derive(Default)]
pub struct Dialog {
    pub close_selected: bool,
    pub pressed: Option<bool>,
    pub hovered: Option<bool>,
}

struct Layout {
    panel: Rect,
    buttons: [Rect; 2],
    padding: u32,
    top: u32,
    detail: u32,
}

impl Layout {
    fn new(size: PhysicalSize<u32>) -> Self {
        let cols = size.width / W;
        let width = match cols {
            0..=24 => cols.max(1),
            25..=47 => cols - 2,
            _ => 46,
        } * W;
        let height = size.height.clamp(3 * H, 156);
        let panel = Rect {
            x: (size.width.saturating_sub(width) / 2 / W) * W,
            y: size.height.saturating_sub(height) / 2,
            width,
            height,
        };
        let padding = if width >= 26 * W { 2 * W } else { W };
        let gap = W;
        let button_w = ((width.saturating_sub(2 * padding + gap)) / (2 * W)).min(10) * W;
        let button_h = H + (height - 3 * H).min(56) / 4;
        let free = height - 2 * H - button_h;
        let margin = free * 3 / 10;
        let close = Rect {
            x: panel.x + width.saturating_sub(padding + button_w),
            y: panel.y + height - margin - button_h,
            width: button_w,
            height: button_h,
        };
        let cancel = Rect {
            x: close.x.saturating_sub(button_w + gap),
            ..close
        };
        let top = panel.y + margin;
        Self {
            panel,
            buttons: [cancel, close],
            padding,
            top,
            detail: top + H + free / 10,
        }
    }
}

fn mix(a: u32, b: u32, percent: u32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |rgb, s| {
        let channel = |c: u32| (c >> s) & 255u32;
        rgb | (((channel(a) * (100 - percent) + channel(b) * percent) / 100) << s)
    })
}

// Match the painted contour, including the tighter curve in compact windows.
fn button_radius(b: Rect) -> u8 {
    if b.height >= 32 && b.width >= 8 * W {
        12
    } else {
        8
    }
}

impl Dialog {
    pub fn hit(size: PhysicalSize<u32>, p: Point) -> Option<bool> {
        Layout::new(size)
            .buttons
            .iter()
            .position(|b| {
                // Same cubic corner as display.wgsl. The middle of each edge is flat.
                let r = f64::from(button_radius(*b));
                let corner = |v: f64, start: u32, len: u32| {
                    let half = f64::from(len) / 2.;
                    ((v - f64::from(start) - half).abs() - half + r).max(0.)
                };
                let x = corner(p.x, b.x, b.width);
                let y = corner(p.y, b.y, b.height);
                x * x * x + y * y * y <= r * r * r
            })
            .map(|i| i == 1)
    }

    pub fn draw(&self, labels: &mut Labels, size: PhysicalSize<u32>) {
        let Layout {
            panel,
            buttons,
            padding,
            top,
            detail,
        } = Layout::new(size);
        let m = labels.language.messages();
        let t = labels.theme;
        let bg = mix(t.bg, t.surface, 56);
        let edge = mix(bg, t.muted, 32);
        let available = (panel.width.saturating_sub(2 * padding)) / W;
        let icon = available >= 40 && panel.height >= 126;
        let indent = if icon { 4 } else { 0 };
        let x = panel.x / W + padding / W + indent;
        let width = available - indent;
        let fits = |text: &str| unicode_width::UnicodeWidthStr::width(text) <= width as usize;
        let title = if fits(m.title) {
            m.title
        } else {
            m.short_title
        };
        let detail_text = if fits(m.warning) {
            m.warning
        } else if fits(m.short_warning) {
            m.short_warning
        } else {
            m.jobs
        };

        let out = &mut labels.foreground;
        let screen = Rect {
            x: 0,
            y: 0,
            width: size.width,
            height: size.height,
        };
        out.extend([Decoration::Tint(screen, 0); 2]);
        let radius = if panel.height >= 126 { 24 } else { 12 };
        out.push(Decoration::Superellipse(panel, edge, radius));
        out.push(Decoration::Superellipse(
            Rect {
                x: panel.x + 1,
                y: panel.y + 1,
                width: panel.width - 2,
                height: panel.height - 2,
            },
            bg,
            radius - 1,
        ));

        // Keep text on the glyph grid while positioning each row independently.
        let source_y = labels.lines.len() as u32 * H;
        let first = size
            .height
            .div_ceil(H)
            .max(labels.lines.last().copied().unwrap_or(0))
            + 1;
        labels.lines.extend(first..first + 3);
        labels.cells.resize(
            labels.lines.len() * labels.cols as usize,
            [' ' as u32, t.fg, bg, 0],
        );
        let text =
            |labels: &mut Labels, row: u32, left: u32, y: u32, cols: u32, colors, caption: &str| {
                if cols == 0 || left / W + cols > labels.cols {
                    return;
                }
                labels.label(left / W, first + row, cols, colors, caption);
                // Leave the outline exposed when three rows fill the window.
                let inset = if panel.height < 80 { 2 } else { 0 };
                labels.foreground.push(Decoration::Panel {
                    bounds: Rect {
                        x: left,
                        y: y + inset,
                        width: cols * W,
                        height: H - 2 * inset,
                    },
                    source_y: source_y + row * H + inset,
                });
            };
        if icon {
            let warning = t.ansi[1];
            let badge = mix(bg, warning, 14);
            labels.foreground.push(Decoration::Superellipse(
                Rect {
                    x: panel.x + padding,
                    y: top - 4,
                    width: 30,
                    height: 30,
                },
                badge,
                15,
            ));
            text(labels, 0, (x - 3) * W, top, 1, (warning, badge), "!");
        }
        text(labels, 0, x * W, top, width, (t.fg, bg), title);
        text(
            labels,
            1,
            x * W,
            detail,
            width,
            (mix(t.muted, t.fg, 24), bg),
            detail_text,
        );

        for (i, b) in buttons.into_iter().enumerate() {
            let close = i == 1;
            let accent = if close { t.ansi[1] } else { t.accent };
            let focused = close == self.close_selected;
            let hover = self.hovered == Some(close);
            let pressed = hover && self.pressed == Some(close);
            let state = if pressed {
                2
            } else if hover {
                1
            } else {
                0
            };
            let fill = if focused {
                mix(accent, t.bg, [0, 10, 25][state])
            } else {
                mix(bg, accent, [12, 22, 30][state])
            };
            let fg = if focused { t.bg } else { accent };
            labels
                .foreground
                .push(Decoration::Superellipse(b, fill, button_radius(b)));
            let caption = if close { m.close } else { m.cancel };
            // Avoid showing half a translated word on narrow buttons.
            let caption =
                if unicode_width::UnicodeWidthStr::width(caption) <= (b.width / W) as usize {
                    caption
                } else if close {
                    "×"
                } else {
                    "Esc"
                };
            let len = unicode_width::UnicodeWidthStr::width(caption) as u32;
            let left = b.x + b.width.saturating_sub(len * W) / 2;
            text(
                labels,
                2,
                left,
                b.y + (b.height - H) / 2,
                len.min(b.width / W),
                (fg, fill),
                caption,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    #[test]
    fn distinguishes_idle_shell_and_jobs() {
        let mut shell = Command::new("/bin/sh")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let leader = Leader::new(shell.id(), true);
        let mut input = shell.stdin.take().unwrap();
        let mut output = BufReader::new(shell.stdout.take().unwrap()).lines();
        writeln!(input, "echo ready").unwrap();
        assert_eq!(output.next().unwrap().unwrap(), "ready");
        assert!(!leader.busy());
        writeln!(input, "sleep 0.25; echo done").unwrap();
        let until = Instant::now() + Duration::from_secs(2);
        while !leader.busy() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(leader.busy());
        assert_eq!(output.next().unwrap().unwrap(), "done");
        assert!(!leader.busy());
        writeln!(input, "sleep 5 & echo started").unwrap();
        assert_eq!(output.next().unwrap().unwrap(), "started");
        assert!(leader.busy());
        writeln!(input, "kill $!; wait; exit").unwrap();
        shell.wait().unwrap();
    }

    #[test]
    fn explicit_programs_and_scripts_are_protected() {
        assert!(!Leader::interactive(Some("/usr/bin/vim"), &[]));
        assert!(!Leader::interactive(
            Some("/bin/bash"),
            &["-lc".into(), "sleep 1".into()]
        ));
        assert!(Leader::interactive(
            Some("/bin/bash"),
            &["--noprofile".into(), "--norc".into()]
        ));
    }

    #[test]
    fn default_cancel_and_both_button_targets() {
        assert!(!Dialog::default().close_selected);
        for size in [
            PhysicalSize::new(160, 66),
            PhysicalSize::new(390, 100),
            PhysicalSize::new(1020, 702),
        ] {
            let [left, right] = Layout::new(size).buttons;
            let y = left.y as f64 + 5.;
            let flat = right.x + u32::from(button_radius(right));
            assert_eq!(
                Dialog::hit(size, Point::new(flat as f64, right.y as f64)),
                Some(true)
            );
            assert_eq!(
                Dialog::hit(size, Point::new(right.x as f64 + 0.5, right.y as f64 + 0.5)),
                None
            );
            assert_eq!(
                Dialog::hit(size, Point::new(left.x as f64 + 5., y)),
                Some(false)
            );
            assert_eq!(
                Dialog::hit(size, Point::new(right.x as f64 + 5., y)),
                Some(true)
            );
            assert_eq!(Dialog::hit(size, Point::new(right.x as f64 - 5., y)), None);
            assert_eq!(
                Dialog::hit(size, Point::new(right.x as f64 + 5., right.y as f64 - 1.)),
                None
            );
        }
    }
}
