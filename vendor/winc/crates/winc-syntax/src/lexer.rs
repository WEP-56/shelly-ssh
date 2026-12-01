//! 逐行词法分析的接口：[`Token`]、[`TokenKind`] 与跨行的 [`LineState`]。
//!
//! 分析由编译后的规则完成（`dfa` 模块）；跨行的结构（块注释、多行字符串、嵌入的代码）以模式栈
//! 的形式驻留，行首状态只是一个编号，调用方按行保存。

use crate::lang::Language;

/// 行开头的词法状态：上一行是否停在尚未结束的结构中。
///
/// 大小不超过 4 字节，可以每行存一项放在 [`crate::Highlighter`] 的状态表里。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LineState {
    /// 没有跨越行首的结构。
    #[default]
    Normal,
    /// 文件的第一行：有只用于第一行的规则时（Astro 的 frontmatter）与 [`LineState::Normal`]
    /// 不同。
    Start,
    /// 编译后规则的模式栈，值是驻留表中的编号（见 `dfa` 模块）。
    Compiled(u16),
}

const _: () = assert!(size_of::<LineState>() <= 4);

impl LineState {
    /// 返回行首所在内嵌代码（`<script>`、`<style>`、Markdown 代码块）的语言，`<style>` 按 CSS。
    pub fn embedded_language(self) -> Option<&'static Language> {
        crate::dfa::embedded_language(self)
    }

    /// 行首是否处于跨行的非普通代码结构中。
    ///
    /// 多行字符串、块注释、标签内部、内嵌代码与代码块等结构中的行都是这样的行。文件第一行和
    /// Astro 模板中的 frontmatter 属于代码，不算其中；frontmatter 内容按其中代码的状态判断。
    /// 字符串插值内部的代码同样不算。
    pub fn is_quoted(self) -> bool {
        crate::dfa::is_quoted(self)
    }

    /// 是否在 Astro 文件开头的 frontmatter 中（包括结束的分隔行所在的行首）。
    pub fn in_frontmatter(self) -> bool {
        crate::dfa::in_frontmatter(self)
    }
}

/// [`Token`] 的类别，决定高亮使用主题中的哪种颜色。
///
/// 类别按词法结构划分，主题可以把几种类别映射到同一种颜色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// 普通文本：没有被任何 token 覆盖的部分。
    Text,
    /// 语言关键字。
    Keyword,
    /// 内置常量、内置函数和内置类型名（语言表中列出的名字）。
    Builtin,
    /// 按命名习惯识别的类型名（首字母大写的名字）。
    Type,
    /// 字符串或字符字面量。
    String,
    /// 字符串中的转义序列（`\n`、`\u{1F600}`），以及标记语言的字符实体（`&amp;`）。
    Escape,
    /// 数字字面量，以及样式表中的十六进制颜色。
    Number,
    /// 注释。
    Comment,
    /// 函数名：后面紧跟 `(` 的标识符。
    Function,
    /// 装饰器、注解、属性，以及以 `#` 开头的预处理指令。
    Decorator,
    /// 配置文件中的键、样式表中的属性名。
    Property,
    /// 变量引用（`$name`、`%VAR%`），以及符号（Ruby、Elixir 的 `:name`）。
    Variable,
    /// 标记语言的标签名、样式表选择器中的元素名。
    Tag,
    /// 标记语言的属性名、样式表选择器中的类名和 id。
    Attribute,
    /// 标题：Markdown 的标题行、TOML 的表头、INI 的节名。
    Heading,
    /// Markdown 的强调（`*a*`）、删除线（`~~a~~`）与高亮（`==a==`）。
    Emphasis,
    /// Markdown 的加粗（`**a**`）。
    Strong,
    /// Markdown 的链接文字与自动链接。
    Link,
    /// 差异文件中新增的行，以及日志中的信息级别。
    Inserted,
    /// 差异文件中删除的行，以及日志中的错误级别。
    Deleted,
    /// 日志中的警告级别。
    Warning,
    /// 表格（CSV、TSV）中分列的字符，颜色较淡（见 [`crate::columns`]）。
    Separator,
}

/// 行内需要着色的一段文本。
///
/// 范围用行内字符偏移表示，没有被任何 token 覆盖的部分按普通文本绘制。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token {
    /// 起点（行内字符偏移，从 0 起，包含）。
    pub start: usize,
    /// 终点（行内字符偏移，从 0 起，不含）。
    pub end: usize,
    /// 着色使用的类别。
    pub kind: TokenKind,
}

/// 对一行做词法分析，生成 token 并返回下一行开头的状态。
///
/// `chars` 是这一行的字符（不含换行符），`state` 是这一行开头的状态；`tokens` 先被清空，
/// 之后按位置从小到大存放本行的 token。
pub fn highlight_line(
    language: &Language,
    chars: &[char],
    state: LineState,
    tokens: &mut Vec<Token>,
) -> LineState {
    thread_local! {
        static LINE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }
    LINE.with_borrow_mut(|line| {
        line.clear();
        line.extend(chars);
        highlight_text(language, line, state, tokens)
    })
}

/// 同 [`highlight_line`]，输入是这一行的 UTF-8 文本；token 的范围仍是字符偏移。
///
/// 规则按字节匹配；调用方持有文本时使用本函数，省去字符与 UTF-8 之间的转换。
pub fn highlight_text(
    language: &Language,
    line: &str,
    state: LineState,
    tokens: &mut Vec<Token>,
) -> LineState {
    match language.compiled {
        Some(index) => crate::dfa::highlight(index, line, state, tokens),
        None => {
            tokens.clear();
            LineState::Normal
        }
    }
}

/// 只推算下一行开头的状态，不生成 token。
pub(crate) fn scan_line(language: &Language, line: &str, state: LineState) -> LineState {
    match language.compiled {
        Some(index) => crate::dfa::scan(index, line, state),
        None => LineState::Normal,
    }
}

#[cfg(test)]
mod tests;
