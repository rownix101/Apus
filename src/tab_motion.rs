use crate::{
    bar::{Bar, Labels},
    layout::{Id, Place, Tabs},
};
use apus::{CELL_HEIGHT as H, CELL_WIDTH as W, Decoration, Rect};
use std::{collections::HashMap, time::Instant};

struct Slide {
    from: f32,
    to: u32,
    start: Instant,
}

impl Slide {
    fn at(x: u32, now: Instant) -> Self {
        Self {
            from: x as f32,
            to: x,
            start: now,
        }
    }

    fn sample(&self, now: Instant, seconds: f32) -> f32 {
        let remaining = (1. - now.duration_since(self.start).as_secs_f32() / seconds).max(0.);
        self.to as f32 + (self.from - self.to as f32) * remaining.powi(3)
    }

    fn move_to(&mut self, x: u32, now: Instant, seconds: f32) -> u32 {
        if seconds == 0. {
            *self = Self::at(x, now);
            return x;
        }
        let current = self.sample(now, seconds);
        if self.to != x {
            self.from = current;
            self.start = now;
            self.to = x;
        }
        current.round() as u32
    }
}

#[derive(Default)]
pub struct TabMotion {
    positions: HashMap<Id, Slide>,
    indicator: Option<Slide>,
    active: Option<Id>,
    pub drag: Option<(Id, f64)>,
    // Last painted order, back to front, for clicks during settling.
    painted: Vec<(usize, u32)>,
    width: u32,
    start: usize,
}

impl TabMotion {
    pub fn hit(&self, bar: &Bar, x: u32) -> Option<(usize, u32)> {
        let width = bar.width * W;
        if self.start == bar.start && self.width == width && !self.painted.is_empty() {
            return self.painted.iter().rev().find_map(|&(i, left)| {
                (i >= bar.start && i < bar.start + bar.count && (left..left + width).contains(&x))
                    .then_some((i, x.wrapping_sub(left)))
            });
        }
        (x < bar.plus() * W).then_some((bar.hit(x), x % width))
    }

    pub fn draw(
        &mut self,
        tabs: &Tabs,
        bar: &Bar,
        hint: Option<Place>,
        labels: &mut Labels,
        now: Instant,
    ) -> bool {
        let width = bar.width * W;
        let motion = labels.theme.motion;
        let seconds = motion.seconds(motion.tab_ms);
        let end = bar.start + bar.count;
        let last = bar.plus() * W - width;
        if self.width != width || self.start != bar.start {
            self.start = bar.start;
            self.indicator = None;
            self.positions.clear();
            self.width = width;
        }
        self.painted.clear();
        self.positions
            .retain(|id, _| tabs.list[bar.start..end].iter().any(|t| t.focus == *id));
        let drag = match (self.drag, hint) {
            (Some((id, left)), Some(Place::Bar(slot))) => tabs
                .index(id)
                .filter(|i| (bar.start..end).contains(i))
                .map(|i| (i, slot.saturating_sub(usize::from(slot > i)), left)),
            _ => None,
        };
        let mut moving = false;
        let mut active_x = 0;
        let mut raised = None;
        for i in bar.start..end {
            let source = (i - bar.start) as u32 * width;
            let slide = self
                .positions
                .entry(tabs.list[i].focus)
                .or_insert_with(|| Slide::at(source, now));
            let mut target = source;
            if let Some((from, to, left)) = drag {
                if i == from {
                    target = left.round().clamp(0., last as f64) as u32;
                    *slide = Slide::at(target, now);
                } else if i > from && i <= to {
                    target -= width;
                } else if i < from && i >= to {
                    target += width;
                }
            }
            let x = slide.move_to(target, now, seconds).min(last);
            moving |= x != target;
            if i == tabs.active {
                active_x = x;
            }
            if i == drag.map_or(tabs.active, |d| d.0) {
                raised = Some((i, x));
            } else {
                self.painted.push((i, x));
            }
        }
        self.painted.extend(raised);
        if labels.overlay != 0 {
            return false;
        }
        let theme = labels.theme;
        if moving || drag.is_some() {
            labels.decorations.push(Decoration::Fill(
                Rect {
                    x: 0,
                    y: 0,
                    width: bar.plus() * W,
                    height: H,
                },
                theme.bar,
            ));
            for &(i, x) in &self.painted {
                labels.decorations.push(Decoration::Tab {
                    bounds: Rect {
                        x,
                        y: 0,
                        width,
                        height: H,
                    },
                    source_x: (i - bar.start) as u32 * width,
                });
            }
        }
        if !(bar.start..end).contains(&tabs.active) {
            self.indicator = None;
            return moving;
        }
        let line = self
            .indicator
            .get_or_insert_with(|| Slide::at(active_x, now));
        let same_tab = self.active.replace(tabs.current().focus) == Some(tabs.current().focus);
        if moving || drag.is_some() || (same_tab && line.to != active_x) {
            *line = Slide::at(active_x, now);
        }
        let x = line.move_to(active_x, now, seconds).min(last);
        if bar.count > 1 {
            labels.decorations.push(Decoration::Fill(
                Rect {
                    x,
                    y: H - 2,
                    width,
                    height: 2,
                },
                theme.accent,
            ));
        }
        moving || x != active_x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Item, Tab};
    use std::time::Duration;

    #[test]
    fn scrolling_moves_hit_targets_without_switching_tabs() {
        let mut tabs = Tabs {
            list: (1..=10).map(Tab::single).collect(),
            ..Default::default()
        };
        let width = 400;
        let mut motion = TabMotion::default();
        let draw = |motion: &mut TabMotion, tabs: &Tabs| {
            let mut labels = Labels::build(
                tabs,
                width,
                &tabs.panes(width, 300),
                Some(Place::Split(1, crate::layout::Side::Top)),
                Default::default(),
                None,
                |_| "shell".into(),
            );
            motion.draw(
                tabs,
                &Bar::new(tabs, width),
                None,
                &mut labels,
                Instant::now(),
            );
        };
        draw(&mut motion, &tabs);
        let bar = Bar::new(&tabs, width);
        tabs.bar_start = Some(bar.scroll(10, -1));
        let bar = Bar::new(&tabs, width);
        assert_eq!(motion.hit(&bar, 0), Some((1, 0)));
        draw(&mut motion, &tabs);
        assert!(motion.indicator.is_none());
        assert_eq!(bar.close_hit(bar.width * W - 1), Some(1));
        assert_eq!(bar.scroll(10, -100), 10 - bar.count);
        assert_eq!(bar.scroll(10, 100), 0);
        assert_eq!(tabs.active, 0);
    }

    #[test]
    fn drag_reorder_and_cancel_keep_visual_hit_targets() {
        let mut tabs = Tabs {
            hide_bar: false,
            bar_start: None,
            list: (1..=3).map(Tab::single).collect(),
            active: 0,
        };
        let bar = Bar::new(&tabs, 900);
        let mut motion = TabMotion::default();
        let start = Instant::now();
        let draw = |motion: &mut TabMotion, tabs: &Tabs, hint, ms| {
            let mut labels = Labels::build(tabs, 900, &[], None, Default::default(), None, |_| {
                "shell".into()
            });
            motion.draw(
                tabs,
                &bar,
                hint,
                &mut labels,
                start + Duration::from_millis(ms),
            )
        };
        assert!(!draw(&mut motion, &tabs, None, 0));
        assert_eq!(bar.reorder(0, 109.), Place::Bar(0));
        let dest = bar.reorder(0, 180.);
        assert_eq!(dest, Place::Bar(2));
        motion.drag = Some((1, 180.));
        assert!(draw(&mut motion, &tabs, Some(dest), 10));
        assert_eq!(motion.hit(&bar, 380), Some((0, 200)));
        assert!(bar.close_hit(200).is_some());
        assert!(draw(&mut motion, &tabs, Some(dest), 50));
        let x = motion.painted.iter().find(|p| p.0 == 1).unwrap().1;
        assert!((1..220).contains(&x));
        motion.drag = None;
        tabs.relocate(Item::Tab(1), dest);
        assert!(draw(&mut motion, &tabs, None, 60));
        assert_eq!(motion.hit(&bar, 380), Some((1, 200)));
        assert!(!draw(&mut motion, &tabs, None, 210));
        assert_eq!(motion.hit(&bar, 420), Some((1, 200)));
        motion.drag = Some((1, 20.));
        assert!(draw(&mut motion, &tabs, Some(bar.reorder(1, 20.)), 220));
        motion.drag = None;
        assert!(draw(&mut motion, &tabs, None, 250));
        assert!(!draw(&mut motion, &tabs, None, 400));
        assert_eq!(motion.hit(&bar, 420), Some((1, 200)));
    }

    #[test]
    fn rapid_switch_retargets_without_jumping() {
        let now = Instant::now();
        let mut line = Slide::at(0, now);
        assert_eq!(line.move_to(440, now, 0.14), 0);
        assert_eq!(Slide::at(0, now).move_to(440, now, 0.), 440);
        let mid = now + Duration::from_millis(40);
        let x = line.move_to(440, mid, 0.14);
        assert!((1..440).contains(&x));
        assert_eq!(line.move_to(0, mid, 0.14), x);
        assert_eq!(line.move_to(0, mid + Duration::from_millis(150), 0.14), 0);
    }
}
