use alacritty_terminal::{selection::SelectionType, term::TermMode};
use std::time::{Duration, Instant};

use winit::{
    dpi::PhysicalPosition,
    event::{MouseButton, MouseScrollDelta, TouchPhase},
    keyboard::ModifiersState,
};

use crate::Size;

type Position = PhysicalPosition<f64>;

#[derive(Clone, Copy)]
pub struct Context {
    pub mode: TermMode,
    pub size: Size,
    pub mods: ModifiersState,
}

impl Context {
    fn reports(self) -> bool {
        self.mode.intersects(TermMode::MOUSE_MODE) && !self.mods.shift_key()
    }

    fn cell(self, p: Position) -> (usize, usize) {
        (
            (p.x as usize / self.size.2.width() as usize).min(self.size.0 - 1),
            (p.y as usize / self.size.2.height() as usize).min(self.size.1 - 1),
        )
    }

    fn report(self, p: Position, button: u8, release: bool) -> Vec<u8> {
        let (x, y) = self.cell(p);
        let mods = 8 * self.mods.alt_key() as u8 + 16 * self.mods.control_key() as u8;
        if self.mode.contains(TermMode::SGR_MOUSE) {
            let suffix = if release { 'm' } else { 'M' };
            return format!("\x1b[<{};{};{}{suffix}", button + mods, x + 1, y + 1).into_bytes();
        }
        // Legacy coordinates are single bytes, including non-UTF-8 bytes above 127.
        let utf8 = self.mode.contains(TermMode::UTF8_MOUSE);
        if x.max(y) >= if utf8 { 2015 } else { 223 } {
            return vec![];
        }
        let mut bytes = vec![27, b'[', b'M', 32 + mods + if release { 3 } else { button }];
        for coord in [x + 33, y + 33] {
            if utf8 {
                bytes.extend_from_slice(
                    char::from_u32(coord as u32)
                        .unwrap()
                        .encode_utf8(&mut [0; 4])
                        .as_bytes(),
                );
            } else {
                bytes.push(coord as u8);
            }
        }
        bytes
    }
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Send(Vec<u8>),
    History(MouseScrollDelta),
    Select {
        position: Position,
        start: Option<SelectionType>,
    },
    Ignore,
}

#[derive(Default)]
pub struct Pointer {
    cursor: Option<Position>,
    pressed: Option<u8>,
    selecting: bool,
    last_click: Option<(Instant, Position, SelectionType)>,
    finger: Option<Finger>,
    remainder: f64,
    route: Option<(bool, bool)>,
}

struct Finger {
    id: u64,
    last: Position,
    sliding: bool,
}

impl Pointer {
    pub fn locate(&mut self, p: Position) {
        self.cursor = Some(p)
    }
    pub fn moved(&mut self, ctx: Context, p: Position) -> Action {
        let prev = self.cursor.replace(p);
        if self.last_click.is_some_and(|(_, origin, _)| {
            ctx.cell(origin) != ctx.cell(p) || (origin.x - p.x).hypot(origin.y - p.y) > 5.
        }) {
            self.last_click = None;
        }
        if self.selecting {
            return Action::Select {
                position: p,
                start: None,
            };
        }
        let motion = ctx.mode.contains(TermMode::MOUSE_MOTION)
            || (self.pressed.is_some() && ctx.mode.contains(TermMode::MOUSE_DRAG));
        if ctx.reports() && motion && !prev.is_some_and(|old| ctx.cell(old) == ctx.cell(p)) {
            return Action::Send(ctx.report(p, 32 + self.pressed.unwrap_or(3), false));
        }
        Action::Ignore
    }

    pub fn button(&mut self, ctx: Context, button: MouseButton, down: bool) -> Action {
        self.button_at(ctx, button, down, Instant::now())
    }

    fn button_at(&mut self, ctx: Context, button: MouseButton, down: bool, now: Instant) -> Action {
        let Some(p) = self.cursor else {
            return Action::Ignore;
        };
        if down && (button != MouseButton::Left || ctx.reports()) {
            self.last_click = None;
        }
        let code = match button {
            MouseButton::Left => 0,
            MouseButton::Middle => 1,
            MouseButton::Right => 2,
            _ => return Action::Ignore,
        };
        if button == MouseButton::Left {
            if down && !ctx.reports() {
                let previous = self.last_click.take().filter(|(time, origin, _)| {
                    !self.selecting
                        && now.duration_since(*time) <= Duration::from_millis(400)
                        && ctx.cell(*origin) == ctx.cell(p)
                });
                let kind = match previous {
                    Some((_, _, SelectionType::Simple)) => SelectionType::Semantic,
                    Some((_, _, SelectionType::Semantic)) => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                self.last_click = Some((now, p, kind));
                self.selecting = true;
                return Action::Select {
                    position: p,
                    start: Some(kind),
                };
            }
            if !down && self.selecting {
                self.selecting = false;
                return Action::Ignore;
            }
        }
        if down {
            if !ctx.reports() {
                return Action::Ignore;
            }
            self.pressed = Some(code);
        } else {
            if self.pressed != Some(code) {
                return Action::Ignore;
            }
            self.pressed = None;
            if !ctx.mode.intersects(TermMode::MOUSE_MODE) {
                return Action::Ignore;
            }
        }
        Action::Send(ctx.report(p, code, !down))
    }

    pub fn wheel(&mut self, ctx: Context, delta: MouseScrollDelta, phase: TouchPhase) -> Action {
        if phase == TouchPhase::Started {
            self.remainder = 0.;
        }
        self.scroll(ctx, delta, self.cursor.unwrap_or_default())
    }

    fn scroll(&mut self, ctx: Context, delta: MouseScrollDelta, p: Position) -> Action {
        self.last_click = None;
        let mouse = ctx.reports();
        let arrows = !mouse
            && !ctx.mods.shift_key()
            && ctx
                .mode
                .contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL);
        if self.route.replace((mouse, arrows)) != Some((mouse, arrows)) {
            self.remainder = 0.;
        }
        let y = match delta {
            MouseScrollDelta::LineDelta(_, y) => y as f64,
            MouseScrollDelta::PixelDelta(d) => d.y / ctx.size.2.height() as f64,
        };
        if !y.is_finite() || y == 0. {
            return Action::Ignore;
        }
        if !mouse && !arrows {
            return Action::History(delta);
        }
        if self.remainder.signum() != y.signum() {
            self.remainder = 0.;
        }
        let total = self.remainder + y;
        self.remainder = total.fract();
        let count = total.abs().min(100.) as usize;
        if count == 0 {
            return Action::Ignore;
        }
        let bytes = if mouse {
            ctx.report(p, if y > 0. { 64 } else { 65 }, false)
        } else {
            let prefix = if ctx.mode.contains(TermMode::APP_CURSOR) {
                b'O'
            } else {
                b'['
            };
            vec![27, prefix, if y > 0. { b'A' } else { b'B' }]
        };
        Action::Send(bytes.repeat(count))
    }

    pub fn touch(&mut self, ctx: Context, id: u64, phase: TouchPhase, p: Position) -> Action {
        if phase == TouchPhase::Started && self.finger.is_none() {
            self.finger = Some(Finger {
                id,
                last: p,
                sliding: false,
            });
            self.remainder = 0.;
            return Action::Ignore;
        }
        let Some(f) = self.finger.as_mut().filter(|f| f.id == id) else {
            return Action::Ignore;
        };
        if phase == TouchPhase::Cancelled {
            self.finger = None;
            return Action::Ignore;
        }
        let dy = p.y - f.last.y;
        // Keep the initial position until the finger leaves the tap tolerance.
        f.sliding |= (p.x - f.last.x).hypot(dy) >= 6.;
        let sliding = f.sliding;
        if sliding {
            f.last = p;
        }
        if phase == TouchPhase::Ended {
            self.finger = None;
            if !sliding && ctx.reports() {
                let mut bytes = ctx.report(p, 0, false);
                bytes.extend(ctx.report(p, 0, true));
                return Action::Send(bytes);
            }
        }
        if sliding && dy != 0. {
            return self.scroll(ctx, MouseScrollDelta::PixelDelta(Position::new(0., dy)), p);
        }
        Action::Ignore
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TouchPhase::*;

    fn tui() -> Context {
        Context {
            mode: TermMode::MOUSE_DRAG
                | TermMode::SGR_MOUSE
                | TermMode::ALT_SCREEN
                | TermMode::ALTERNATE_SCROLL,
            size: Size(100, 30, Default::default()),
            mods: ModifiersState::empty(),
        }
    }

    fn sent(bytes: &[u8]) -> Action {
        Action::Send(bytes.to_vec())
    }

    #[test]
    fn touch_tap_swipe_and_cancel() {
        let mut ptr = Pointer::default();
        let ctx = tui();
        let p = Position::new(51., 90.);
        assert_eq!(ptr.touch(ctx, 1, Started, p), Action::Ignore);
        assert_eq!(ptr.touch(ctx, 2, Ended, p), Action::Ignore);
        assert_eq!(
            ptr.touch(ctx, 1, Ended, p),
            sent(b"\x1b[<0;6;5M\x1b[<0;6;5m")
        );
        ptr.touch(ctx, 3, Started, p);
        let end = Position::new(51., 68.);
        assert_eq!(ptr.touch(ctx, 3, Moved, end), sent(b"\x1b[<65;6;4M"));
        assert_eq!(ptr.touch(ctx, 3, Ended, end), Action::Ignore);
        ptr.touch(ctx, 4, Started, p);
        assert_eq!(ptr.touch(ctx, 4, Cancelled, p), Action::Ignore);
    }

    #[test]
    fn touchpad_accumulates_and_shift_keeps_history_local() {
        let mut ptr = Pointer::default();
        let mut ctx = tui();
        let delta = MouseScrollDelta::PixelDelta(Position::new(0., 11.));
        ptr.moved(ctx, Position::new(51., 90.));
        assert_eq!(ptr.wheel(ctx, delta, Started), Action::Ignore);
        for y in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
            assert_eq!(
                ptr.wheel(ctx, MouseScrollDelta::LineDelta(0., y), Moved),
                Action::Ignore
            );
        }
        assert_eq!(ptr.wheel(ctx, delta, Moved), sent(b"\x1b[<64;6;5M"));
        ctx.mods = ModifiersState::SHIFT;
        assert_eq!(ptr.wheel(ctx, delta, Moved), Action::History(delta));
        ctx.mods = ModifiersState::empty();
        ctx.mode = TermMode::default();
        assert_eq!(ptr.wheel(ctx, delta, Moved), Action::History(delta));
    }

    #[test]
    fn alternate_scroll_respects_cursor_mode() {
        let mut ptr = Pointer::default();
        let mut ctx = tui();
        ctx.mode.remove(TermMode::MOUSE_MODE);
        let delta = MouseScrollDelta::LineDelta(0., -1.);
        assert_eq!(ptr.wheel(ctx, delta, Moved), sent(b"\x1b[B"));
        ctx.mode.insert(TermMode::APP_CURSOR);
        assert_eq!(ptr.wheel(ctx, delta, Moved), sent(b"\x1bOB"));
        ctx.mode.remove(TermMode::ALTERNATE_SCROLL);
        assert_eq!(ptr.wheel(ctx, delta, Moved), Action::History(delta));
    }

    #[test]
    fn zoomed_mouse_uses_physical_cell_boundaries() {
        let mut ctx = tui();
        ctx.size.2 = apus::CellSize::default().zoom(5);
        assert_eq!(ctx.cell(Position::new(14.9, 32.9)), (0, 0));
        assert_eq!(ctx.cell(Position::new(15., 33.)), (1, 1));
        let pty = ctx.size.pty();
        assert_eq!((pty.cell_width, pty.cell_height), (15, 33));
    }

    #[test]
    fn multi_click_selects_words_then_lines_and_keeps_mouse_reporting() {
        let mut ptr = Pointer::default();
        let mut ctx = tui();
        let position = Position::new(12., 24.);
        ptr.locate(position);
        let start = Instant::now();
        let click = |ptr: &mut Pointer, ctx, ms| {
            let now = start + Duration::from_millis(ms);
            let action = ptr.button_at(ctx, MouseButton::Left, true, now);
            ptr.button_at(ctx, MouseButton::Left, false, now);
            action
        };
        assert_eq!(click(&mut ptr, ctx, 0), sent(b"\x1b[<0;2;2M"));
        assert_eq!(click(&mut ptr, ctx, 50), sent(b"\x1b[<0;2;2M"));
        ctx.mods = ModifiersState::SHIFT;
        let simple = Action::Select {
            position,
            start: Some(SelectionType::Simple),
        };
        assert_eq!(click(&mut ptr, ctx, 100), simple);
        assert_eq!(
            click(&mut ptr, ctx, 250),
            Action::Select {
                position,
                start: Some(SelectionType::Semantic)
            }
        );
        let line = Action::Select {
            position,
            start: Some(SelectionType::Lines),
        };
        assert_eq!(click(&mut ptr, ctx, 270), line);
        ctx.mode = TermMode::default();
        ctx.mods = ModifiersState::empty();
        assert_eq!(click(&mut ptr, ctx, 300), simple);
        assert_eq!(click(&mut ptr, ctx, 800), simple);
        ptr.moved(ctx, Position::new(40., 24.));
        ptr.moved(ctx, position);
        assert_eq!(click(&mut ptr, ctx, 900), simple);
        assert_eq!(
            click(&mut ptr, ctx, 1000),
            Action::Select {
                position,
                start: Some(SelectionType::Semantic)
            }
        );
        assert_eq!(click(&mut ptr, ctx, 1100), line);
        assert_eq!(click(&mut ptr, ctx, 1200), simple);
    }

    #[test]
    fn shift_drag_stays_local_until_release() {
        let mut ptr = Pointer::default();
        let mut ctx = tui();
        ctx.mode.insert(TermMode::MOUSE_MOTION);
        ctx.mods = ModifiersState::SHIFT;
        let position = Position::new(10., 20.);
        ptr.locate(position);
        assert_eq!(
            ptr.button(ctx, MouseButton::Left, true),
            Action::Select {
                position,
                start: Some(SelectionType::Simple)
            }
        );
        ctx.mods = ModifiersState::empty();
        let position = Position::new(80., 20.);
        assert_eq!(
            ptr.moved(ctx, position),
            Action::Select {
                position,
                start: None
            }
        );
        assert_eq!(ptr.button(ctx, MouseButton::Left, false), Action::Ignore);
        assert!(matches!(
            ptr.moved(ctx, Position::default()),
            Action::Send(_)
        ));
    }

    #[test]
    fn drag_reports_only_changed_cells_and_clamps_at_edges() {
        let mut ptr = Pointer::default();
        let ctx = tui();
        ptr.moved(ctx, Position::new(0., 0.));
        assert_eq!(
            ptr.button(ctx, MouseButton::Left, true),
            sent(b"\x1b[<0;1;1M")
        );
        assert_eq!(ptr.moved(ctx, Position::new(9., 21.)), Action::Ignore);
        assert_eq!(
            ptr.moved(ctx, Position::new(1001., 670.)),
            sent(b"\x1b[<32;100;30M")
        );
        assert_eq!(
            ptr.button(ctx, MouseButton::Left, false),
            sent(b"\x1b[<0;100;30m")
        );
    }

    #[test]
    fn legacy_mouse_uses_raw_bytes_unless_utf8_requested() {
        let mut ctx = tui();
        ctx.mode.remove(TermMode::SGR_MOUSE);
        let p = Position::new(990., 0.);
        assert_eq!(ctx.report(p, 0, true), b"\x1b[M#\x84!");
        ctx.mode.insert(TermMode::UTF8_MOUSE);
        assert_eq!(ctx.report(p, 0, true), b"\x1b[M#\xc2\x84!");
    }
}
