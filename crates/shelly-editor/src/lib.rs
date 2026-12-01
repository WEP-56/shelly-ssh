//! Remote document model backed by Winc's Rope, edit history and syntax engine.
mod buffer;
mod codec;
mod columns;
mod model;
mod search;
pub use codec::Encoding;
pub use model::EditorDocument;
pub use search::{FindOptions, FindStatus};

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

/// Compatibility helper for single-line previews. Documents carry their own multiline state.
pub fn highlight_line(language: &str, line: &str) -> Vec<SyntaxSpan> {
    let lang = winc_syntax::languages()
        .iter()
        .find(|l| l.name.eq_ignore_ascii_case(language))
        .copied()
        .unwrap_or_else(|| winc_syntax::detect("plain.txt"));
    let mut tokens = Vec::new();
    winc_syntax::highlight_text(lang, line, lang.start_state(), &mut tokens);
    model::spans_from_tokens(line, &tokens)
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
        doc.begin_save();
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
            metadata: None,
        })
        .unwrap();
        assert!(doc.is_modified);
        doc.undo();
        assert!(!doc.is_modified);
    }
}
