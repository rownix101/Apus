use alacritty_terminal::{
    Term,
    event::EventListener,
    grid::{Dimensions, Scroll},
};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub enabled: bool,
    pub cursor_ms: u16,
    pub cursor_max_ms: u16,
    pub scroll_ms: u16,
    pub return_ms: u16,
    pub page_ms: u16,
    pub tab_ms: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            cursor_ms: 60,
            cursor_max_ms: 110,
            scroll_ms: 140,
            return_ms: 180,
            page_ms: 120,
            tab_ms: 140,
        }
    }
}

impl Settings {
    pub fn seconds(&self, ms: u16) -> f32 {
        if self.enabled {
            f32::from(ms) / 1000.
        } else {
            0.
        }
    }
}

const LEAD: f32 = 0.4;

struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    seconds: f32,
}
impl Tween {
    fn sample(&self, now: Instant) -> f32 {
        let remaining = (1. - now.duration_since(self.start).as_secs_f32() / self.seconds).max(0.);
        self.to + (self.from - self.to) * remaining.powi(3)
    }
}

fn smooth(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

// Cubic Hermite interpolation with zero arrival velocity.
struct Cursor {
    from: [f32; 2],
    to: [f32; 2],
    velocity: [f32; 2],
    start: Instant,
    seconds: f32,
}

impl Cursor {
    fn sample(&self, now: Instant) -> ([f32; 2], [f32; 2]) {
        let t = (now.duration_since(self.start).as_secs_f32() / self.seconds).min(1.);
        if t >= 1. {
            return (self.to, [0.; 2]);
        }
        // Warp time toward the first half. Compensate the entry tangent so
        // a repeated key preserves the actual velocity at the handoff.
        let u = t + LEAD * t * (1. - t);
        let rate = (1. + LEAD * (1. - 2. * t)) / self.seconds;
        let mut position = self.from;
        let mut velocity = self.velocity;
        for i in 0..2 {
            let delta = self.to[i] - self.from[i];
            let tangent = self.velocity[i] * self.seconds / (1. + LEAD);
            position[i] += delta * smooth(u) + tangent * u * (1. - u).powi(2);
            velocity[i] = (delta * 6. * u * (1. - u) + tangent * (1. - u) * (1. - 3. * u)) * rate;
        }
        (position, velocity)
    }
}

struct Page {
    cells: Vec<[u32; 4]>,
    requested: Instant,
    started: Option<Instant>,
}

#[derive(Default)]
pub struct Motion {
    pub(crate) cell: crate::CellSize,
    pub(crate) theme: crate::theme::Theme,
    // Pixel offsets relative to the terminal's integer display offset.
    scroll: Option<Tween>,
    fraction: f32,
    cursor: Option<Cursor>,
    typing_until: Option<Instant>,
    page: Option<Page>,
    pub active: bool,
    pub hide_cursor: bool,
}

impl Motion {
    pub fn with_cell(cell: crate::CellSize) -> Self {
        Self {
            cell,
            ..Default::default()
        }
    }
    fn row(&self) -> f32 {
        self.cell.height() as f32
    }

    /// Hidden panes have no animation ticks to expire their page snapshots.
    /// Keep the terminal's scroll position, including fractional trackpad input.
    pub fn on_hidden(&mut self) {
        self.page = None;
        self.cursor = None;
        self.scroll = None;
        self.active = false;
    }

    // Navigation snapshots store resolved colours, so discard stale fades.
    pub fn set_theme(&mut self, theme: &crate::theme::Theme) {
        if self.theme != *theme {
            self.page = None;
            if self.theme.motion != theme.motion {
                self.cursor = None;
                self.scroll = None;
                self.active = false;
            }
            self.theme = theme.clone();
        }
    }

    fn shift(&self, now: Instant) -> f32 {
        self.scroll
            .as_ref()
            .map_or(self.fraction, |t| t.sample(now))
    }

    /// Whether returning to the live terminal would change the view.
    pub fn at_bottom<T>(&self, term: &Term<T>) -> bool {
        term.grid().display_offset() == 0
            && self.scroll.is_none()
            && self.fraction == 0.
            && self.page.is_none()
    }

    pub fn scroll<T: EventListener>(&mut self, term: &mut Term<T>, action: Scroll, now: Instant) {
        self.page = None;
        let before = term.grid().display_offset();
        // The grid adds the signed delta to its current offset before clamping.
        let action = match action {
            Scroll::Delta(n) => {
                let target = before
                    .saturating_add_signed(n as isize)
                    .min(term.history_size());
                Scroll::Delta(target as i32 - before as i32)
            }
            other => other,
        };
        term.scroll_display(action);
        if matches!(action, Scroll::Bottom) {
            self.scroll = None;
            self.fraction = 0.;
            return;
        }
        let delta = (before as f32 - term.grid().display_offset() as f32) * self.row();
        if delta != 0. || self.fraction != 0. {
            let from = delta + self.shift(now);
            self.fraction = 0.;
            let seconds = self.theme.motion.seconds(self.theme.motion.scroll_ms);
            self.scroll = (seconds > 0.).then_some(Tween {
                from,
                to: 0.,
                start: now,
                seconds,
            });
        }
    }

    pub fn pan<T: EventListener>(&mut self, term: &mut Term<T>, pixels: f32, now: Instant) {
        if !pixels.is_finite() {
            return;
        }
        self.page = None;
        let before = term.grid().display_offset() as i32;
        let target = (before as f32 * self.row() + self.shift(now) + pixels)
            .clamp(0., term.history_size() as f32 * self.row());
        let rows = (target / self.row()).ceil() as i32;
        if rows != before {
            term.scroll_display(Scroll::Delta(rows - before));
        }
        self.fraction = target - rows as f32 * self.row();
        self.scroll = None;
    }

    pub fn viewport(&mut self, offset: usize, history: usize, now: Instant) -> (i32, u32) {
        if offset == 0 {
            self.fraction = 0.;
        }
        let shift = self.shift(now);
        self.active = self.scroll.is_some() && shift.abs() >= 0.5;
        if !self.active {
            self.scroll = None;
        }
        let pixels = (offset as f32 * self.row() + shift)
            .round()
            .clamp(0., history as f32 * self.row()) as i32;
        let height = self.cell.height() as i32;
        let rows = (pixels + height - 1) / height;
        (rows, (rows * height - pixels) as u32)
    }

    // A redraw can precede the echo, and a shell may repaint in multiple writes.
    // Keep the caret aligned through that burst without scheduling a timer.
    pub fn typing(&self, now: Instant) -> bool {
        self.typing_until.is_some_and(|until| now < until)
    }

    pub fn keyboard_input(&mut self, typing: bool, now: Instant) {
        self.typing_until = typing.then(|| now + std::time::Duration::from_millis(100));
    }

    pub(crate) fn snap_cursor(&mut self) {
        self.cursor = None;
    }

    pub(crate) fn cursor(&mut self, point: Option<(i32, i32)>, now: Instant) -> [f32; 2] {
        let Some((x, y)) = point else {
            self.cursor = None;
            return [-100., -100.];
        };
        let to = [x as f32 * self.cell.width() as f32, y as f32 * self.row()];
        let settings = self.theme.motion;
        let step = settings.seconds(settings.cursor_ms);
        if step == 0. {
            return to;
        }
        if self.typing(now) {
            self.snap_cursor();
        }
        let c = self.cursor.get_or_insert(Cursor {
            from: to,
            to,
            velocity: [0.; 2],
            start: now,
            seconds: step,
        });
        let (position, mut velocity) = c.sample(now);
        if c.to != to {
            let distance = (to[0] - position[0]).hypot(to[1] - position[1]);
            let seconds = (step + 0.000075 * (distance - self.cell.width() as f32).max(0.))
                .min(settings.seconds(settings.cursor_max_ms).max(step));
            // Bound the initial slope so repeats preserve momentum without overshooting.
            for i in 0..2 {
                let limit = 3. * (1. + LEAD) * (to[i] - position[i]) / seconds;
                velocity[i] = velocity[i].clamp(limit.min(0.), limit.max(0.));
            }
            *c = Cursor {
                from: position,
                to,
                velocity,
                start: now,
                seconds,
            };
        }
        self.active |= position != to;
        position
    }

    pub fn navigate<T: EventListener>(&mut self, term: &mut Term<T>, now: Instant) {
        let offset = term.grid().display_offset();
        if offset == 0 && self.scroll.is_some() {
            return;
        }
        if offset != 0 || self.shift(now) != 0. {
            self.page = None;
            let from = offset as f32 * self.row() + self.shift(now);
            term.scroll_display(Scroll::Bottom);
            self.fraction = 0.;
            let seconds = self.theme.motion.seconds(self.theme.motion.return_ms);
            self.scroll = (seconds > 0.).then_some(Tween {
                from,
                to: 0.,
                start: now,
                seconds,
            });
        } else if self.theme.motion.enabled && self.theme.motion.page_ms > 0 {
            self.page = Some(Page {
                cells: crate::screen::snapshot(
                    term,
                    &mut Self {
                        theme: self.theme.clone(),
                        cell: self.cell,
                        ..Default::default()
                    },
                    now,
                ),
                requested: now,
                started: None,
            });
        }
    }

    pub(crate) fn pending_page(&self) -> Option<&[[u32; 4]]> {
        let page = self.page.as_ref()?;
        page.started.is_none().then_some(&page.cells[2..])
    }

    /// Borrow the previous page without re-copying both grids on every animation tick.
    pub(crate) fn page_frame(
        &mut self,
        columns: usize,
        rows: usize,
        now: Instant,
        same: impl FnOnce(&[[u32; 4]]) -> bool,
    ) -> Option<PageFrame<'_>> {
        let page = self.page.as_ref()?;
        if page.cells[0][0] as usize != columns
            || page.cells.len() != 2 + columns * rows
            || (page.started.is_none() && now.duration_since(page.requested).as_millis() > 250)
        {
            self.page = None;
            return None;
        }
        // A key event may request a frame before the PTY has responded.
        let first = page.started.is_none();
        if first && same(&page.cells[2..]) {
            return None;
        }
        let t = now
            .duration_since(page.started.unwrap_or(now))
            .as_secs_f32()
            / self.theme.motion.seconds(self.theme.motion.page_ms);
        if t >= 1. {
            self.page = None;
            return None;
        }
        let page = self.page.as_mut().unwrap();
        page.started.get_or_insert(now);
        self.active = true;
        Some(PageFrame {
            first,
            fade: (((1. - smooth(t)) * 16384.).round() as u32).min(16383) << 16,
            cells: &page.cells[2..],
        })
    }
}

pub(crate) struct PageFrame<'a> {
    pub first: bool,
    pub fade: u32,
    pub cells: &'a [[u32; 4]],
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::snapshot;
    use alacritty_terminal::{event::VoidListener, vte::ansi::Processor};
    use std::time::Duration;

    fn history() -> Term<VoidListener> {
        let mut term = Term::new(
            Default::default(),
            &alacritty_terminal::term::test::TermSize::new(4, 2),
            VoidListener,
        );
        let mut parser: Processor = Default::default();
        parser.advance(&mut term, b"A\r\nB\r\nC\r\nD\r\nE");
        term
    }

    #[test]
    fn theme_timing_and_disabled_motion() {
        let now = Instant::now();
        let mut term = history();
        let mut m = Motion::default();
        let mut t = m.theme.clone();
        t.motion.cursor_ms = 20;
        t.motion.scroll_ms = 200;
        m.set_theme(&t);
        m.cursor(Some((0, 0)), now);
        m.cursor(Some((1, 0)), now);
        assert_eq!(
            m.cursor(Some((1, 0)), now + Duration::from_millis(21)),
            [10., 0.]
        );
        m.scroll(&mut term, Scroll::Delta(1), now);
        assert_eq!(m.scroll.as_ref().unwrap().seconds, 0.2);
        t.motion.enabled = false;
        m.set_theme(&t);
        assert!(m.scroll.is_none());
        assert_eq!(m.cursor(Some((3, 0)), now), [30., 0.]);
        m.navigate(&mut term, now);
        assert!(m.at_bottom(&term));
        m.navigate(&mut term, now);
        assert!(m.page.is_none());
        t.motion.enabled = true;
        t.motion.scroll_ms = 0;
        t.motion.page_ms = 0;
        m.set_theme(&t);
        m.navigate(&mut term, now);
        assert!(m.page.is_none());
        m.scroll(&mut term, Scroll::Delta(1), now);
        assert!(m.scroll.is_none());
    }

    #[test]
    fn extreme_scroll_stays_within_history() {
        let mut term = history();
        let mut m = Motion::default();
        let now = Instant::now();
        m.scroll(&mut term, Scroll::Delta(1), now);
        m.scroll(&mut term, Scroll::Delta(i32::MAX), now);
        assert_eq!(term.grid().display_offset(), term.history_size());
        m.scroll(&mut term, Scroll::Delta(i32::MIN), now);
        assert_eq!(term.grid().display_offset(), 0);
        m.pan(&mut term, 11., now);
        m.pan(&mut term, f32::NAN, now);
        assert_eq!(snapshot(&term, &mut m, now)[1][0], 11);
    }

    #[test]
    fn partial_rows_and_edges() {
        let mut term = history();
        let mut m = Motion::default();
        let now = Instant::now();
        for _ in 0..11 {
            m.pan(&mut term, 1., now);
        }
        let cells = snapshot(&term, &mut m, now);
        assert_eq!(cells[1][0], 11);
        assert_eq!(cells.len(), 14);
        assert_eq!(cells[2][0], b'C' as u32);
        assert_eq!(cells[10][0], b'E' as u32);
        assert!(!m.active);
        m.pan(&mut term, 500., now);
        assert_eq!(snapshot(&term, &mut m, now)[2][0], b'A' as u32);
        m.pan(&mut term, -500., now);
        assert_eq!(snapshot(&term, &mut m, now)[2][0], b'D' as u32);
    }

    #[test]
    fn reverse_mid_scroll_and_settle() {
        let mut term = history();
        let mut m = Motion::default();
        let start = Instant::now();
        m.scroll(&mut term, Scroll::Delta(3), start);
        let mid = start + Duration::from_millis(60);
        let frame = snapshot(&term, &mut m, mid);
        assert!(m.active);
        assert_ne!(frame[1][0], 0);
        m.scroll(&mut term, Scroll::PageDown, mid);
        assert_eq!(frame, snapshot(&term, &mut m, mid));
        let end = mid + Duration::from_millis(150);
        assert_eq!(snapshot(&term, &mut m, end)[2][0], b'C' as u32);
        assert!(!m.active);
        m.scroll(&mut term, Scroll::PageUp, end);
        m.scroll(&mut term, Scroll::Bottom, end);
        assert_eq!(snapshot(&term, &mut m, end)[2][0], b'D' as u32);
        assert!(!m.active);
    }

    #[test]
    fn typing_tracks_echo_even_after_an_early_redraw() {
        let mut m = Motion::default();
        let start = Instant::now();
        m.cursor(Some((0, 0)), start);
        m.keyboard_input(true, start);
        m.cursor(Some((0, 0)), start);
        let echo = start + Duration::from_millis(10);
        assert_eq!(m.cursor(Some((2, 0)), echo), [20., 0.]);
        assert_eq!(m.cursor(Some((0, 1)), echo), [0., 22.]);
        assert!(!m.active);
        m.keyboard_input(false, echo);
        assert_eq!(m.cursor(Some((1, 1)), echo), [0., 22.]);
        assert!(m.active);
        m.keyboard_input(true, echo);
        assert_eq!(m.cursor(Some((2, 1)), echo), [20., 22.]);
        assert_eq!(
            m.cursor(Some((3, 1)), echo + Duration::from_millis(101)),
            [20., 22.]
        );
    }

    #[test]
    fn arrow_accelerates_then_slows() {
        let mut m = Motion::default();
        let start = Instant::now();
        m.cursor(Some((0, 0)), start);
        let samples = [0, 15, 30, 45, 60]
            .map(|ms| m.cursor(Some((1, 0)), start + Duration::from_millis(ms))[0]);
        let [start, early, mid, late, end] = samples;
        assert_eq!((start, end), (0., 10.));
        assert!(early > 2. && mid - early > early);
        assert!((mid - 6.48).abs() < 0.01);
        assert!(mid - early > late - mid && late - mid > end - late && late < end);
    }

    #[test]
    fn long_jump_reverses_and_lands_across_rows() {
        let mut m = Motion::default();
        let start = Instant::now();
        m.cursor(Some((90, 0)), start);
        assert_eq!(m.cursor(Some((0, 2)), start), [900., 0.]);
        let mid = start + Duration::from_millis(55);
        let pos = m.cursor(Some((0, 2)), mid);
        assert!((pos[0] - 316.8).abs() < 0.01 && (pos[1] - 28.512).abs() < 0.01);
        assert_eq!(m.cursor(Some((95, 3)), mid), pos);
        let end = mid + Duration::from_millis(200);
        m.viewport(0, 0, end);
        assert_eq!(m.cursor(Some((95, 3)), end), [950., 66.]);
        assert!(!m.active);
        assert_eq!(m.cursor(None, end), [-100., -100.]);
    }

    #[test]
    fn repeat_preserves_velocity_and_stops() {
        let mut m = Motion::default();
        let start = Instant::now();
        m.cursor(Some((0, 0)), start);
        m.cursor(Some((1, 0)), start);
        let mid = start + Duration::from_millis(32);
        let (pos, v) = m.cursor.as_ref().unwrap().sample(mid);
        assert_eq!(m.cursor(Some((2, 0)), mid), pos);
        assert_eq!(m.cursor.as_ref().unwrap().velocity, v);
        assert!(v[0] > 0.);
        let end = mid + Duration::from_millis(200);
        m.viewport(0, 0, end);
        assert_eq!(m.cursor(Some((2, 0)), end), [20., 0.]);
        assert!(!m.active);
    }

    #[test]
    fn history_return_continues_on_repeat() {
        let mut term = history();
        let mut m = Motion::default();
        let start = Instant::now();
        term.scroll_display(Scroll::Top);
        m.navigate(&mut term, start);
        assert_eq!(snapshot(&term, &mut m, start)[2][0], b'A' as u32);
        m.navigate(&mut term, start + Duration::from_millis(50));
        let end = start + Duration::from_millis(190);
        assert_eq!(snapshot(&term, &mut m, end)[2][0], b'D' as u32);
        assert!(!m.active);
    }

    #[test]
    fn hidden_tab_does_not_replay_a_previous_page_on_return() {
        let mut term = history();
        let mut m = Motion::default();
        let start = Instant::now();
        m.navigate(&mut term, start);
        // A pending page normally expires during rendering. A background
        // tab does not render and may receive new output before we return.
        assert!(m.pending_page().is_some());
        m.on_hidden();
        assert!(m.page.is_none());
        let mut parser: Processor = Default::default();
        parser.advance(&mut term, b"\x1b[HZ");
        let frame = snapshot(&term, &mut m, start + Duration::from_millis(100));
        assert_eq!(frame[1][3], 0, "stale fade on return");
        assert_eq!(frame[2][0], b'Z' as u32);
        assert!(m.page.is_none());
    }

    #[test]
    fn navigation_waits_for_content_then_blends() {
        let mut term = history();
        let mut m = Motion::default();
        let start = Instant::now();
        m.navigate(&mut term, start);
        assert_eq!(snapshot(&term, &mut m, start).len(), 10);
        let mut parser: Processor = Default::default();
        parser.advance(&mut term, b"\x1b[HZ");
        let frame = snapshot(&term, &mut m, start);
        assert_eq!(frame[2][0], b'Z' as u32);
        assert_eq!(frame[10][0], b'D' as u32);
        let mid = snapshot(&term, &mut m, start + Duration::from_millis(60));
        assert_eq!(mid[1][3] >> 16, 8192);
        let end = snapshot(&term, &mut m, start + Duration::from_millis(200));
        assert_eq!(end.len(), 10);
        assert!(!m.active);
    }
}
