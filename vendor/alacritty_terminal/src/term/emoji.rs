//! Bounded cache for independent two-column emoji in fresh cells. A cached
//! suffix contains only codepoints, never a hyperlink or other style data.
use std::cell::RefCell;
use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::cell::{Cell, CellExtra, Flags};
use crate::grid::Row;
use crate::index::Column;

struct Entry {
    base: char,
    suffix: String,
    extra: Arc<CellExtra>,
}

// Keep several variants per bucket, e.g. professions with the same base.
// Exact suffix comparisons, not the hash, decide whether an entry matches.
type Bucket = [Option<Entry>; 4];

thread_local! {
    static CACHE: RefCell<[Bucket; 64]> =
        const { RefCell::new([const { [const { None }; 4] }; 64]) };
}

// Only the base just written in this run is eligible. Edits, further
// extensions of a composed cell and widening at the margin stay scalar.
#[inline(never)]
pub(super) fn join<'a>(
    row: &mut Row<Cell>,
    col: Column,
    text: &'a str,
    offset: usize,
) -> Option<(Column, &'a str)> {
    let wide = row[col - 1].flags.contains(Flags::WIDE_CHAR_SPACER);
    let lead = if wide { col - 2 } else { col - 1 };
    if row[lead].extra.is_some() || lead.0 + 2 > row.len() {
        return None;
    }
    let base = row[lead].c;
    let rest = &text[offset..];
    let first = rest.chars().next()?;
    let key = (base as usize ^ (first as usize * 17)) % 64;
    CACHE.with_borrow_mut(|cache| {
        let bucket = &mut cache[key];
        let hit = bucket
            .iter()
            .flatten()
            .find(|e| e.base == base && rest.starts_with(&e.suffix));
        let entry = match hit {
            Some(entry) => entry,
            None => {
                let entry = build(base, &text[offset - base.len_utf8()..])?;
                bucket.rotate_right(1);
                bucket[0].insert(entry)
            }
        };
        let cell = &mut row[lead];
        cell.extra = Some(entry.extra.clone());
        if !wide {
            let spacer = Cell {
                c: ' ',
                fg: cell.fg,
                bg: cell.bg,
                flags: cell.flags | Flags::WIDE_CHAR_SPACER,
                extra: None,
            };
            cell.flags.insert(Flags::WIDE_CHAR);
            row[col] = spacer;
        }
        Some((lead, &rest[entry.suffix.len()..]))
    })
}

#[inline]
pub(super) fn regional(c: char) -> bool {
    matches!(c as u32, 0x1f1e6..=0x1f1ff)
}

#[inline]
pub(super) fn candidate(base: char, previous: Option<char>, c: char) -> bool {
    (regional(base) && regional(c))
        || matches!(c as u32, 0xfe0f | 0x20e3 | 0x1f3fb..=0x1f3ff)
        || previous == Some('\u{200d}')
}

// Validate each prefix that would extend the base in scalar input. An
// incomplete joiner is left for input() to retain across PTY reads.
#[cold]
fn build(base: char, text: &str) -> Option<Entry> {
    let rest = &text[base.len_utf8()..];
    let mut accepted = 0;
    let mut previous = None;
    for (i, c) in rest.char_indices().take(32) {
        if c != '\u{200d}' {
            if (c as u32) < 0x2000 || !candidate(base, previous, c) {
                break;
            }
            let end = i + c.len_utf8();
            let cluster = &text[..base.len_utf8() + end];
            if cluster.graphemes(true).nth(1).is_none() && cluster.width() == 2 {
                accepted = end;
            } else if c.width() != Some(0) {
                break;
            }
        }
        previous = Some(c);
    }
    if accepted == 0 {
        return None;
    }
    let suffix = &rest[..accepted];
    Some(Entry {
        base,
        suffix: suffix.to_owned(),
        extra: CellExtra::from_suffix(suffix),
    })
}
