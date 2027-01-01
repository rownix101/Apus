//! Validate that the last presentation can be reused, independently of how
//! the window system applies the update.
use super::{Graphics, Id, Labels, Pane, Renderer, wayland, x11};
use apus::{Blit, Decoration, Presented, Rect};
use std::collections::HashMap;
use winit::window::Window;

#[derive(Default)]
struct PaneFrame {
    id: Id,
    previous: Option<Presented>,
    ops: Vec<Blit>,
}

#[derive(Default)]
pub(super) struct Updates {
    pub first_image: Option<Rect>,
    panes: Vec<PaneFrame>,
    lines: Vec<u32>,
    decorations: Vec<Decoration>,
}

#[derive(Clone, Copy)]
pub(super) struct Patch<'a> {
    pub area: Rect,
    pub bounds: Rect,
    pub ops: &'a [Blit],
}

impl Updates {
    pub fn invalidate(&mut self) {
        self.panes.clear();
        self.first_image = None;
    }

    pub fn plan(
        &mut self,
        labels: &Labels,
        panes: &[Pane],
        renderers: &mut HashMap<Id, Renderer>,
        reusable: bool,
    ) -> Option<Patch<'_>> {
        self.first_image = None;
        // Never draw underneath an overlay. Both the grid of labels and
        // their positions and decorations must match the displayed chrome.
        if labels.split_preview.is_some()
            || labels.overlay != 0
            || !labels.foreground.is_empty()
            || panes.is_empty()
        {
            self.invalidate();
            return None;
        }
        let mut ready = reusable && self.panes.len() == panes.len();
        if self.lines != labels.lines || self.decorations != labels.decorations {
            self.lines.clone_from(&labels.lines);
            self.decorations.clone_from(&labels.decorations);
            ready = false;
        }
        // Take a snapshot even for a Vulkan frame. Only one visible
        // rectangle may be changed by a single local presentation.
        self.panes.resize_with(panes.len(), PaneFrame::default);
        let mut change = None;
        for (i, (p, state)) in panes.iter().zip(&mut self.panes).enumerate() {
            let area = p.content;
            let renderer = renderers.get_mut(&p.id).unwrap();
            ready &= state.id == p.id
                && area.x + area.width <= i16::MAX as u32
                && area.y + area.height <= i16::MAX as u32;
            state.id = p.id;
            let empty = ready
                && state
                    .previous
                    .as_ref()
                    .is_some_and(|frame| frame.image_rect().is_none());
            let result = renderer.window_patch(area, &mut state.previous, ready, &mut state.ops);
            if empty && let Some(rect) = state.previous.as_ref().and_then(Presented::image_rect) {
                self.first_image = Some(absolute(area, rect));
            }
            match result {
                Some(_) if state.ops.is_empty() => (),
                Some(bounds) if change.is_none() => change = Some((i, area, bounds)),
                _ => ready = false,
            }
        }
        if !ready {
            return None;
        }
        Some(match change {
            Some((i, area, bounds)) => Patch {
                area,
                bounds,
                ops: &self.panes[i].ops,
            },
            None => Patch {
                area: Rect::EMPTY,
                bounds: Rect::EMPTY,
                ops: &[],
            },
        })
    }
}

pub(super) enum Backend {
    X11(Box<x11::Presenter>),
    Wayland(Box<wayland::Presenter>),
}

impl Backend {
    pub fn name(&self) -> &'static str {
        match self {
            Self::X11(_) => "X11 blit",
            Self::Wayland(_) => "Wayland layer",
        }
    }

    pub fn ready(
        &mut self,
        window: &Window,
        updates: &mut Updates,
    ) -> Result<bool, x11rb::errors::ReplyOrIdError> {
        match self {
            Self::X11(p) => p.ready(updates),
            Self::Wayland(p) => Ok(p.ready(window)),
        }
    }

    pub fn present(
        &mut self,
        window: &Window,
        graphics: &Graphics,
        patch: Patch<'_>,
    ) -> Result<Option<Rect>, x11rb::errors::ReplyOrIdError> {
        if patch.ops.is_empty() {
            return Ok(Some(Rect::EMPTY));
        }
        match self {
            Self::X11(p) => p.present(patch),
            Self::Wayland(p) => {
                graphics.finish();
                Ok(p.present(window, &graphics.device, patch))
            }
        }
    }
}

pub(super) const EDIT_PIXELS: u32 = 65536;

pub(super) fn absolute(area: Rect, r: Rect) -> Rect {
    Rect {
        x: r.x + area.x,
        y: r.y + area.y,
        ..r
    }
}

// Keep only one contiguous run of edits. Gaps, extra rows and large changes
// fall back to the retained GPU grid instead of copying the entire window.
pub(super) struct Edit {
    pub rect: Rect,
    pub pixels: Vec<u32>,
}

impl Edit {
    pub fn apply(old: Option<&Self>, patch: Patch<'_>) -> Option<Self> {
        let mut rect = absolute(patch.area, patch.bounds);
        let mut keep = None;
        if let Some(old) = old {
            let r = old.rect;
            let covered = rect.x <= r.x
                && rect.y <= r.y
                && rect.x + rect.width >= r.x + r.width
                && rect.y + rect.height >= r.y + r.height;
            if !covered {
                if r.y != rect.y
                    || r.height != rect.height
                    || old.pixels.len() == 1
                    || rect.x > r.x + r.width
                    || r.x > rect.x + rect.width
                {
                    return None;
                }
                let end = (r.x + r.width).max(rect.x + rect.width);
                rect.x = rect.x.min(r.x);
                rect.width = end - rect.x;
                keep = Some(old);
            }
        }
        if keep.is_none()
            && let [Blit::Fill(_, color)] = patch.ops
        {
            return Some(Self {
                rect,
                pixels: vec![*color | 0xff000000],
            });
        }
        if rect.width * rect.height > EDIT_PIXELS {
            return None;
        }
        let mut pixels = vec![0u32; (rect.width * rect.height) as usize];
        let mut draw = |r: Rect, color: u32, src: Option<&[u8]>| {
            let count = r.width as usize;
            for y in 0..r.height {
                let offset = ((r.y - rect.y + y) * rect.width + (r.x - rect.x)) as usize;
                let dst = &mut pixels[offset..offset + count];
                if let Some(data) = src {
                    let start = y as usize * count * 4;
                    bytemuck::cast_slice_mut(dst).copy_from_slice(&data[start..start + count * 4]);
                } else {
                    dst.fill(color | 0xff000000);
                }
            }
        };
        if let Some(old) = keep {
            draw(old.rect, 0, Some(bytemuck::cast_slice(&old.pixels)));
        }
        for op in patch.ops {
            match op {
                Blit::Fill(r, color) => draw(absolute(patch.area, *r), *color, None),
                Blit::Pixels(r, data) => draw(absolute(patch.area, *r), 0, Some(data)),
                Blit::Copy { .. } => return None,
            }
        }
        Some(Self { rect, pixels })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: 20,
        y: 15,
        width: 160,
        height: 50,
    };
    const CELL: Rect = Rect {
        x: 2,
        y: 4,
        width: 2,
        height: 2,
    };

    #[test]
    fn overlapping_edits_preserve_both_ends_and_replace_the_caret() {
        let glyph = Blit::Pixels(CELL, bytemuck::cast_slice(&[1u32, 2, 3, 4]).into());
        let next = Rect { x: 4, ..CELL };
        let beam = Rect { width: 1, ..next };
        let left = Edit::apply(
            None,
            Patch {
                area: AREA,
                bounds: Rect { width: 4, ..CELL },
                ops: &[glyph, Blit::Fill(next, 12), Blit::Fill(beam, 7)],
            },
        )
        .unwrap();
        assert_eq!(
            left.rect,
            Rect {
                x: 22,
                y: 19,
                width: 4,
                height: 2
            }
        );
        let fill = 0xff000000;
        assert_eq!(
            left.pixels,
            [1, 2, fill + 7, fill + 12, 3, 4, fill + 7, fill + 12]
        );
        let right = Edit::apply(
            Some(&left),
            Patch {
                area: AREA,
                bounds: Rect { width: 4, ..next },
                ops: &[Blit::Fill(next, 11), Blit::Fill(Rect { x: 6, ..next }, 9)],
            },
        )
        .unwrap();
        assert_eq!(
            right.pixels,
            [
                1,
                2,
                fill + 11,
                fill + 11,
                fill + 9,
                fill + 9,
                3,
                4,
                fill + 11,
                fill + 11,
                fill + 9,
                fill + 9
            ]
        );
        let erased = Edit::apply(
            Some(&right),
            Patch {
                area: AREA,
                bounds: next,
                ops: &[Blit::Fill(next, 0)],
            },
        )
        .unwrap();
        assert_eq!(
            erased.pixels,
            [
                1,
                2,
                fill,
                fill,
                fill + 9,
                fill + 9,
                3,
                4,
                fill,
                fill,
                fill + 9,
                fill + 9
            ]
        );
    }

    #[test]
    fn edits_never_cover_unknown_gaps_or_sample_missing_pixels() {
        let old = Edit {
            rect: absolute(AREA, CELL),
            pixels: vec![8; 4],
        };
        for bounds in [Rect { x: 5, ..CELL }, Rect { y: 8, ..CELL }] {
            assert!(
                Edit::apply(
                    Some(&old),
                    Patch {
                        area: AREA,
                        bounds,
                        ops: &[Blit::Fill(bounds, 0)]
                    }
                )
                .is_none()
            );
        }
        assert!(
            Edit::apply(
                None,
                Patch {
                    area: AREA,
                    bounds: CELL,
                    ops: &[Blit::Copy {
                        from: Rect { x: 12, ..CELL },
                        x: CELL.x,
                        y: CELL.y
                    }]
                }
            )
            .is_none()
        );
        let all = Rect { x: 0, y: 0, ..AREA };
        let solid = Edit::apply(
            Some(&old),
            Patch {
                area: AREA,
                bounds: all,
                ops: &[Blit::Fill(all, 0x123456)],
            },
        )
        .unwrap();
        assert_eq!(solid.rect, AREA);
        assert_eq!(solid.pixels, [0xff123456]);
        assert!(
            Edit::apply(
                Some(&solid),
                Patch {
                    area: AREA,
                    bounds: CELL,
                    ops: &[Blit::Fill(CELL, 0)]
                }
            )
            .is_none()
        );
    }
}
