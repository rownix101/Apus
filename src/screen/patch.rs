//! Reuse completed window pixels for small edits and translations. Coordinates
//! are pane-local. A patch must produce every pixel in its bounding box from
//! the old frame, independently of the order of overlapping sources.
use super::{Rect, Screen, Word};
use crate::CellSize;
use alacritty_terminal::term::graphics::Raster;
use std::sync::{Arc, Weak};

pub(crate) struct Sprite {
    pub image: Weak<Raster>,
    pub source: [u32; 4],
    pub rect: Rect,
}

pub struct Presented {
    area: Rect,
    cell: CellSize,
    top: u32,
    cursor: Option<Rect>,
    sprite: Option<Sprite>,
}

impl Presented {
    pub fn image_rect(&self) -> Option<Rect> {
        self.sprite.as_ref().map(|s| s.rect)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Blit {
    Fill(Rect, u32),
    Pixels(Rect, Arc<[u8]>),
    Copy { from: Rect, x: u32, y: u32 },
}

impl Rect {
    pub const EMPTY: Self = Self {
        x: 0,
        y: 0,
        width: 0,
        height: 0,
    };

    fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }

    fn intersects(self, other: Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

impl Screen {
    pub(crate) fn frame(&self, area: Rect, sprite: Option<Sprite>) -> Option<Presented> {
        let v = self.view;
        let cell = v.cell;
        if v.skip != 0
            || self.fading()
            || v.cols as u32 * cell.width() > area.width
            || self.height() > area.height
        {
            return None;
        }
        let cursor = if let Some([x, y]) = v.cursor {
            if x < 0.
                || y < 0.
                || x % cell.width() as f32 != 0.
                || y % cell.height() as f32 != 0.
                || x as usize >= v.cols * cell.width() as usize
                || y as u32 >= self.height()
            {
                return None;
            }
            Some(Rect {
                x: x as u32,
                y: y as u32,
                width: 2,
                height: cell.height(),
            })
        } else {
            None
        };
        Some(Presented {
            area,
            cell,
            top: self.top(),
            cursor,
            sprite,
        })
    }

    fn visible_row(&self, row: usize) -> &[Word] {
        let v = self.view;
        let start = (self.head + row) % (v.rows + 1) * v.cols;
        &self.raw[start..start + v.cols]
    }

    // The sprite has already been composited, including its translucent edges.
    // Moving those pixels is exact only over the same flat background.
    fn backdrop(&self, rect: Rect) -> Option<u32> {
        let v = self.view;
        let w = v.cell.width();
        let h = v.cell.height();
        let cols = (rect.x / w) as usize..(rect.x + rect.width).div_ceil(w) as usize;
        let rows = (rect.y / h) as usize..(rect.y + rect.height).div_ceil(h) as usize;
        if cols.end > v.cols || rows.end > v.rows {
            return None;
        }
        let bg = self.visible_row(rows.start)[cols.start][2];
        rows.into_iter()
            .all(|y| {
                self.visible_row(y)[cols.clone()]
                    .iter()
                    .all(|&[ch, _, color, flags]| ch == 32 && color == bg && flags == 0)
            })
            .then_some(bg)
    }

    pub(crate) fn patch(
        &self,
        old: &Presented,
        new: &Presented,
        ops: &mut Vec<Blit>,
        glyph: impl Fn(Word) -> Option<Arc<[u8]>>,
    ) -> Option<Rect> {
        ops.clear();
        if old.area != new.area || old.cell != new.cell {
            return None;
        }
        if self.dense()
            && new.sprite.is_none()
            && let Some(bg) = self.solid_background(new.area)
        {
            let full = Rect {
                x: 0,
                y: 0,
                ..new.area
            };
            ops.push(Blit::Fill(full, bg));
            return Some(full);
        }
        if old.top != new.top {
            return None;
        }
        let stationary = match (&old.sprite, &new.sprite) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                if !a.image.ptr_eq(&b.image)
                    || a.source != b.source
                    || a.rect.width != b.rect.width
                    || a.rect.height != b.rect.height
                {
                    return None;
                }
                a.rect == b.rect
            }
            (None, Some(_)) => return None,
            (Some(_), None) => false,
        };
        if stationary {
            if self.rects.is_empty() && old.cursor == new.cursor {
                // No visible change, e.g. a partial PTY image transfer.
                return Some(Rect::EMPTY);
            }
            return self.edit(old, new, ops, glyph);
        }

        if !self.rects.is_empty() || old.cursor != new.cursor {
            return None;
        }
        let from = old.sprite.as_ref()?.rect;
        let to = new.sprite.as_ref().map(|s| s.rect);
        let bounds = to.map_or(from, |r| from.union(r));
        let caret = |r| new.cursor.is_some_and(|c| c.intersects(r));
        if !caret(bounds)
            && let Some(bg) = self.backdrop(bounds)
        {
            ops.push(Blit::Fill(bounds, bg));
        } else {
            // Text or a caret in the gap between two placements must survive.
            let to = to?;
            let bg = self.backdrop(from)?;
            if caret(from) || caret(to) || self.backdrop(to)? != bg {
                return None;
            }
            ops.push(Blit::Copy {
                from: bounds,
                x: bounds.x,
                y: bounds.y,
            });
            ops.push(Blit::Fill(from, bg));
        }
        if let Some(to) = to {
            ops.push(Blit::Copy {
                from,
                x: to.x,
                y: to.y,
            });
        }
        Some(bounds)
    }

    fn edit(
        &self,
        old: &Presented,
        new: &Presented,
        ops: &mut Vec<Blit>,
        glyph: impl Fn(Word) -> Option<Arc<[u8]>>,
    ) -> Option<Rect> {
        let cell = new.cell;
        let (w, h) = (cell.width(), cell.height());
        let ring = self.height() + h;
        let mut damage = None::<Rect>;
        for r in &self.rects {
            let y = (r.y + ring - new.top) % ring;
            if y + r.height > self.height() {
                return None;
            }
            let x = r.x / w * w;
            let rect = Rect {
                x,
                y,
                width: (r.x + r.width).div_ceil(w) * w - x,
                height: r.height,
            };
            damage = Some(damage.map_or(rect, |prev| prev.union(rect)));
        }
        let bounds = damage?;
        // Keep the work bounded. Larger updates belong on the atlas renderer.
        if bounds.width / w * (bounds.height / h) > 16
            || new
                .sprite
                .as_ref()
                .is_some_and(|s| s.rect.intersects(bounds))
        {
            return None;
        }
        for row in bounds.y / h..(bounds.y + bounds.height) / h {
            for col in bounds.x / w..(bounds.x + bounds.width) / w {
                let rect = Rect {
                    x: col * w,
                    y: row * h,
                    width: w,
                    height: h,
                };
                let word = self.visible_row(row as usize)[col as usize];
                if matches!(word, [32, _, _, 0]) {
                    ops.push(Blit::Fill(rect, word[2]));
                } else if let Some(pixels) = glyph(word) {
                    ops.push(Blit::Pixels(rect, pixels));
                } else {
                    // Outside the damage box the previous frame still contains
                    // these exact glyphs, colours and style bits.
                    let from = self.find_tile(word, bounds, old)?;
                    ops.push(Blit::Copy {
                        from,
                        x: rect.x,
                        y: rect.y,
                    });
                }
                if let Some(c) = new.cursor
                    && rect.intersects(c)
                {
                    ops.push(Blit::Fill(c, word[1]));
                }
            }
        }
        Some(bounds)
    }

    fn find_tile(&self, word: Word, exclude: Rect, old: &Presented) -> Option<Rect> {
        let v = self.view;
        let (width, height) = (v.cell.width(), v.cell.height());
        // This is a fallback for uncached glyphs. Avoid scanning an entire
        // maximized terminal for each tile of a small edit.
        for row in 0..v.rows.min(4096 / v.cols) {
            for (col, &other) in self.visible_row(row).iter().enumerate() {
                if other == word {
                    let r = Rect {
                        x: col as u32 * width,
                        y: row as u32 * height,
                        width,
                        height,
                    };
                    if !exclude.intersects(r)
                        && !old.cursor.is_some_and(|c| c.intersects(r))
                        && !old.sprite.as_ref().is_some_and(|s| s.rect.intersects(r))
                    {
                        return Some(r);
                    }
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::View;

    const AREA: Rect = Rect {
        x: 10,
        y: 32,
        width: 60,
        height: 66,
    };
    const BLANK: Word = [32, 0xffddcc, 0x112233, 0];

    fn wrapped() -> Screen {
        Screen {
            view: View {
                cols: 6,
                rows: 3,
                ..View::default()
            },
            head: 3,
            raw: vec![BLANK; 24],
            ..Default::default()
        }
    }

    #[test]
    fn caret_and_glyph_edits_cross_the_physical_row_seam() {
        let mut screen = wrapped();
        screen.view.cursor = Some([10., 22.]);
        let old = screen.frame(AREA, None).unwrap();
        let glyph = [65, 0xffddcc, 0x112233, 0];
        // Physical row 0 is visible row 1. The clean source is in row 0.
        screen.raw[1] = glyph;
        screen.raw[18] = glyph;
        screen.view.cursor = Some([20., 22.]);
        screen.rects.push(Rect {
            x: 10,
            y: 0,
            width: 12,
            height: 22,
        });
        let new = screen.frame(AREA, None).unwrap();
        let mut ops = Vec::new();
        let patch = screen.patch(&old, &new, &mut ops, |_| None).unwrap();
        assert_eq!(
            patch,
            Rect {
                x: 10,
                y: 22,
                width: 20,
                height: 22
            }
        );
        let from = Rect {
            x: 0,
            y: 0,
            width: 10,
            height: 22,
        };
        assert_eq!(
            ops,
            [
                Blit::Copy { from, x: 10, y: 22 },
                Blit::Fill(
                    Rect {
                        x: 20,
                        y: 22,
                        ..from
                    },
                    BLANK[2]
                ),
                Blit::Fill(new.cursor.unwrap(), BLANK[1]),
            ]
        );
        // A different style is not a safe substitute for the inserted tile.
        screen.raw[18][3] = 4;
        assert!(screen.patch(&old, &new, &mut ops, |_| None).is_none());
        let pixels: Arc<[u8]> = vec![0; 10 * 22 * 4].into();
        screen
            .patch(&old, &new, &mut ops, |w| {
                (w == glyph).then(|| pixels.clone())
            })
            .unwrap();
        assert_eq!(
            ops[0],
            Blit::Pixels(
                Rect {
                    x: 10,
                    y: 22,
                    ..from
                },
                pixels
            )
        );
    }

    #[test]
    fn sprite_translation_requires_the_same_source_and_flat_uncovered_pixels() {
        let mut screen = wrapped();
        let frame = |x| {
            screen
                .frame(
                    AREA,
                    Some(Sprite {
                        image: Weak::new(),
                        source: [0, 0, 6, 4],
                        rect: Rect {
                            x,
                            y: 2,
                            width: 24,
                            height: 27,
                        },
                    }),
                )
                .unwrap()
        };
        let old = frame(2);
        let mut new = frame(12);
        let mut ops = Vec::new();
        let expected = Rect {
            x: 2,
            y: 2,
            width: 34,
            height: 27,
        };
        assert_eq!(screen.patch(&old, &new, &mut ops, |_| None), Some(expected));
        assert_eq!(
            ops,
            [
                Blit::Fill(expected, BLANK[2]),
                Blit::Copy {
                    from: old.sprite.as_ref().unwrap().rect,
                    x: 12,
                    y: 2
                },
            ]
        );
        assert!(screen.patch(&new, &new, &mut ops, |_| None).is_some());
        assert!(ops.is_empty());
        // Check both corners of the union even when they are in different ring rows.
        for i in [18, 3] {
            screen.raw[i][2] += 1;
            assert!(screen.patch(&old, &new, &mut ops, |_| None).is_none());
            screen.raw[i] = BLANK;
        }
        screen.raw[18][0] = 65;
        assert!(screen.patch(&old, &new, &mut ops, |_| None).is_none());
        screen.raw[18] = BLANK;
        new.sprite.as_mut().unwrap().source[0] += 1;
        assert!(screen.patch(&old, &new, &mut ops, |_| None).is_none());
    }

    #[test]
    fn reject_animated_clipped_or_reconfigured_frames() {
        let mut screen = wrapped();
        let old = screen.frame(AREA, None).unwrap();
        let new = screen.frame(Rect { x: 0, ..AREA }, None).unwrap();
        assert!(
            screen
                .patch(&old, &new, &mut Vec::new(), |_| None)
                .is_none()
        );
        assert!(screen.frame(Rect { height: 65, ..AREA }, None).is_none());
        screen.view.skip = 1;
        assert!(screen.frame(AREA, None).is_none());
        screen.view.skip = 0;
        screen.view.cursor = Some([1.5, 0.]);
        assert!(screen.frame(AREA, None).is_none());
        screen.view.cursor = None;
        screen.fade = 1 << 16;
        assert!(screen.frame(AREA, None).is_none());
    }
}
