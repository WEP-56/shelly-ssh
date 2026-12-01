//! Astro 的词法测试：文件开头 `---` 之间的 TypeScript frontmatter，以及之后的 HTML 模板。

use super::*;

/// Astro 的文件开头 `---` 之间按 TypeScript 着色，之后的模板按 HTML；关闭后的 `---` 不再
/// 开始 frontmatter。
#[test]
fn astro_frontmatter_and_template() {
    let (tokens, next) = lex("a.astro", "---", LineState::Start);
    assert_eq!(tokens, vec![("---".into(), TokenKind::Decorator)]);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));

    let (tokens, next) = lex("a.astro", "import Layout from './Layout.astro';", next);
    assert_eq!(tokens[0], ("import".into(), TokenKind::Keyword));
    assert!(
        tokens
            .iter()
            .any(|(text, kind)| text == "'./Layout.astro'" && *kind == TokenKind::String)
    );

    let (tokens, next) = lex("a.astro", "---", next);
    assert_eq!(tokens, vec![("---".into(), TokenKind::Decorator)]);
    assert_eq!(next, LineState::Normal);

    // 模板沿用 HTML 的标签、属性与内嵌脚本。
    let (tokens, next) = lex("a.astro", "<h1 class=\"title\">{title}</h1>", next);
    assert_eq!(tokens[0], ("h1".into(), TokenKind::Tag));
    assert!(tokens.contains(&("class".into(), TokenKind::Attribute)));
    assert_eq!(next, LineState::Normal);

    let (tokens, next) = lex("a.astro", "---", next);
    assert!(tokens.is_empty());
    assert_eq!(next, LineState::Normal);

    let (_, next) = lex("a.astro", "<script>", next);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));

    // frontmatter 中的块注释和模板字符串同样跨行。
    let (_, next) = lex("a.astro", "---", LineState::Start);
    let (tokens, next) = lex("a.astro", "/* note", next);
    assert_eq!(tokens, vec![("/* note".into(), TokenKind::Comment)]);
    let (_, next) = lex("a.astro", "still note */", next);
    let (tokens, next) = lex("a.astro", "const s = `a", next);
    assert_eq!(tokens[0], ("const".into(), TokenKind::Keyword));
    let (_, next) = lex("a.astro", "b`;", next);
    let (tokens, _) = lex("a.astro", "let x = 1;", next);
    assert_eq!(tokens[0], ("let".into(), TokenKind::Keyword));
}

/// 首行不是 `---` 时没有 frontmatter；只有第一行的 `---` 才算开始，普通行传入 `Normal`
/// 不会开始 frontmatter。
#[test]
fn astro_frontmatter_starts_only_at_the_first_line() {
    let (tokens, next) = lex("a.astro", "<p>Hello</p>", LineState::Start);
    assert_eq!(tokens[0], ("p".into(), TokenKind::Tag));
    assert_eq!(next, LineState::Normal);

    let (tokens, next) = lex("a.astro", "---", LineState::Normal);
    assert!(tokens.is_empty());
    assert_eq!(next, LineState::Normal);

    // 分隔线可以带行尾空白。
    let (_, next) = lex("a.astro", "---  ", LineState::Start);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));
}

/// frontmatter 中多行模板字符串里的 `---` 是 TypeScript 的内容，不结束 frontmatter。
#[test]
fn astro_fence_inside_a_template_literal_does_not_close_frontmatter() {
    let (_, next) = lex("a.astro", "---", LineState::Start);
    let (_, next) = lex("a.astro", "const md = `", next);
    let (tokens, next) = lex("a.astro", "---", next);
    assert_eq!(tokens, vec![("---".into(), TokenKind::String)]);
    let (_, next) = lex("a.astro", "`;", next);
    assert_eq!(next.embedded_language().map(|l| l.id), Some("typescript"));
    let (tokens, next) = lex("a.astro", "---", next);
    assert_eq!(tokens, vec![("---".into(), TokenKind::Decorator)]);
    assert_eq!(next, LineState::Normal);
}
