//! Shelly document adapter over Winc's Rope, editing transactions and DFA syntax state.
use crate::{Encoding, LineEnding, SyntaxSpan, TokenKind};
use ropey::Rope;
use std::cell::RefCell;
use winc_core::{EditKind, History, Indent, Lines, Selection, Transaction, edit, movement};

#[derive(Debug)]
pub struct EditorDocument {
    pub id: String,
    pub file_id: String,
    pub host_id: String,
    pub name: String,
    pub remote_path: String,
    text: Rope,
    pub selection: Selection,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub scroll_line: usize,
    pub scroll_col: usize,
    pub is_modified: bool,
    pub language: &'static str,
    pub line_ending: LineEnding,
    pub encoding: Encoding,
    pub remote: Option<shelly_domain::RemoteDocument>,
    pub saving: bool,
    pub reloading: bool,
    pub remote_error: Option<String>,
    pub save_conflict: bool,
    pub reload_version: Option<u64>,
    pending_save: Option<u64>,
    history: History,
    syntax: RefCell<winc_syntax::Highlighter>,
    columns: RefCell<crate::columns::Columns>,
    syntax_language: &'static winc_syntax::Language,
    indent: Indent,
    goal_column: Option<usize>,
    pub revision: u64,
    pub dragging: bool,
    drag_scroll_at: Option<std::time::Duration>,
    drag_scroll_remainder: [f32; 2],
    pub find_open: bool,
    pub find_query: String,
    pub find_options: crate::FindOptions,
    pub replacement: String,
    pub edit_error: Option<String>,
    search: crate::search::Search,
    pending_find: Option<(String, crate::FindOptions, bool)>,
}

impl EditorDocument {
    pub fn from_remote(
        id: impl Into<String>,
        file_id: impl Into<String>,
        host_id: impl Into<String>,
        name: impl Into<String>,
        remote_path: impl Into<String>,
        raw: &str,
    ) -> Self {
        let name = name.into();
        let text = Rope::from_str(&raw.replace("\r\n", "\n"));
        let language = winc_syntax::detect_with_first_line(&name, raw.lines().next().unwrap_or(""));
        let indent = winc_core::indent::detect(&text)
            .unwrap_or_else(|| Indent::of_unit(language.indent_unit));
        Self {
            id: id.into(),
            file_id: file_id.into(),
            host_id: host_id.into(),
            name,
            remote_path: remote_path.into(),
            text,
            selection: Selection::point(0),
            cursor_line: 0,
            cursor_col: 0,
            scroll_line: 0,
            scroll_col: 0,
            is_modified: false,
            language: language.name,
            line_ending: LineEnding::detect(raw),
            encoding: Encoding::Utf8,
            remote: None,
            saving: false,
            reloading: false,
            remote_error: None,
            save_conflict: false,
            reload_version: None,
            pending_save: None,
            history: History::default(),
            syntax: RefCell::new(winc_syntax::Highlighter::new(language)),
            columns: RefCell::new(crate::columns::Columns::default()),
            syntax_language: language,
            indent,
            goal_column: None,
            revision: 1,
            dragging: false,
            drag_scroll_at: None,
            drag_scroll_remainder: [0.; 2],
            find_open: false,
            find_query: String::new(),
            find_options: crate::FindOptions::default(),
            replacement: String::new(),
            edit_error: None,
            search: crate::search::Search::default(),
            pending_find: None,
        }
    }
    pub fn from_download(
        id: String,
        host_id: String,
        remote: shelly_domain::RemoteDocument,
    ) -> anyhow::Result<Self> {
        let (text, encoding) = Encoding::decode(&remote.bytes)?;
        let name = remote.path.rsplit('/').next().unwrap_or(&remote.path);
        let mut doc = Self::from_remote(id, &remote.path, host_id, name, &remote.path, &text);
        doc.encoding = encoding;
        doc.remote = Some(remote);
        doc.columns.borrow_mut().prepare(&doc.text);
        Ok(doc)
    }
    pub fn encode_for_save(&self) -> String {
        match self.line_ending {
            LineEnding::Lf => self.text.to_string(),
            LineEnding::CrLf => self.text.to_string().replace('\n', "\r\n"),
        }
    }
    pub fn encode_bytes(&self) -> anyhow::Result<Vec<u8>> {
        self.encoding.encode(&self.encode_for_save())
    }
    pub fn begin_save(&mut self) {
        self.remote_error = None;
        self.save_conflict = false;
        self.pending_save = Some(self.history.seal());
        self.saving = true;
    }
    pub fn begin_reload(&mut self) {
        self.reloading = true;
        self.reload_version = Some(self.history.seal());
    }
    pub fn reload_is_current(&self) -> bool {
        self.reload_version == Some(self.history.version())
    }
    pub fn saved_remote(&mut self, remote: shelly_domain::RemoteDocument) -> anyhow::Result<()> {
        if let Some(version) = self.pending_save.take() {
            self.history.mark_saved_version(version);
        } else if self.encode_bytes()? == remote.bytes {
            self.history.mark_saved();
        }
        self.remote = Some(remote);
        self.saving = false;
        self.is_modified = self.history.is_dirty();
        self.bump();
        Ok(())
    }
    pub fn mark_saved(&mut self) {
        self.history.mark_saved();
        self.is_modified = false;
        self.bump();
    }
    pub fn line_count(&self) -> usize {
        self.text.line_count()
    }
    pub fn line_char_len(&self, line: usize) -> usize {
        self.text.line_len(line.min(self.line_count() - 1))
    }
    /// Limit allocation even for a single multi-megabyte line. Horizontal scrolling uses char slices.
    pub fn line_text(&self, line: usize) -> String {
        self.text
            .line_content(line.min(self.line_count() - 1))
            .slice()
            .slice(..self.line_char_len(line).min(16_384))
            .to_string()
    }
    pub fn visible_line(&self, line: usize, cells: usize) -> (String, usize, usize) {
        let content = self.text.line_content(line);
        if content.slice().len_chars() <= 4096 {
            return (content.slice().to_string(), 0, 0);
        }
        let start = self.column_at_cell(line, self.scroll_col.saturating_sub(2));
        let start = movement::snap_to_grapheme(&self.text, self.text.line_start(line) + start)
            - self.text.line_start(line);
        let end = (start + cells * 2 + 32).min(content.slice().len_chars());
        (
            content.slice().slice(start..end).to_string(),
            start,
            self.display_column(line, start),
        )
    }
    pub fn rendered_cells(text: &str, start: usize) -> Vec<(usize, &str, usize, usize)> {
        use unicode_segmentation::UnicodeSegmentation;
        let mut behind = winc_core::text::Behind::default();
        let mut cell = start;
        text.grapheme_indices(true)
            .map(|(byte, grapheme)| {
                let at = cell;
                for c in grapheme.chars() {
                    cell += behind.cells(c, cell, 4);
                }
                (byte, grapheme, at, cell - at)
            })
            .collect()
    }
    pub fn display_column(&self, line: usize, col: usize) -> usize {
        self.columns.borrow_mut().col_to_cell(
            self.history.version(),
            line,
            self.text.line_content(line).slice(),
            col,
        )
    }
    pub fn column_at_cell(&self, line: usize, cell: usize) -> usize {
        self.columns.borrow_mut().cell_to_col(
            self.history.version(),
            line,
            self.text
                .line_content(line.min(self.line_count() - 1))
                .slice(),
            cell,
        )
    }
    fn options(&self) -> edit::EditOptions<'static> {
        let lang = self.syntax_language;
        edit::EditOptions {
            tab_width: 4,
            indent_unit: self.indent.unit(),
            line_ending: "\n",
            indent_after: lang.indent_after,
            tag_indent: lang.tag_indent,
            line_comment: lang.line_comments.first().copied(),
            block_comment: lang.block_comments.first().copied(),
            single_quote_string: lang.single_quote_string,
        }
    }
    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }
    fn sync_cursor(&mut self) {
        self.selection = self.selection.clamped(self.text.len_chars());
        (self.cursor_line, self.cursor_col) = self.text.pos_to_line_col(self.selection.head);
        self.bump();
    }
    fn apply(&mut self, transaction: Transaction) {
        if transaction.changes.is_empty()
            || transaction.changes.iter().all(|c| c.removed == c.inserted)
        {
            return;
        }
        let bytes = transaction
            .changes
            .iter()
            .fold(self.text.len_bytes() as i64, |n, c| {
                n - c.removed.len() as i64 + c.inserted.len() as i64
            });
        if bytes > 20 * 1024 * 1024 {
            self.edit_error = Some("编辑后文本超过 20 MiB，未应用此操作".into());
            return;
        }
        let first = transaction.first_offset();
        let line = self.text.line_of(first);
        let col = first - self.text.line_start(line);
        transaction.apply(&mut crate::buffer::Buffer(&mut self.text));
        self.selection = transaction.after;
        self.history.push(transaction);
        self.columns
            .borrow_mut()
            .invalidate_from(self.history.version(), line, col);
        self.syntax.borrow_mut().invalidate_from(line);
        self.goal_column = None;
        self.is_modified = self.history.is_dirty();
        self.sync_cursor();
    }
    pub fn undo(&mut self) -> bool {
        let Some(restored) = self
            .history
            .undo(&mut crate::buffer::Buffer(&mut self.text))
        else {
            return false;
        };
        self.selection = restored.selection;
        let line = self.text.line_of(restored.first.min(self.text.len_chars()));
        let col = restored.first.min(self.text.len_chars()) - self.text.line_start(line);
        self.columns
            .borrow_mut()
            .invalidate_from(self.history.version(), line, col);
        self.syntax
            .borrow_mut()
            .invalidate_from(self.text.line_of(restored.first.min(self.text.len_chars())));
        self.is_modified = self.history.is_dirty();
        self.sync_cursor();
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(restored) = self
            .history
            .redo(&mut crate::buffer::Buffer(&mut self.text))
        else {
            return false;
        };
        self.selection = restored.selection;
        let line = self.text.line_of(restored.first.min(self.text.len_chars()));
        let col = restored.first.min(self.text.len_chars()) - self.text.line_start(line);
        self.columns
            .borrow_mut()
            .invalidate_from(self.history.version(), line, col);
        self.syntax
            .borrow_mut()
            .invalidate_from(self.text.line_of(restored.first.min(self.text.len_chars())));
        self.is_modified = self.history.is_dirty();
        self.sync_cursor();
        true
    }
    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let kind = if text.chars().count() == 1 {
            EditKind::Typing
        } else {
            EditKind::Other
        };
        self.apply(edit::replace_selection(
            &self.text,
            self.selection,
            &text,
            kind,
        ));
    }
    pub fn insert_newline(&mut self) {
        self.apply(edit::newline(&self.text, self.selection, &self.options()));
    }
    pub fn indent(&mut self, outdent: bool) {
        let tx = if outdent {
            edit::outdent(&self.text, self.selection, &self.options())
        } else {
            Some(edit::indent(&self.text, self.selection, &self.options()))
        };
        if let Some(tx) = tx {
            self.apply(tx);
        }
    }
    pub fn backspace(&mut self) {
        if let Some(tx) = edit::backspace(&self.text, self.selection, false, &self.options()) {
            self.apply(tx);
        }
    }
    pub fn delete_forward(&mut self) {
        if let Some(tx) = edit::delete_forward(&self.text, self.selection, false) {
            self.apply(tx);
        }
    }
    pub fn selected_text(&self) -> String {
        self.text
            .substring(self.selection.from(), self.selection.to())
    }
    pub fn select_all(&mut self) {
        self.selection = Selection::new(0, self.text.len_chars());
        self.sync_cursor();
    }
    pub fn set_cursor(&mut self, line: usize, col: usize) {
        self.select_to(line, col, false);
    }
    pub fn select_to(&mut self, line: usize, col: usize, extend: bool) {
        let pos = self
            .text
            .line_col_to_pos(line.min(self.line_count() - 1), col);
        let selection = self
            .selection
            .moved_to(movement::snap_to_grapheme(&self.text, pos), extend);
        if self.selection == selection {
            return;
        }
        self.selection = selection;
        self.goal_column = None;
        self.history.seal();
        self.sync_cursor();
    }

    pub fn stop_drag(&mut self) {
        self.dragging = false;
        self.drag_scroll_at = None;
        self.drag_scroll_remainder = [0.; 2];
    }

    /// Follow Winc's time-based edge scrolling: 6–120 rows/cells per second, with a
    /// 100 ms cap after a delayed frame. The returned flag requests another frame only
    /// while the pointer is outside an edge that can still scroll.
    pub fn drag_scroll(
        &mut self,
        now: std::time::Duration,
        outside: [f32; 2],
        visible: [usize; 2],
        target_line: usize,
    ) -> bool {
        let max_row = self.line_count().saturating_sub(visible[0].max(1));
        let line = target_line.min(self.line_count() - 1);
        let max_col = if outside[1] > 0. {
            self.display_column(line, self.line_char_len(line))
                .saturating_sub(visible[1].saturating_sub(1))
        } else {
            self.scroll_col
        };
        let mut offsets = [self.scroll_line, self.scroll_col];
        let bounds = [max_row, max_col];
        let elapsed = self
            .drag_scroll_at
            .map_or(std::time::Duration::from_secs_f32(1. / 60.), |at| {
                now.saturating_sub(at)
            })
            .min(std::time::Duration::from_millis(100))
            .as_secs_f32();
        let mut active = false;
        for axis in 0..2 {
            let distance = outside[axis];
            let can_scroll =
                distance < 0. && offsets[axis] > 0 || distance > 0. && offsets[axis] < bounds[axis];
            if !can_scroll {
                self.drag_scroll_remainder[axis] = 0.;
                continue;
            }
            active = true;
            let remainder = &mut self.drag_scroll_remainder[axis];
            if remainder.signum() != distance.signum() {
                *remainder = 0.;
            }
            *remainder += (6. + 6. * distance.abs()).min(120.) * distance.signum() * elapsed;
            let steps = remainder.trunc() as isize;
            *remainder -= steps as f32;
            offsets[axis] = offsets[axis].saturating_add_signed(steps).min(bounds[axis]);
        }
        self.drag_scroll_at = active.then_some(now);
        self.scroll_line = offsets[0];
        self.scroll_col = offsets[1];
        active
    }
    pub fn move_horizontal(&mut self, right: bool, extend: bool, word: bool) {
        let pos = if !extend && !self.selection.is_empty() {
            if right {
                self.selection.to()
            } else {
                self.selection.from()
            }
        } else {
            match (right, word) {
                (true, true) => movement::next_word(&self.text, self.selection.head),
                (false, true) => movement::prev_word(&self.text, self.selection.head),
                (true, false) => movement::next_grapheme(&self.text, self.selection.head),
                (false, false) => movement::prev_grapheme(&self.text, self.selection.head),
            }
        };
        self.selection = self.selection.moved_to(pos, extend);
        self.goal_column = None;
        self.history.seal();
        self.sync_cursor();
    }
    pub fn move_vertical(&mut self, delta: isize, extend: bool) {
        let (pos, goal) = movement::vertical(
            &self.text,
            self.selection.head,
            delta,
            self.goal_column,
            4usize,
        );
        self.selection = self.selection.moved_to(pos, extend);
        self.goal_column = Some(goal);
        self.history.seal();
        self.sync_cursor();
    }
    pub fn move_left(&mut self) {
        self.move_horizontal(false, false, false);
    }
    pub fn move_right(&mut self) {
        self.move_horizontal(true, false, false);
    }
    pub fn move_up(&mut self) {
        self.move_vertical(-1, false);
    }
    pub fn move_down(&mut self) {
        self.move_vertical(1, false);
    }
    pub fn move_home(&mut self) {
        self.select_to(self.cursor_line, 0, false);
    }
    pub fn move_end(&mut self) {
        self.select_to(
            self.cursor_line,
            self.line_char_len(self.cursor_line),
            false,
        );
    }
    pub fn ensure_cursor_visible(&mut self, visible_rows: usize) {
        let visible_rows = visible_rows.max(1);
        if self.cursor_line < self.scroll_line {
            self.scroll_line = self.cursor_line;
        } else if self.cursor_line >= self.scroll_line + visible_rows {
            self.scroll_line = self.cursor_line + 1 - visible_rows;
        }
    }
    pub fn ensure_column_visible(&mut self, visible_cells: usize) {
        let col = self.display_column(self.cursor_line, self.cursor_col);
        if col < self.scroll_col {
            self.scroll_col = col;
        } else if col >= self.scroll_col + visible_cells.max(1) {
            self.scroll_col = col + 1 - visible_cells.max(1);
        }
    }
    pub fn selected_columns(&self, line: usize) -> Option<(usize, usize)> {
        if self.selection.is_empty() {
            return None;
        }
        let start = self.text.line_start(line);
        let end = self.text.line_end(line);
        if self.selection.to() <= start || self.selection.from() > end {
            return None;
        }
        Some((
            self.selection.from().saturating_sub(start),
            self.selection.to().min(end + 1).saturating_sub(start),
        ))
    }
    pub fn syntax_spans(&self, line: usize, text: &str) -> Vec<SyntaxSpan> {
        let mut highlighter = self.syntax.borrow_mut();
        let state = highlighter
            .known_state(line)
            .or_else(|| highlighter.state_at(&self.text, line, if line <= 512 { 512 } else { 1 }))
            .unwrap_or_else(|| highlighter.state_near(&self.text, line, 128));
        let mut tokens = Vec::new();
        winc_syntax::highlight_text(self.syntax_language, text, state, &mut tokens);
        spans_from_tokens(text, &tokens)
    }
    pub fn find_next(&mut self, backwards: bool) -> bool {
        if matches!(self.find_status(), crate::FindStatus::Searching) {
            self.pending_find = Some((self.find_query.clone(), self.find_options, backwards));
            return false;
        }
        let Some(selection) = self.search.navigate(self.selection, backwards) else {
            return false;
        };
        self.selection = selection;
        self.sync_cursor();
        true
    }

    /// Poll a background search or replacement. Rope snapshots, query and text
    /// version travel together; a result from before any edit is discarded.
    pub fn refresh_find(&mut self, wake: std::sync::Arc<dyn Fn() + Send + Sync>) {
        if !self.find_open {
            self.search.close();
            self.pending_find = None;
            return;
        }
        if let Some(plan) = self.search.refresh(
            &self.text,
            self.history.version(),
            &self.find_query,
            self.find_options,
            wake.clone(),
        ) {
            let notice = self.search.notice.take();
            if let Some((text, transaction, first_line)) = plan.prepared {
                let first_col = transaction.first_offset() - self.text.line_start(first_line);
                self.text = text;
                self.selection = transaction.after;
                self.history.push(transaction);
                self.columns.borrow_mut().invalidate_from(
                    self.history.version(),
                    first_line,
                    first_col,
                );
                self.syntax.borrow_mut().invalidate_from(first_line);
                self.goal_column = None;
                self.is_modified = self.history.is_dirty();
                self.sync_cursor();
            }
            self.search.refresh(
                &self.text,
                self.history.version(),
                &self.find_query,
                self.find_options,
                wake,
            );
            self.search.notice = notice;
        }
        if let Some((query, options, _)) = &self.pending_find {
            if *query != self.find_query
                || *options != self.find_options
                || matches!(
                    self.find_status(),
                    crate::FindStatus::Invalid(_) | crate::FindStatus::Empty
                )
            {
                self.pending_find = None;
            } else if matches!(self.find_status(), crate::FindStatus::Ready { .. }) {
                let (_, _, backwards) = self.pending_find.take().unwrap();
                self.find_next(backwards);
                self.ensure_cursor_visible(12);
            }
        }
    }

    pub fn find_status(&self) -> crate::FindStatus {
        if self.find_query.is_empty() {
            return crate::FindStatus::Empty;
        }
        if !self
            .search
            .matches_key(self.history.version(), &self.find_query, self.find_options)
        {
            return crate::FindStatus::Searching;
        }
        self.search.status(self.selection)
    }

    pub fn replace_matches(&mut self, all: bool) -> bool {
        if !self
            .search
            .matches_key(self.history.version(), &self.find_query, self.find_options)
        {
            return false;
        }
        let started = self.search.replace(&self.replacement, self.selection, all);
        if !all && !started {
            self.find_next(false);
        }
        started
    }

    pub fn take_find_notice(&mut self) -> Option<Result<usize, String>> {
        self.search.notice.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn doc(text: &str) -> EditorDocument {
        EditorDocument::from_remote("d", "f", "s", "test.rs", "/test.rs", text)
    }
    #[test]
    fn drag_scroll_is_time_based_bounded_and_stops_at_edges() {
        use std::time::Duration;
        let contents = format!("{}\n", "x".repeat(100)).repeat(200);
        let simulate = |fps: u32| {
            let mut d = doc(&contents);
            for frame in 0..=fps {
                d.drag_scroll(
                    Duration::from_secs_f32(frame as f32 / fps as f32),
                    [1., 1.],
                    [10, 20],
                    0,
                );
            }
            (d.scroll_line, d.scroll_col)
        };
        let slow = simulate(30);
        let fast = simulate(120);
        assert!(slow.0.abs_diff(fast.0) <= 1 && slow.1.abs_diff(fast.1) <= 1);
        assert!((11..=13).contains(&slow.0));
        let mut d = doc(&contents);
        d.drag_scroll(Duration::ZERO, [100., 100.], [10, 20], 0);
        let before = d.scroll_line;
        d.drag_scroll(Duration::from_secs(10), [100., 100.], [10, 20], 0);
        assert!(
            d.scroll_line - before <= 12,
            "a delayed frame must not jump through the file"
        );
        d.scroll_line = 191;
        d.scroll_col = 81;
        assert!(!d.drag_scroll(Duration::from_secs(11), [1., 1.], [10, 20], 0));
        d.scroll_line = 0;
        d.scroll_col = 0;
        assert!(!d.drag_scroll(Duration::from_secs(12), [-1., -1.], [10, 20], 0));
        let revision = d.revision;
        d.select_to(0, 0, true);
        assert_eq!(
            d.revision, revision,
            "stationary selection does not invalidate paint"
        );
    }
    #[test]
    fn grapheme_navigation_selection_and_undo_restore_exact_text() {
        let original = "a\u{301}你好👩‍💻\nsecond";
        let mut d = doc(original);
        d.move_right();
        assert_eq!(d.cursor_col, 2);
        d.move_horizontal(true, true, false);
        d.move_horizontal(true, true, false);
        assert_eq!(d.selected_text(), "你好");
        d.insert_text("中文");
        assert!(d.encode_for_save().starts_with("a\u{301}中文👩‍💻"));
        d.undo();
        assert_eq!(d.encode_for_save(), original);
        assert_eq!(d.selected_text(), "你好");
        d.set_cursor(0, 4);
        d.move_right();
        assert_eq!(d.cursor_col, 7);
        d.backspace();
        assert_eq!(d.encode_for_save(), "a\u{301}你好\nsecond");
    }
    #[test]
    fn multiline_syntax_is_invalidated_after_editing_opening_comment() {
        let mut d = doc("/* comment\ncontinued */\nlet x = 4;\n");
        assert!(
            d.syntax_spans(1, &d.line_text(1))
                .iter()
                .any(|s| s.kind == TokenKind::Comment)
        );
        d.set_cursor(0, 0);
        d.select_to(0, 2, true);
        d.insert_text("//");
        assert!(
            !d.syntax_spans(1, &d.line_text(1))
                .iter()
                .any(|s| s.kind == TokenKind::Comment)
        );
        d.undo();
        assert!(
            d.syntax_spans(1, &d.line_text(1))
                .iter()
                .any(|s| s.kind == TokenKind::Comment)
        );
    }
    #[test]
    fn find_replace_wraps_and_replace_all_is_one_transaction() {
        let mut d = doc("甲 foo\n乙 foo\n");
        d.find_query = "foo".into();
        d.replacement = "你好".into();
        d.find_open = true;
        let wait = |d: &mut EditorDocument| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                d.refresh_find(std::sync::Arc::new(|| {}));
                if matches!(d.find_status(), crate::FindStatus::Ready { .. }) {
                    break;
                }
                assert!(std::time::Instant::now() < end);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        wait(&mut d);
        assert!(d.find_next(false));
        assert_eq!(d.cursor_line, 0);
        assert!(d.find_next(false));
        assert_eq!(d.cursor_line, 1);
        assert!(d.find_next(false));
        assert_eq!(d.cursor_line, 0);
        assert!(d.replace_matches(true));
        wait(&mut d);
        assert_eq!(d.take_find_notice(), Some(Ok(2)));
        assert_eq!(d.encode_for_save(), "甲 你好\n乙 你好\n");
        d.undo();
        assert_eq!(d.encode_for_save(), "甲 foo\n乙 foo\n");
        d.redo();
        assert_eq!(d.encode_for_save(), "甲 你好\n乙 你好\n");
    }
    #[test]
    fn multiline_indent_and_large_line_slice_do_not_copy_whole_document() {
        let mut d = doc("a\nb\n");
        d.select_all();
        d.indent(false);
        assert!(d.encode_for_save().starts_with("    a"));
        d.undo();
        assert_eq!(d.encode_for_save(), "a\nb\n");
        let mut d = doc(&"x".repeat(2 * 1024 * 1024));
        d.scroll_col = 1_000_000;
        let (visible, start, _) = d.visible_line(0, 120);
        assert!(visible.len() < 300);
        assert!(start > 999_990);
        d.set_cursor(0, 1_000_000);
        d.insert_text("中");
        d.undo();
        assert_eq!(d.text.len_chars(), 2 * 1024 * 1024);
    }

    #[test]
    fn long_line_mapping_stays_correct_after_edits_undo_redo_and_newlines() {
        let raw = "a中\t👩‍💻 e\u{301}".repeat(3000);
        let mut d = doc(&raw);
        let verify = |d: &EditorDocument| {
            for line in 0..d.line_count() {
                let content = d.text.line_content(line);
                for col in [
                    0,
                    content.slice().len_chars() / 2,
                    content.slice().len_chars(),
                ] {
                    let expected = winc_core::text::col_to_cell(content.slice(), col, 4);
                    assert_eq!(d.display_column(line, col), expected);
                    assert_eq!(
                        d.column_at_cell(line, expected),
                        winc_core::text::cell_to_col(content.slice(), expected, 4)
                    );
                }
            }
        };
        verify(&d);
        d.set_cursor(0, 20_001);
        d.insert_text("\n插入\t");
        verify(&d);
        assert!(d.undo());
        verify(&d);
        assert_eq!(d.encode_for_save(), raw);
        assert!(d.redo());
        verify(&d);
        d.select_all();
        d.insert_text("short");
        verify(&d);
        assert!(d.undo());
        verify(&d);
        assert!(d.undo());
        verify(&d);
    }

    #[test]
    #[ignore = "manual 10 MiB long-line display mapping and distant syntax profile"]
    fn profile_large_document_viewport() {
        use std::time::Instant;
        for (label, raw) in [
            ("ascii", "x".repeat(10 * 1024 * 1024)),
            ("unicode", "a\t中e\u{301}👩‍💻 ".repeat(400_000)),
        ] {
            let mut d = doc(&raw);
            let column = d.line_char_len(0) * 4 / 5;
            let start = Instant::now();
            d.scroll_col = d.display_column(0, column);
            let cold = start.elapsed();
            let start = Instant::now();
            for _ in 0..5 {
                let (visible, first, _) = d.visible_line(0, 120);
                assert!(visible.len() <= 1200);
                assert!(first <= column);
                std::hint::black_box(d.display_column(0, column));
            }
            let warm = start.elapsed();
            eprintln!(
                "viewport={label} bytes={} cold_us={} warm_average_us={}",
                raw.len(),
                cold.as_micros(),
                warm.as_micros() / 5
            );
        }
        let raw = "/* begin */ let value = \"你好\";\n".repeat(200_000);
        let d = doc(&raw);
        let start = Instant::now();
        for line in 199_900..199_930 {
            let (text, _, _) = d.visible_line(line, 120);
            std::hint::black_box(d.syntax_spans(line, &text));
        }
        eprintln!(
            "distant_syntax bytes={} frame_us={}",
            raw.len(),
            start.elapsed().as_micros()
        );
    }
}

pub(crate) fn spans_from_tokens(text: &str, tokens: &[winc_syntax::Token]) -> Vec<SyntaxSpan> {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()))
        .collect();
    let mut spans = Vec::new();
    let mut previous = 0;
    for token in tokens {
        let start = offsets[token.start.min(offsets.len() - 1)];
        let end = offsets[token.end.min(offsets.len() - 1)];
        if start > previous {
            spans.push(SyntaxSpan {
                start: previous,
                end: start,
                kind: TokenKind::Plain,
            });
        }
        use winc_syntax::TokenKind as K;
        let kind = match token.kind {
            K::Comment => TokenKind::Comment,
            K::String | K::Escape => TokenKind::String,
            K::Keyword | K::Builtin | K::Type | K::Function => TokenKind::Keyword,
            K::Number => TokenKind::Number,
            K::Property | K::Variable | K::Attribute | K::Tag | K::Heading => TokenKind::Key,
            _ => TokenKind::Plain,
        };
        if end > start {
            spans.push(SyntaxSpan { start, end, kind });
        }
        previous = end;
    }
    if previous < text.len() {
        spans.push(SyntaxSpan {
            start: previous,
            end: text.len(),
            kind: TokenKind::Plain,
        });
    }
    spans
}
