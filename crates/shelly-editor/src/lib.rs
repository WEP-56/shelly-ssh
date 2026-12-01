//! 轻量远程代码编辑器缓冲与词法高亮（无 GUI 依赖）。
//!
//! - 严格保留远端原始换行符（默认 Linux `LF`），避免在 Windows 上保存脚本时引入 `\r\n`。
//! - 内置面向运维与开发高频格式（YAML / Shell / Rust / TOML / JSON / Env / Config）的逐行词法着色器，
//!   供 `shelly-app` 通过 `cpui_render::Frame::cell_char` 渲染高颜值彩色代码区；
//! - M4 阶段可直接接入 `example/Winc/crates/{winc-core, winc-syntax}` 支持大文件 `ropey` 与更多语言。

use shelly_domain::infer_language;
mod codec;
pub use codec::Encoding;

/// 远端文件的原始换行符类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    CrLf,
}

impl LineEnding {
    pub fn detect(raw: &str) -> Self {
        if raw.contains("\r\n") {
            Self::CrLf
        } else {
            Self::Lf
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
        }
    }
}

/// 语法高亮词法单元类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Comment,
    String,
    Keyword,
    Key,
    Number,
    Operator,
}

/// 一行中的一个着色片段（字节范围 `range` + `kind`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxSpan {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

/// 编辑器打开的一份远程文档。
#[derive(Debug, Clone)]
pub struct EditorDocument {
    pub id: String,
    pub file_id: String,
    pub host_id: String,
    pub name: String,
    pub remote_path: String,
    pub lines: Vec<String>,
    pub cursor_line: usize,
    pub cursor_col: usize,
    pub scroll_line: usize,
    pub is_modified: bool,
    pub language: &'static str,
    pub line_ending: LineEnding,
    pub encoding: Encoding,
    pub remote: Option<shelly_domain::RemoteDocument>,
    pub saving: bool,
    saved_lines: Vec<String>,
    undo_stack: Vec<(Vec<String>, usize, usize)>,
    redo_stack: Vec<(Vec<String>, usize, usize)>,
    pub revision: u64,
}

impl EditorDocument {
    pub fn from_remote(
        id: impl Into<String>,
        file_id: impl Into<String>,
        host_id: impl Into<String>,
        name: impl Into<String>,
        remote_path: impl Into<String>,
        raw_content: &str,
    ) -> Self {
        let name = name.into();
        let line_ending = LineEnding::detect(raw_content);
        let normalized = raw_content.replace("\r\n", "\n");
        let mut lines: Vec<String> = normalized.split('\n').map(str::to_owned).collect();
        if lines.is_empty() {
            lines.push(String::new());
        }
        let language = infer_language(&name);
        Self {
            id: id.into(),
            file_id: file_id.into(),
            host_id: host_id.into(),
            name,
            remote_path: remote_path.into(),
            saved_lines: lines.clone(),
            lines,
            cursor_line: 0,
            cursor_col: 0,
            scroll_line: 0,
            is_modified: false,
            language,
            line_ending,
            encoding: Encoding::Utf8,
            remote: None,
            saving: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            revision: 1,
        }
    }

    /// 按远端原始换行符编码回文本字节，绝不把 Linux 脚本的 `LF` 污染成 `CRLF`。
    pub fn encode_for_save(&self) -> String {
        let sep = match self.line_ending {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        };
        self.lines.join(sep)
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

    pub fn encode_bytes(&self) -> anyhow::Result<Vec<u8>> {
        self.encoding.encode(&self.encode_for_save())
    }

    /// Save acknowledges the submitted snapshot; edits made while it was in flight stay dirty.
    pub fn saved_remote(&mut self, remote: shelly_domain::RemoteDocument) -> anyhow::Result<()> {
        let (text, _) = Encoding::decode(&remote.bytes)?;
        self.saved_lines = text
            .replace("\r\n", "\n")
            .split('\n')
            .map(str::to_owned)
            .collect();
        self.remote = Some(remote);
        self.saving = false;
        self.is_modified = self.lines != self.saved_lines;
        self.bump();
        Ok(())
    }

    pub fn mark_saved(&mut self) {
        self.saved_lines = self.lines.clone();
        self.is_modified = false;
        self.bump();
    }

    fn snapshot_undo(&mut self) {
        self.redo_stack.clear();
        let size = self.lines.iter().map(String::len).sum::<usize>().max(1);
        let limit = (16 * 1024 * 1024 / size).clamp(1, 64);
        while self.undo_stack.len() >= limit {
            self.undo_stack.remove(0);
        }
        self.undo_stack
            .push((self.lines.clone(), self.cursor_line, self.cursor_col));
    }

    pub fn undo(&mut self) -> bool {
        if let Some((lines, line, col)) = self.undo_stack.pop() {
            self.redo_stack
                .push((self.lines.clone(), self.cursor_line, self.cursor_col));
            self.lines = lines;
            self.cursor_line = line.min(self.lines.len().saturating_sub(1));
            self.cursor_col = col.min(self.line_char_len(self.cursor_line));
            self.is_modified = self.lines != self.saved_lines;
            self.bump();
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some((lines, line, col)) = self.redo_stack.pop() {
            self.undo_stack
                .push((self.lines.clone(), self.cursor_line, self.cursor_col));
            self.lines = lines;
            self.cursor_line = line;
            self.cursor_col = col;
            self.is_modified = self.lines != self.saved_lines;
            self.bump();
            true
        } else {
            false
        }
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn line_char_len(&self, line: usize) -> usize {
        self.lines.get(line).map_or(0, |s| s.chars().count())
    }

    fn byte_index_at_char(s: &str, char_col: usize) -> usize {
        s.char_indices()
            .nth(char_col)
            .map_or(s.len(), |(idx, _)| idx)
    }

    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.snapshot_undo();
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        for (i, segment) in normalized.split('\n').enumerate() {
            if i > 0 {
                self.insert_newline_raw();
            }
            if !segment.is_empty() {
                let line = &mut self.lines[self.cursor_line];
                let byte_idx = Self::byte_index_at_char(line, self.cursor_col);
                line.insert_str(byte_idx, segment);
                self.cursor_col += segment.chars().count();
            }
        }
        self.is_modified = true;
        self.bump();
    }

    pub fn insert_newline(&mut self) {
        self.snapshot_undo();
        // Keep leading indentation of current line.
        let indent: String = self.lines[self.cursor_line]
            .chars()
            .take_while(|&c| c == ' ')
            .take(self.cursor_col)
            .collect();
        self.insert_newline_raw();
        if !indent.is_empty() {
            let count = indent.chars().count();
            self.lines[self.cursor_line].insert_str(0, &indent);
            self.cursor_col = count;
        }
        self.is_modified = true;
        self.bump();
    }

    fn insert_newline_raw(&mut self) {
        let byte_idx = Self::byte_index_at_char(&self.lines[self.cursor_line], self.cursor_col);
        let rest = self.lines[self.cursor_line].split_off(byte_idx);
        self.cursor_line += 1;
        self.lines.insert(self.cursor_line, rest);
        self.cursor_col = 0;
    }

    pub fn backspace(&mut self) {
        if self.cursor_col > 0 {
            self.snapshot_undo();
            let line = &mut self.lines[self.cursor_line];
            let end = Self::byte_index_at_char(line, self.cursor_col);
            let start = Self::byte_index_at_char(line, self.cursor_col - 1);
            line.replace_range(start..end, "");
            self.cursor_col -= 1;
            self.is_modified = true;
            self.bump();
        } else if self.cursor_line > 0 {
            self.snapshot_undo();
            let current = self.lines.remove(self.cursor_line);
            self.cursor_line -= 1;
            let prev_len = self.line_char_len(self.cursor_line);
            self.lines[self.cursor_line].push_str(&current);
            self.cursor_col = prev_len;
            self.is_modified = true;
            self.bump();
        }
    }

    pub fn delete_forward(&mut self) {
        let len = self.line_char_len(self.cursor_line);
        if self.cursor_col < len {
            self.snapshot_undo();
            let line = &mut self.lines[self.cursor_line];
            let start = Self::byte_index_at_char(line, self.cursor_col);
            let end = Self::byte_index_at_char(line, self.cursor_col + 1);
            line.replace_range(start..end, "");
            self.is_modified = true;
            self.bump();
        } else if self.cursor_line + 1 < self.lines.len() {
            self.snapshot_undo();
            let next = self.lines.remove(self.cursor_line + 1);
            self.lines[self.cursor_line].push_str(&next);
            self.is_modified = true;
            self.bump();
        }
    }

    pub fn move_left(&mut self) {
        if self.cursor_col > 0 {
            self.cursor_col -= 1;
            self.bump();
        } else if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.cursor_col = self.line_char_len(self.cursor_line);
            self.bump();
        }
    }

    pub fn move_right(&mut self) {
        let len = self.line_char_len(self.cursor_line);
        if self.cursor_col < len {
            self.cursor_col += 1;
            self.bump();
        } else if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
            self.cursor_col = 0;
            self.bump();
        }
    }

    pub fn move_up(&mut self) {
        if self.cursor_line > 0 {
            self.cursor_line -= 1;
            self.cursor_col = self.cursor_col.min(self.line_char_len(self.cursor_line));
            self.bump();
        }
    }

    pub fn move_down(&mut self) {
        if self.cursor_line + 1 < self.lines.len() {
            self.cursor_line += 1;
            self.cursor_col = self.cursor_col.min(self.line_char_len(self.cursor_line));
            self.bump();
        }
    }

    pub fn move_home(&mut self) {
        if self.cursor_col != 0 {
            self.cursor_col = 0;
            self.bump();
        }
    }

    pub fn move_end(&mut self) {
        let len = self.line_char_len(self.cursor_line);
        if self.cursor_col != len {
            self.cursor_col = len;
            self.bump();
        }
    }

    pub fn set_cursor(&mut self, line: usize, col: usize) {
        let clamped_line = line.min(self.lines.len().saturating_sub(1));
        let clamped_col = col.min(self.line_char_len(clamped_line));
        if self.cursor_line != clamped_line || self.cursor_col != clamped_col {
            self.cursor_line = clamped_line;
            self.cursor_col = clamped_col;
            self.bump();
        }
    }

    pub fn ensure_cursor_visible(&mut self, visible_rows: usize) {
        if visible_rows == 0 {
            return;
        }
        if self.cursor_line < self.scroll_line {
            self.scroll_line = self.cursor_line;
        } else if self.cursor_line >= self.scroll_line + visible_rows {
            self.scroll_line = self.cursor_line + 1 - visible_rows;
        }
    }
}

/// 轻量逐行语法着色器（覆盖 YAML / Shell / Rust / TOML / JSON / Env / Config）。
pub fn highlight_line(language: &str, line: &str) -> Vec<SyntaxSpan> {
    if line.is_empty() {
        return Vec::new();
    }
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();

    // 1. 整行注释（`#` 或 `//`）
    let hash_comment = matches!(language, "YAML" | "Shell" | "TOML" | "Env" | "Config")
        && trimmed.starts_with('#');
    let slash_comment = language == "Rust" && trimmed.starts_with("//");
    if hash_comment || slash_comment {
        let mut spans = Vec::new();
        if indent > 0 {
            spans.push(SyntaxSpan {
                start: 0,
                end: indent,
                kind: TokenKind::Plain,
            });
        }
        spans.push(SyntaxSpan {
            start: indent,
            end: line.len(),
            kind: TokenKind::Comment,
        });
        return spans;
    }

    // 2. `.env` 键值格式：`KEY=VALUE`
    if language == "Env"
        && let Some(eq) = line.find('=')
    {
        return vec![
            SyntaxSpan {
                start: 0,
                end: eq,
                kind: TokenKind::Key,
            },
            SyntaxSpan {
                start: eq,
                end: eq + 1,
                kind: TokenKind::Operator,
            },
            SyntaxSpan {
                start: eq + 1,
                end: line.len(),
                kind: TokenKind::String,
            },
        ];
    }

    // 3. YAML 键值行：`  service_name: value`
    if language == "YAML"
        && !trimmed.starts_with('-')
        && let Some(colon_rel) = trimmed.find(':')
    {
        let key_part = &trimmed[..colon_rel];
        if !key_part.is_empty() && !key_part.contains(' ') && !key_part.contains('"') {
            let colon_idx = indent + colon_rel;
            let mut spans = Vec::new();
            if indent > 0 {
                spans.push(SyntaxSpan {
                    start: 0,
                    end: indent,
                    kind: TokenKind::Plain,
                });
            }
            spans.push(SyntaxSpan {
                start: indent,
                end: colon_idx,
                kind: TokenKind::Key,
            });
            spans.push(SyntaxSpan {
                start: colon_idx,
                end: colon_idx + 1,
                kind: TokenKind::Operator,
            });
            if colon_idx + 1 < line.len() {
                spans.extend(tokenize_general(
                    language,
                    &line[colon_idx + 1..],
                    colon_idx + 1,
                ));
            }
            return spans;
        }
    }

    tokenize_general(language, line, 0)
}

fn tokenize_general(language: &str, slice: &str, base_offset: usize) -> Vec<SyntaxSpan> {
    let mut spans = Vec::new();
    let bytes = slice.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];

        // 行尾注释
        if (b == b'#' && matches!(language, "YAML" | "Shell" | "TOML" | "Config"))
            && (i == 0 || bytes[i - 1] == b' ')
        {
            spans.push(SyntaxSpan {
                start: base_offset + i,
                end: base_offset + bytes.len(),
                kind: TokenKind::Comment,
            });
            break;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' && language == "Rust" {
            spans.push(SyntaxSpan {
                start: base_offset + i,
                end: base_offset + bytes.len(),
                kind: TokenKind::Comment,
            });
            break;
        }

        // 字符串字面量
        if b == b'"' || b == b'\'' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            spans.push(SyntaxSpan {
                start: base_offset + start,
                end: base_offset + i,
                kind: TokenKind::String,
            });
            continue;
        }

        // 标识符或关键字
        if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'-')
            {
                i += 1;
            }
            let word = &slice[start..i];
            let kind = if word.starts_with('$') || is_keyword(language, word) {
                TokenKind::Keyword
            } else {
                TokenKind::Plain
            };
            spans.push(SyntaxSpan {
                start: base_offset + start,
                end: base_offset + i,
                kind,
            });
            continue;
        }

        // 数字
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            spans.push(SyntaxSpan {
                start: base_offset + start,
                end: base_offset + i,
                kind: TokenKind::Number,
            });
            continue;
        }

        // 操作符或普通 UTF-8 字符
        let ch_len = slice[i..].chars().next().map_or(1, char::len_utf8);
        let kind = if matches!(b, b'=' | b':' | b'|' | b'&' | b'[' | b']' | b'{' | b'}') {
            TokenKind::Operator
        } else {
            TokenKind::Plain
        };
        if let Some(last) = spans.last_mut().filter(|s| s.kind == kind) {
            last.end = base_offset + i + ch_len;
        } else {
            spans.push(SyntaxSpan {
                start: base_offset + i,
                end: base_offset + i + ch_len,
                kind,
            });
        }
        i += ch_len;
    }

    spans
}

fn is_keyword(language: &str, word: &str) -> bool {
    match language {
        "Shell" => matches!(
            word,
            "set"
                | "echo"
                | "if"
                | "then"
                | "else"
                | "fi"
                | "for"
                | "in"
                | "do"
                | "done"
                | "exit"
                | "export"
                | "local"
                | "return"
                | "docker"
                | "curl"
                | "sudo"
        ),
        "YAML" | "JSON" | "TOML" => matches!(word, "true" | "false" | "null" | "yes" | "no"),
        "Rust" => matches!(
            word,
            "fn" | "let"
                | "mut"
                | "pub"
                | "use"
                | "mod"
                | "struct"
                | "enum"
                | "impl"
                | "match"
                | "if"
                | "else"
                | "return"
                | "async"
                | "await"
                | "true"
                | "false"
                | "Result"
                | "Ok"
                | "Err"
        ),
        "Config" => matches!(
            word,
            "Host"
                | "HostName"
                | "User"
                | "Port"
                | "IdentityFile"
                | "ProxyJump"
                | "worker_processes"
                | "events"
                | "http"
                | "server"
                | "auto"
                | "off"
                | "on"
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{EditorDocument, LineEnding, TokenKind, highlight_line};

    #[test]
    fn preserves_unix_lf_on_save() {
        let mut doc = EditorDocument::from_remote(
            "d1",
            "f-deploy",
            "h-tokyo",
            "deploy.sh",
            "/srv/deploy.sh",
            "#!/usr/bin/env bash\necho ok\n",
        );
        assert_eq!(doc.line_ending, LineEnding::Lf);
        doc.set_cursor(1, 7);
        doc.insert_text("!");
        let saved = doc.encode_for_save();
        assert!(!saved.contains('\r'));
        assert_eq!(saved, "#!/usr/bin/env bash\necho ok!\n");
    }

    #[test]
    fn highlights_yaml_keys_and_strings() {
        let spans = highlight_line("YAML", "  image: \"redis:7.2\"");
        assert!(spans.iter().any(|s| s.kind == TokenKind::Key));
        assert!(spans.iter().any(|s| s.kind == TokenKind::String));
    }

    #[test]
    fn no_edit_roundtrip_preserves_empty_final_newline_and_bom() {
        for text in ["", "no newline", "one\n", "two\n\n", "echo 中文\r\n"] {
            for encoding in [
                super::Encoding::Utf8,
                super::Encoding::Utf8Bom,
                super::Encoding::Utf16Le,
                super::Encoding::Utf16Be,
                super::Encoding::Gb18030,
            ] {
                let bytes = encoding.encode(text).unwrap();
                let (decoded, detected) = super::Encoding::decode(&bytes).unwrap();
                let mut doc = EditorDocument::from_remote("d", "f", "h", "a.sh", "/a.sh", &decoded);
                doc.encoding = detected;
                assert_eq!(doc.encode_bytes().unwrap(), bytes);
            }
        }
        assert!(super::Encoding::decode(b"binary\0data").is_err());
        assert!(super::Encoding::decode(b"mixed\r\nline\n").is_err());
    }

    #[test]
    fn undo_redo_tracks_saved_snapshot_instead_of_stack_length() {
        let mut doc = EditorDocument::from_remote("d", "f", "h", "a.sh", "/a.sh", "before");
        doc.insert_text("a");
        doc.mark_saved();
        doc.insert_text("b");
        assert!(doc.is_modified);
        doc.undo();
        assert!(!doc.is_modified);
        doc.undo();
        assert!(doc.is_modified);
        doc.redo();
        assert!(!doc.is_modified);
        doc.redo();
        assert!(doc.is_modified);
    }

    #[test]
    fn save_acknowledgement_does_not_clear_newer_edits() {
        let mut doc = EditorDocument::from_remote("d", "f", "h", "a.sh", "/a.sh", "old");
        doc.insert_text("one");
        let bytes = doc.encode_bytes().unwrap();
        doc.insert_text("two");
        let version = shelly_domain::FileVersion {
            hash: [0; 32],
            size: bytes.len() as u64,
            mtime: None,
            permissions: None,
            uid: None,
            gid: None,
        };
        doc.saved_remote(shelly_domain::RemoteDocument {
            path: "/a.sh".into(),
            resolved_path: "/a.sh".into(),
            bytes,
            version,
        })
        .unwrap();
        assert!(doc.is_modified);
        doc.undo();
        assert!(!doc.is_modified);
    }
}
