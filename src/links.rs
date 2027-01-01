use alacritty_terminal::{
    grid::{Dimensions, Grid},
    index::{Boundary, Column, Point},
    term::cell::{Cell, Flags},
};
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    pub start: Point,
    pub end: Point,
}

impl Link {
    pub fn waves(
        &self,
        content: apus::Rect,
        cell: apus::CellSize,
        cols: usize,
        offset: i32,
        skip: u32,
    ) -> Vec<apus::Rect> {
        let mut waves = Vec::new();
        let h = cell.height();
        let first = self.start.line.0.max(-offset);
        let last = self.end.line.0.min((content.height / h) as i32 - offset);
        for row in first..=last {
            let bottom = (row + offset + 1) as u32 * h;
            if bottom < skip + 4 || bottom > content.height + skip {
                continue;
            }
            let from = if row == self.start.line.0 {
                self.start.column.0
            } else {
                0
            };
            let to = if row == self.end.line.0 {
                self.end.column.0 + 1
            } else {
                cols
            };
            waves.push(apus::Rect {
                x: content.x + from as u32 * cell.width(),
                y: content.y + bottom - skip - 4,
                width: (to - from) as u32 * cell.width(),
                height: 4,
            });
        }
        waves
    }
}

fn web_url(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once("://") else {
        return false;
    };
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.split(['/', '?', '#']).next().unwrap().is_empty()
        && !text
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}

fn delimiter(cell: &Cell) -> bool {
    !cell
        .flags
        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        && (cell.c.is_whitespace() || "<>\"'`，。！？；、【】“”‘’（）".contains(cell.c))
}

// Only cross soft wraps. Bound work on very long lines while holding the PTY lock.
pub fn at(grid: &Grid<Cell>, mut hit: Point) -> Option<Link> {
    if grid[hit].flags.contains(Flags::WIDE_CHAR_SPACER) {
        hit = hit.sub(grid, Boundary::Grid, 1);
    }
    if let Some(link) = grid[hit].hyperlink() {
        if !web_url(link.uri()) {
            return None;
        }
        let mut start = hit;
        let mut end = hit;
        for _ in 0..8192 {
            let prev = start.sub(grid, Boundary::Grid, 1);
            if prev == start
                || (start.column == Column(0) && !grid[prev].flags.contains(Flags::WRAPLINE))
                || grid[prev].hyperlink().as_ref() != Some(&link)
            {
                break;
            }
            start = prev;
        }
        for _ in 0..8192 {
            let next = end.add(grid, Boundary::Grid, 1);
            if next == end
                || (next.column == Column(0) && !grid[end].flags.contains(Flags::WRAPLINE))
                || grid[next].hyperlink().as_ref() != Some(&link)
            {
                break;
            }
            end = next;
        }
        return Some(Link {
            url: link.uri().to_owned(),
            start,
            end,
        });
    }
    if delimiter(&grid[hit]) {
        return None;
    }
    let mut p = hit;
    // Most cells aren't links. Avoid allocating strings and position maps
    // unless a scheme could start at or before the hovered cell.
    let mut possible = matches!(grid[p].c, 'h' | 'H');
    for _ in 0..8192 {
        let prev = p.sub(grid, Boundary::Grid, 1);
        if prev == p
            || (p.column == Column(0) && !grid[prev].flags.contains(Flags::WRAPLINE))
            || delimiter(&grid[prev])
        {
            break;
        }
        p = prev;
        possible |= matches!(grid[p].c, 'h' | 'H');
    }
    if !possible {
        return None;
    }
    let mut word = String::new();
    let mut clicked = None;
    let mut positions = Vec::new();
    for _ in 0..8192 {
        let cell = &grid[p];
        if delimiter(cell) {
            break;
        }
        if p == hit {
            clicked = Some(word.len());
        }
        if !cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            positions.push((word.len(), p));
            word.push(cell.c);
            word.extend(cell.zerowidth().unwrap_or_default());
        }
        if p.column == grid.last_column() && !cell.flags.contains(Flags::WRAPLINE) {
            break;
        }
        let next = p.add(grid, Boundary::Grid, 1);
        if next == p {
            break;
        }
        p = next;
    }
    if word.len() >= 8192 {
        return None;
    }
    let clicked = clicked?;
    let lower = word.to_ascii_lowercase();
    let scheme = |s: &str| s.starts_with("http://") || s.starts_with("https://");
    // A scheme inside a query or path belongs to the outer URL. Only start
    // another candidate after a real boundary, including Markdown's ](.
    let mut consumed = 0;
    let (start, url) = lower.match_indices("http").find_map(|(i, _)| {
        if i < consumed
            || i > clicked
            || !scheme(&lower[i..])
            || lower[..i].ends_with(|c: char| c.is_ascii_alphanumeric())
        {
            return None;
        }
        let mut depth = [0usize; 3];
        let mut end = word.len();
        for (j, c) in word[i..].char_indices() {
            let pos = i + j;
            match c {
                '(' => depth[0] += 1,
                '[' => depth[1] += 1,
                '{' => depth[2] += 1,
                ')' | ']' | '}' => {
                    let count = &mut depth[match c {
                        ')' => 0,
                        ']' => 1,
                        _ => 2,
                    }];
                    if *count == 0 {
                        end = pos;
                        break;
                    }
                    *count -= 1;
                }
                ',' | ';' if scheme(&lower[pos + 1..]) => {
                    end = pos;
                    break;
                }
                _ => (),
            }
        }
        consumed = end;
        let url = word[i..end].trim_end_matches(['.', ',', ';', ':', '!', '?']);
        (clicked < i + url.len() && web_url(url)).then_some((i, url))
    })?;
    let first = positions.iter().find(|(i, _)| *i == start)?.1;
    let mut end = positions
        .iter()
        .rev()
        .find(|(i, _)| *i < start + url.len())?
        .1;
    if grid[end].flags.contains(Flags::WIDE_CHAR) {
        end = end.add(grid, Boundary::Grid, 1);
    }
    Some(Link {
        url: url.to_owned(),
        start: first,
        end,
    })
}

pub fn open(url: String) {
    std::thread::spawn(move || {
        match Command::new("xdg-open")
            .arg(url)
            .stdin(Stdio::null())
            .status()
        {
            Ok(status) if status.success() => (),
            Ok(status) => eprintln!(
                "Apus: {} (xdg-open): {status}",
                apus::config::messages().link_error
            ),
            Err(err) => eprintln!(
                "Apus: {} (xdg-open): {err}",
                apus::config::messages().link_error
            ),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::{
        Term, event::VoidListener, index::Line, term::test::TermSize, vte::ansi::Processor,
    };

    #[test]
    fn wrapped_link_and_punctuation() {
        let mut term = Term::new(Default::default(), &TermSize::new(12, 4), VoidListener);
        let mut parser: Processor = Default::default();
        parser.advance(&mut term, b"(https://a.io/x(y)).");
        let link = |row, col| at(term.grid(), Point::new(Line(row), Column(col)));
        let found = link(1, 2).unwrap();
        assert_eq!(found.url, "https://a.io/x(y)");
        let waves = found.waves(
            apus::Rect {
                x: 10,
                y: 20,
                width: 120,
                height: 88,
            },
            Default::default(),
            12,
            0,
            0,
        );
        assert_eq!(waves.len(), 2);
        assert_eq!((waves[0].x, waves[0].width, waves[1].width), (20, 110, 60));
        assert_eq!(link(0, 0), None);
        assert_eq!(link(1, 6), None);
    }
    #[test]
    fn adjacent_urls_keep_their_own_boundaries() {
        for (text, first, second) in [
            (
                "[https://a.example](https://b.example)",
                "https://a.example",
                "https://b.example",
            ),
            (
                "https://a.io/x(y),https://b.io/z",
                "https://a.io/x(y)",
                "https://b.io/z",
            ),
            (
                "(https://a.io/x(y))(https://b.io/)",
                "https://a.io/x(y)",
                "https://b.io/",
            ),
            (
                "https://a.io/?next=https://b.io/",
                "https://a.io/?next=https://b.io/",
                "",
            ),
        ] {
            let mut term = Term::new(Default::default(), &TermSize::new(12, 6), VoidListener);
            let mut parser: Processor = Default::default();
            parser.advance(&mut term, text.as_bytes());
            for i in 0..text.len() {
                let expected = [first, second].into_iter().find(|url| {
                    let start = text.find(url).unwrap();
                    (start..start + url.len()).contains(&i)
                });
                let point = Point::new(Line((i / 12) as i32), Column(i % 12));
                assert_eq!(
                    at(term.grid(), point).as_ref().map(|l| l.url.as_str()),
                    expected,
                    "{text} at {i}"
                );
            }
        }
    }

    #[test]
    fn explicit_links_only_open_web_schemes() {
        let mut term = Term::new(Default::default(), &TermSize::new(25, 2), VoidListener);
        let mut parser: Processor = Default::default();
        parser.advance(
            &mut term,
            b"\x1b]8;;https://example.org\x07go\x1b]8;;file:///tmp/test\x07file",
        );
        assert_eq!(
            at(term.grid(), Point::default()).map(|l| l.url).as_deref(),
            Some("https://example.org")
        );
        assert_eq!(at(term.grid(), Point::new(Line(0), Column(3))), None);
    }
}
