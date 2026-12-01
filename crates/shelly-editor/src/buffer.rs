//! Adapt Winc's sequential edit contract to one Rope rebuild for dense batches.
//! History, versions, grouping and memory limits remain owned by Winc.
use ropey::Rope;
use winc_core::text::EditBuffer;

pub(crate) struct Buffer<'a>(pub &'a mut Rope);

impl EditBuffer for Buffer<'_> {
    fn replace(&mut self, start: usize, removed: usize, inserted: &str) {
        self.0.replace(start, removed, inserted);
    }

    fn replace_each(&mut self, changes: &[(usize, usize, &str)]) {
        // Sparse edits share the existing Rope; rebuilding the document only
        // pays off when there are many changes relative to its size.
        if changes.len() >= 256.max(self.0.len_chars() / 512)
            && let Some(ranges) = original_ranges(changes, self.0.len_chars())
        {
            let raw = self.0.to_string();
            let ascii = raw.is_ascii();
            let mut output = String::with_capacity(raw.len());
            let (mut char_at, mut byte_at) = (0, 0);
            for (start, removed, inserted) in ranges {
                let from = advance(&raw, byte_at, start - char_at, ascii);
                let to = advance(&raw, from, removed, ascii);
                output.push_str(&raw[byte_at..from]);
                output.push_str(inserted);
                (char_at, byte_at) = (start + removed, to);
            }
            output.push_str(&raw[byte_at..]);
            *self.0 = Rope::from_str(&output);
        } else {
            for &(start, removed, inserted) in changes {
                self.replace(start, removed, inserted);
            }
        }
    }
}

fn advance(raw: &str, at: usize, count: usize, ascii: bool) -> usize {
    if ascii {
        at + count
    } else {
        at + raw[at..]
            .char_indices()
            .nth(count)
            .map_or(raw.len() - at, |(byte, _)| byte)
    }
}

/// Convert non-overlapping monotonic edits into original-document coordinates.
/// Undo supplies ascending positions measured *after* each preceding reversal;
/// redo supplies descending positions. Other transaction shapes use Winc's
/// sequential implementation, including grouped edits that touch each other.
fn original_ranges<'a>(
    changes: &[(usize, usize, &'a str)],
    chars: usize,
) -> Option<Vec<(usize, usize, &'a str)>> {
    let descending = changes
        .windows(2)
        .all(|p| p[1].0.checked_add(p[1].1).is_some_and(|end| end <= p[0].0));
    if descending {
        return changes
            .iter()
            .all(|&(start, removed, _)| start.checked_add(removed).is_some_and(|end| end <= chars))
            .then(|| changes.iter().rev().copied().collect());
    }
    let mut result = Vec::with_capacity(changes.len());
    let (mut delta, mut end) = (0isize, 0usize);
    for &(start, removed, inserted) in changes {
        let original = start.checked_add_signed(-delta)?;
        if original < end {
            return None;
        }
        end = original.checked_add(removed)?;
        if end > chars {
            return None;
        }
        result.push((original, removed, inserted));
        delta += inserted.chars().count() as isize - removed as isize;
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use winc_core::{Change, EditKind, History, Selection, Transaction};

    #[test]
    fn unicode_batches_undo_redo_and_saved_versions_match_sequential_rope_edits() {
        let original = Rope::from_str(&"a中e\u{301}👩‍💻\t\n".repeat(800));
        for replacement in ["", "長い\n文字列", "x", "\t"] {
            let changes: Vec<_> = (0..800)
                .rev()
                .map(|line| Change {
                    start: original.line_to_char(line) + 1,
                    removed: "中e\u{301}".into(),
                    inserted: replacement.into(),
                })
                .collect();
            let transaction = Transaction::new(
                changes,
                Selection::new(1, 5),
                Selection::point(0),
                EditKind::Other,
            );
            let mut slow = original.clone();
            let mut fast = original.clone();
            transaction.apply(&mut slow);
            transaction.apply(&mut Buffer(&mut fast));
            assert_eq!(fast, slow);
            let mut a = History::default();
            let mut b = History::default();
            a.push(transaction.clone());
            b.push(transaction);
            a.mark_saved();
            b.mark_saved();
            for _ in 0..3 {
                assert_eq!(a.undo(&mut slow), b.undo(&mut Buffer(&mut fast)));
                assert_eq!(fast, original);
                assert_eq!(a.version(), b.version());
                assert!(a.is_dirty() && b.is_dirty());
                assert_eq!(a.redo(&mut slow), b.redo(&mut Buffer(&mut fast)));
                assert_eq!(fast, slow);
                assert!(!a.is_dirty() && !b.is_dirty());
            }
        }
    }

    #[test]
    fn overlapping_and_grouped_coordinates_keep_sequential_semantics() {
        let mut slow = Rope::from_str("abcdef");
        let mut fast = slow.clone();
        let changes: Vec<_> = (0..300)
            .flat_map(|_| [(1, 2, "123"), (2, 2, "bc"), (1, 1, "")])
            .collect();
        slow.replace_each(&changes);
        Buffer(&mut fast).replace_each(&changes);
        assert_eq!(fast, slow);
        let changes = vec![(0, 0, "中"); 300];
        slow.replace_each(&changes);
        Buffer(&mut fast).replace_each(&changes);
        assert_eq!(fast, slow);
    }

    #[test]
    #[ignore = "manual dense batch benchmark against the unchanged Winc Rope implementation"]
    fn profile_dense_history_against_winc() {
        use std::time::Instant;
        for (label, unit) in [
            (
                "ascii",
                "needlexxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx\n",
            ),
            ("unicode", "needle中👩‍💻e\u{301}\t\n"),
        ] {
            let original = Rope::from_str(&unit.repeat(100_000));
            let changes = (0..100_000)
                .rev()
                .map(|line| Change {
                    start: original.line_to_char(line),
                    removed: "needle".into(),
                    inserted: "changed".into(),
                })
                .collect();
            let tx = Transaction::new(
                changes,
                Selection::point(0),
                Selection::point(0),
                EditKind::Other,
            );
            for fast in [false, true] {
                let mut text = original.clone();
                let start = Instant::now();
                if fast {
                    tx.apply(&mut Buffer(&mut text));
                } else {
                    tx.apply(&mut text);
                }
                let apply = start.elapsed().as_micros();
                let mut history = History::default();
                history.push(tx.clone());
                let start = Instant::now();
                if fast {
                    history.undo(&mut Buffer(&mut text));
                } else {
                    history.undo(&mut text);
                }
                let undo = start.elapsed().as_micros();
                assert_eq!(text, original);
                let start = Instant::now();
                if fast {
                    history.redo(&mut Buffer(&mut text));
                } else {
                    history.redo(&mut text);
                }
                let redo = start.elapsed().as_micros();
                assert_eq!(
                    text.to_string(),
                    unit.replace("needle", "changed").repeat(100_000)
                );
                eprintln!(
                    "batch={label} fast={fast} bytes={} apply_us={apply} undo_us={undo} redo_us={redo}",
                    original.len_bytes()
                );
            }
        }
    }
}
