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
    pending_save: Option<u64>,
    history: History,
    syntax: RefCell<winc_syntax::Highlighter>,
    syntax_language: &'static winc_syntax::Language,
    indent: Indent,
    goal_column: Option<usize>,
    pub revision: u64,
    pub dragging: bool,
    pub find_open: bool,
    pub find_query: String,
    pub replacement: String,
    pub edit_error: Option<String>,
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
            pending_save: None,
            history: History::default(),
            syntax: RefCell::new(winc_syntax::Highlighter::new(language)),
            syntax_language: language,
            indent,
            goal_column: None,
            revision: 1,
            dragging: false,
            find_open: false,
            find_query: String::new(),
            replacement: String::new(),
            edit_error: None,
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
        self.pending_save = Some(self.history.seal());
        self.saving = true;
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
        if content.slice().len_chars() <= 16_384 {
            return (content.slice().to_string(), 0, 0);
        }
        let start = self.column_at_cell(line, self.scroll_col.saturating_sub(2));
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
        winc_core::text::col_to_cell(self.text.line_content(line).slice(), col, 4)
    }
    pub fn column_at_cell(&self, line: usize, cell: usize) -> usize {
        winc_core::text::cell_to_col(
            self.text
                .line_content(line.min(self.line_count() - 1))
                .slice(),
            cell,
            4,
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
        let line = self.text.line_of(transaction.first_offset());
        transaction.apply(&mut self.text);
        self.selection = transaction.after;
        self.history.push(transaction);
        self.syntax.borrow_mut().invalidate_from(line);
        self.goal_column = None;
        self.is_modified = self.history.is_dirty();
        self.sync_cursor();
    }
    pub fn undo(&mut self) -> bool {
        let Some(restored) = self.history.undo(&mut self.text) else {
            return false;
        };
        self.selection = restored.selection;
        self.syntax
            .borrow_mut()
            .invalidate_from(self.text.line_of(restored.first.min(self.text.len_chars())));
        self.is_modified = self.history.is_dirty();
        self.sync_cursor();
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(restored) = self.history.redo(&mut self.text) else {
            return false;
        };
        self.selection = restored.selection;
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
        self.selection = self
            .selection
            .moved_to(movement::snap_to_grapheme(&self.text, pos), extend);
        self.goal_column = None;
        self.history.seal();
        self.sync_cursor();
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
            .state_at(&self.text, line, 512)
            .unwrap_or_else(|| highlighter.state_near(&self.text, line, 128));
        let mut tokens = Vec::new();
        winc_syntax::highlight_text(self.syntax_language, text, state, &mut tokens);
        spans_from_tokens(text, &tokens)
    }
    pub fn find_next(&mut self, backwards: bool) -> bool {
        if self.find_query.is_empty() {
            return false;
        }
        let raw = self.text.to_string();
        let from = if backwards {
            self.selection.from()
        } else {
            self.selection.to()
        };
        let byte = self.text.char_to_byte(from);
        let found = if backwards {
            raw[..byte]
                .rfind(&self.find_query)
                .or_else(|| raw[byte..].rfind(&self.find_query).map(|i| i + byte))
        } else {
            raw[byte..]
                .find(&self.find_query)
                .map(|i| i + byte)
                .or_else(|| raw[..byte].find(&self.find_query))
        };
        let Some(start) = found else {
            return false;
        };
        let start = self.text.byte_to_char(start);
        self.selection = Selection::new(start, start + self.find_query.chars().count());
        self.sync_cursor();
        true
    }
    pub fn replace_current(&mut self) {
        if !self.find_query.is_empty() && self.selected_text() == self.find_query {
            self.insert_text(&self.replacement.clone());
        }
        self.find_next(false);
    }
    pub fn replace_all(&mut self) -> anyhow::Result<usize> {
        if self.find_query.is_empty() {
            return Ok(0);
        }
        let raw = self.text.to_string();
        let matches: Vec<_> = raw
            .match_indices(&self.find_query)
            .take(100_001)
            .map(|(i, _)| self.text.byte_to_char(i))
            .collect();
        anyhow::ensure!(
            matches.len() <= 100_000,
            "匹配超过 100,000 处，请缩小查找范围"
        );
        let size = raw
            .len()
            .saturating_sub(matches.len() * self.find_query.len())
            .saturating_add(matches.len().saturating_mul(self.replacement.len()));
        anyhow::ensure!(
            size <= 20 * 1024 * 1024,
            "替换后文本超过 20 MiB，未应用此操作"
        );
        let count = matches.len();
        let changes = matches
            .into_iter()
            .rev()
            .map(|start| winc_core::Change {
                start,
                removed: self.find_query.clone(),
                inserted: self.replacement.clone(),
            })
            .collect();
        self.apply(Transaction::new(
            changes,
            self.selection,
            Selection::point(0),
            EditKind::Other,
        ));
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn doc(text: &str) -> EditorDocument {
        EditorDocument::from_remote("d", "f", "s", "test.rs", "/test.rs", text)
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
        assert!(d.find_next(false));
        assert_eq!(d.cursor_line, 0);
        assert!(d.find_next(false));
        assert_eq!(d.cursor_line, 1);
        assert!(d.find_next(false));
        assert_eq!(d.cursor_line, 0);
        assert_eq!(d.replace_all().unwrap(), 2);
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
