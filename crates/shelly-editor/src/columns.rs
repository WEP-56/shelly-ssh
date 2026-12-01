//! Sparse long-line column checkpoints. Chunk boundaries retain Winc's emoji
//! context and the absolute tab column; cursor movement reuses the same map.
use ropey::RopeSlice;
use std::collections::VecDeque;
use winc_core::text::Behind;

const LONG_LINE: usize = 4096;
const CACHED_LINES: usize = 64;

#[derive(Debug, Clone, Copy, Default)]
struct Point {
    col: usize,
    cell: usize,
    behind: Behind,
}

#[derive(Debug)]
struct LineMap {
    line: usize,
    points: Vec<Point>,
}

#[derive(Debug, Default)]
pub(crate) struct Columns {
    version: u64,
    lines: VecDeque<LineMap>,
}

impl Columns {
    /// Called by the document download/decoding worker before the UI sees it.
    pub fn prepare(&mut self, text: &ropey::Rope) {
        let mut warmed = 0;
        for (line, content) in text.lines().enumerate() {
            if content.len_chars() > LONG_LINE {
                let content = winc_core::text::line_slice(text, line);
                self.col_to_cell(0, line, content, content.len_chars());
                warmed += 1;
                if warmed == CACHED_LINES {
                    break;
                }
            }
        }
    }
    pub fn invalidate_from(&mut self, version: u64, line: usize, col: usize) {
        self.version = version;
        self.lines.retain_mut(|entry| {
            if entry.line > line {
                return false;
            }
            if entry.line == line {
                let keep = entry.points.partition_point(|point| point.col <= col);
                entry.points.truncate(keep.max(1));
            }
            true
        });
    }
    fn line(&mut self, version: u64, line: usize) -> &mut LineMap {
        if self.version != version {
            self.lines.clear();
            self.version = version;
        }
        let at = self.lines.iter().position(|entry| entry.line == line);
        if let Some(at) = at {
            let entry = self.lines.remove(at).unwrap();
            self.lines.push_back(entry);
        } else {
            if self.lines.len() == CACHED_LINES {
                self.lines.pop_front();
            }
            self.lines.push_back(LineMap {
                line,
                points: vec![Point::default()],
            });
        }
        self.lines.back_mut().unwrap()
    }

    pub fn col_to_cell(
        &mut self,
        version: u64,
        line: usize,
        slice: RopeSlice<'_>,
        col: usize,
    ) -> usize {
        let col = col.min(slice.len_chars());
        if slice.len_chars() <= LONG_LINE {
            return winc_core::text::col_to_cell(slice, col, 4);
        }
        let map = self.line(version, line);
        map.extend(slice, |point| point.col < col);
        let mut p = map.points[map.points.partition_point(|point| point.col <= col) - 1];
        let chars = slice.slice(p.col..col);
        for c in chars.chars() {
            p.cell += p.behind.cells(c, p.cell, 4);
        }
        p.cell
    }

    pub fn cell_to_col(
        &mut self,
        version: u64,
        line: usize,
        slice: RopeSlice<'_>,
        cell: usize,
    ) -> usize {
        if slice.len_chars() <= LONG_LINE {
            return winc_core::text::cell_to_col(slice, cell, 4);
        }
        let map = self.line(version, line);
        map.extend(slice, |point| point.cell <= cell);
        let mut p = map.points[map.points.partition_point(|point| point.cell <= cell) - 1];
        for (offset, c) in slice.slice(p.col..).chars().enumerate() {
            let width = p.behind.cells(c, p.cell, 4);
            if p.cell + width > cell {
                return p.col + offset + usize::from(cell - p.cell > width / 2);
            }
            p.cell += width;
        }
        slice.len_chars()
    }
}

impl LineMap {
    fn extend(&mut self, slice: RopeSlice<'_>, needs_more: impl Fn(Point) -> bool) {
        let mut p = *self.points.last().unwrap();
        if !needs_more(p) || p.col == slice.len_chars() {
            return;
        }
        for chunk in slice.slice(p.col..).chunks() {
            for c in chunk.chars() {
                p.cell += p.behind.cells(c, p.cell, 4);
                p.col += 1;
            }
            self.points.push(p);
            if !needs_more(p) {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ropey::Rope;

    #[test]
    fn checkpoints_match_winc_through_tabs_combining_marks_and_emoji() {
        let raw = format!(
            "{}{}{}",
            "x".repeat(4094),
            "a\t中e\u{301}👩‍💻🇨🇳1️⃣ ".repeat(600),
            "\u{301}".repeat(2200)
        );
        let rope = Rope::from_str(&raw);
        let slice = rope.slice(..);
        let mut cache = Columns::default();
        for col in (0..=slice.len_chars())
            .step_by(97)
            .chain([slice.len_chars(), 4096, 4200, 0])
        {
            assert_eq!(
                cache.col_to_cell(0, 0, slice, col),
                winc_core::text::col_to_cell(slice, col, 4),
                "col={col}"
            );
        }
        let cells = cache.col_to_cell(0, 0, slice, slice.len_chars());
        for cell in (0..=cells).step_by(53).chain([cells, cells + 1, 0, 4097]) {
            assert_eq!(
                cache.cell_to_col(0, 0, slice, cell),
                winc_core::text::cell_to_col(slice, cell, 4),
                "cell={cell}"
            );
        }
        let changed = Rope::from_str(&"中\t".repeat(5000));
        assert_eq!(
            cache.col_to_cell(1, 0, changed.slice(..), 5999),
            winc_core::text::col_to_cell(changed.slice(..), 5999, 4)
        );
        assert_eq!(
            cache.col_to_cell(0, 0, slice, 6000),
            winc_core::text::col_to_cell(slice, 6000, 4)
        );
        for line in 0..100 {
            cache.col_to_cell(0, line, slice, 5000);
        }
        assert_eq!(cache.lines.len(), CACHED_LINES);
    }

    #[test]
    fn edited_suffix_keeps_prefix_checkpoints_and_invalidates_changed_lines() {
        let mut rope = Rope::from_str(&"a中\t👩‍💻 ".repeat(3000));
        let mut cache = Columns::default();
        let end = rope.len_chars();
        cache.col_to_cell(0, 0, rope.slice(..), end);
        let points = cache.lines[0].points.len();
        let at = end * 4 / 5;
        rope.insert(at, "\t中文");
        cache.invalidate_from(1, 0, at);
        assert!(cache.lines[0].points.len() > points / 2);
        for col in [at - 10, at, at + 2, rope.len_chars()] {
            assert_eq!(
                cache.col_to_cell(1, 0, rope.slice(..), col),
                winc_core::text::col_to_cell(rope.slice(..), col, 4)
            );
        }
        cache.col_to_cell(1, 1, rope.slice(..), end);
        cache.invalidate_from(2, 0, 0);
        assert_eq!(cache.lines.len(), 1);
        assert_eq!(cache.lines[0].points.len(), 1);
    }
}
