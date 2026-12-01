//! 各语言的高亮快照：`languages/tests/<id>/` 中的每个输入文件对应一个 `.tokens` 快照。
//!
//! 设置环境变量 `WINC_SYNTAX_BLESS=1`（或运行 `cargo xtask syntax --bless`）重写快照。

use std::fmt::Write;
use std::path::Path;

use super::index;
use crate::{Token, highlight_line, lang};

/// 生成快照：每行原文之下，用 `^` 标出各 token 的范围与类别。
fn snapshot(language: &'static crate::Language, text: &str) -> String {
    let mut out = String::new();
    let mut state = language.start_state();
    let mut tokens: Vec<Token> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        state = highlight_line(language, &chars, state, &mut tokens);
        let _ = writeln!(out, "{:>3} | {line}", n + 1);
        for t in &tokens {
            let kind = format!("{:?}", t.kind).to_lowercase();
            let _ = writeln!(
                out,
                "    | {}{} {kind}",
                " ".repeat(t.start),
                "^".repeat(t.end - t.start)
            );
        }
    }
    out
}

#[test]
fn languages_match_their_snapshots() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("languages/tests");
    let bless = std::env::var_os("WINC_SYNTAX_BLESS").is_some();
    let mut dirs: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.sort();
    let mut checked = 0;
    for dir in dirs {
        let id = dir.file_name().unwrap().to_string_lossy().into_owned();
        let language = lang::by_id(&id).unwrap_or_else(|| panic!("no language `{id}`"));
        assert!(language.compiled.is_some(), "`{id}` has no compiled rules");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        files.sort();
        for file in files
            .iter()
            .filter(|f| f.extension().is_none_or(|e| e != "tokens"))
        {
            let text = std::fs::read_to_string(file).unwrap();
            let actual = snapshot(language, &text);
            let expected_path = file.with_file_name(format!(
                "{}.tokens",
                file.file_name().unwrap().to_string_lossy()
            ));
            if bless {
                std::fs::write(&expected_path, &actual).unwrap();
            } else {
                let expected = std::fs::read_to_string(&expected_path).unwrap_or_default();
                assert!(
                    expected == actual,
                    "{} differs from its snapshot; run `cargo xtask syntax --bless`",
                    file.display()
                );
            }
            checked += 1;
        }
    }
    assert!(checked > 0);
}

#[test]
fn every_compiled_language_loads() {
    for i in 0..index().len() {
        assert!(
            super::available(i as u8),
            "compiled language {i} does not load"
        );
    }
}

#[test]
fn unterminated_structures_carry_to_the_next_line() {
    let rust = lang::by_id("rust").unwrap();
    let mut tokens = Vec::new();
    let chars: Vec<char> = "let s = r##\"a".chars().collect();
    let state = highlight_line(rust, &chars, rust.start_state(), &mut tokens);
    assert!(state.is_quoted());
    let chars: Vec<char> = "b\"# still\"## + 1".chars().collect();
    let state = highlight_line(rust, &chars, state, &mut tokens);
    assert_eq!(state, crate::LineState::Normal);
    assert_eq!(tokens[0].end, 12, "{tokens:?}");
}
