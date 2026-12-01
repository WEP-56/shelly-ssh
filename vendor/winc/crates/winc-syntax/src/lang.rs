//! 语言的元数据：文件类型识别、注释符与编辑行为，以及全部语言的列表。
//!
//! 每种语言的数据由 `languages/` 中的定义生成（`generated.rs`），词法规则在编译后的规则数据中；
//! 本模块只提供查找与识别。

mod generated;

/// 一种语言的元数据，全部是静态数据。
#[derive(Debug)]
pub struct Language {
    /// 语言的唯一标识，小写，用于按 id 查找（例如 `rust`、`cpp`）。
    pub id: &'static str,
    /// 状态栏上显示的名字（例如 `Rust`、`C++`）。
    pub name: &'static str,
    /// 文件扩展名（不含点，小写），用于按扩展名识别。
    pub extensions: &'static [&'static str],
    /// 需要按完整文件名识别的文件（例如 `Makefile`、`.gitignore`），区分大小写。
    pub file_names: &'static [&'static str],
    /// 按文件名开头识别的文件（例如 `Dockerfile.` 对应 `Dockerfile.dev`），区分大小写。
    ///
    /// 优先于扩展名：`Dockerfile.dev` 的扩展名 `dev` 不对应任何语言。
    pub name_prefixes: &'static [&'static str],
    /// 首行 `#!` 中的解释器名（例如 `python`、`bash`），用于识别没有扩展名的脚本。
    ///
    /// 解释器名去掉路径和末尾的版本号（`/usr/bin/python3.12` 为 `python`），`env` 取其后的参数。
    pub interpreters: &'static [&'static str],
    /// 编译后规则中的下标；纯文本为 `None`。
    pub compiled: Option<u8>,
    /// 名字是否不区分大小写（SQL 为真），用于查找用法。
    pub ignore_case: bool,
    /// 行注释符；语言没有行注释时为空。第一个用于切换注释。
    pub line_comments: &'static [&'static str],
    /// 块注释的开头与结尾；语言没有块注释时为空。
    pub block_comments: &'static [(&'static str, &'static str)],
    /// 块注释是否可以嵌套（Rust、Swift、Haskell 的 `/* /* */ */`）。
    pub nested_comments: bool,
    /// 单引号是否界定字符串，决定键入单引号时是否自动配对。
    pub single_quote_string: bool,
    /// 反引号是否界定字符串，决定键入反引号时是否自动配对。
    pub backtick_string: bool,
    /// 是否支持三引号字符串（文档字符串）。
    pub triple_quotes: bool,
    /// 长注释的开头（Lua 的 `--[[`、`CMake` 的 `#[[`），用于提取符号的说明；不支持时为 `None`。
    pub long_brackets: Option<&'static str>,
    /// 是否自动配对中文标点（`「」`、`《》` 等），用于文档类语言。
    pub cjk_pairs: bool,
    /// 字符串中的名字是否算作用法（样式表与标记语言中的类名、id）。
    pub names_in_strings: bool,
    /// 选中文字后键入时包围选区、而不替换选区的字符。
    ///
    /// 括号和引号对所有语言都会包围选区，不列在此字段中。Markdown 为 `*`、`_`、`~`、`$`，
    /// 对应 GFM 的强调、删除线标记与常用的数学公式定界符：输入两个 `*` 得到粗体标记。
    pub surround: &'static [char],
    /// 除字母、数字和 `_` 外，名字中间还可以有的字符（CSS 类名和 Clojure 中的 `-`、JS 中的
    /// `$`），用于转到定义和查找用法时取光标处的名字。
    pub name_chars: &'static [char],
    /// 只能出现在名字开头的字符，可以连写（PHP 的 `$name`、Ruby 的 `@name`、`@@name`）。
    pub name_sigils: &'static [char],
    /// 只能出现在名字末尾的一个字符（Ruby、Elixir 的 `valid?`、`save!`）。
    pub name_suffixes: &'static [char],
    /// 回车时，光标之前最近的非空白字符是这些字符则多缩进一级。
    pub indent_after: &'static [char],
    /// 回车时，光标之前以开始标签（如 `<div class="a">`）结尾则多缩进一级（HTML、XML）。
    ///
    /// 结束标签、自闭合标签、空元素（`<br>`）和同一行里闭合的标签不算，缩进规则见
    /// [`winc_core::edit::newline`]。
    pub tag_indent: bool,
    /// 一级缩进的文字。
    pub indent_unit: &'static str,
    /// 是否有只用于文件第一行的规则（见 [`Language::start_state`]）。
    pub first_line: bool,
}

/// 彼此之间可以引用名字的语言：同一组中，一种语言定义的名字可能在另一种语言的文件中使用。
///
/// 查找用法时只看与当前文件相关的语言，其他语言（文档、数据文件）中同名的文字不算用法。
const RELATED: &[&[&str]] = &[
    &["c", "cpp", "objective-c", "objective-cpp"],
    &[
        "javascript",
        "typescript",
        "arkts",
        "html",
        "vue",
        "svelte",
        "astro",
        "liquid",
        "nunjucks",
        "wxml",
        "wxs",
    ],
    &[
        "css", "scss", "sass", "less", "html", "vue", "svelte", "astro", "liquid", "nunjucks",
        "wxml", "wxss",
    ],
    &["java", "kotlin", "scala", "groovy"],
    &["shell", "dockerfile", "makefile"],
    &["elixir", "erlang"],
    &["csharp", "fsharp"],
];

impl Language {
    /// 返回一个会被识别为这种语言的文件名：`stem` 加上第一个扩展名；没有扩展名的语言用第一个
    /// 按完整文件名识别的名字（如 `Makefile`），两者都没有时为 `None`。
    pub fn file_name(&self, stem: &str) -> Option<String> {
        match (self.extensions.first(), self.file_names.first()) {
            (Some(extension), _) => Some(format!("{stem}.{extension}")),
            (None, Some(name)) => Some((*name).to_owned()),
            (None, None) => None,
        }
    }

    /// 是否与 `other` 是同一种语言，或者同属一组相关的语言（`RELATED`）。
    pub fn is_related(&self, other: &Language) -> bool {
        self.id == other.id
            || RELATED
                .iter()
                .any(|group| group.contains(&self.id) && group.contains(&other.id))
    }

    /// `c` 是否可以作为名字中的字符（字母、数字、`_` 和 [`Language::name_chars`]）。
    pub fn is_name_char(&self, c: char) -> bool {
        c.is_alphanumeric() || c == '_' || self.name_chars.contains(&c)
    }

    /// `word` 是否是一个名字。
    ///
    /// 名字以可选的前缀字符开头，主体是字母、`_` 或 [`Language::name_chars`]，末尾可以有一个后缀
    /// 字符。
    pub fn is_name(&self, word: &str) -> bool {
        let body = word.trim_start_matches(|c| self.name_sigils.contains(&c));
        let body = match body.chars().last() {
            Some(c) if self.name_suffixes.contains(&c) => &body[..body.len() - c.len_utf8()],
            _ => body,
        };
        let mut chars = body.chars();
        chars
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_' || self.name_chars.contains(&c))
            && chars.all(|c| self.is_name_char(c))
    }

    /// 返回 `chars` 中第 `col` 个字符处（或紧挨在它之前）的名字的字符范围。
    ///
    /// 该位置没有名字时返回 `None`。
    ///
    /// 范围包含开头的前缀字符（[`Language::name_sigils`]）和末尾的后缀字符（见
    /// [`Language::is_name`]）。
    pub fn name_range(&self, chars: &[char], col: usize) -> Option<std::ops::Range<usize>> {
        let inside = |k: usize| chars.get(k).is_some_and(|&c| self.is_name_char(c));
        let at = if inside(col) {
            col
        } else if col > 0 && inside(col - 1) {
            col - 1
        } else {
            return None;
        };
        let mut start = at;
        while start > 0 && self.is_name_char(chars[start - 1]) {
            start -= 1;
        }
        while start > 0 && self.name_sigils.contains(&chars[start - 1]) {
            start -= 1;
        }
        let mut end = at + 1;
        while end < chars.len() && self.is_name_char(chars[end]) {
            end += 1;
        }
        if chars
            .get(end)
            .is_some_and(|c| self.name_suffixes.contains(c))
        {
            end += 1;
        }
        let word: String = chars[start..end].iter().collect();
        self.is_name(&word).then_some(start..end)
    }

    /// 返回切换注释时插入的注释前缀；语言没有行注释时返回 `None`。
    ///
    /// 行注释符之后加一个空格（`# `、`; `、`:: `）；已经以空格结尾的（批处理的 `REM `）原样返回。
    pub fn comment_prefix(&self) -> Option<&'static str> {
        self.line_comments.first().map(|&c| match c {
            "#" => "# ",
            "//" => "// ",
            "--" => "-- ",
            ";" => "; ",
            "%" => "% ",
            "::" => ":: ",
            other => other,
        })
    }

    /// 返回从文件第一行开始高亮时的行首状态。
    ///
    /// 有只用于第一行的规则时（Astro 的首行 `---` 开始 frontmatter）从
    /// [`crate::LineState::Start`] 开始，其余语言与 [`crate::LineState::Normal`] 相同。
    pub fn start_state(&self) -> crate::LineState {
        if self.first_line {
            crate::LineState::Start
        } else {
            crate::LineState::Normal
        }
    }
}

/// 纯文本的元数据，也是各语言没有写出的字段的默认值。
const DEFAULT: Language = Language {
    id: "text",
    name: "Plain Text",
    extensions: &[],
    file_names: &[],
    name_prefixes: &[],
    interpreters: &[],
    compiled: None,
    ignore_case: false,
    line_comments: &[],
    block_comments: &[],
    nested_comments: false,
    single_quote_string: false,
    backtick_string: false,
    triple_quotes: false,
    long_brackets: None,
    cjk_pairs: false,
    names_in_strings: false,
    surround: &[],
    name_chars: &[],
    name_sigils: &[],
    name_suffixes: &[],
    indent_after: &[],
    tag_indent: false,
    indent_unit: "    ",
    first_line: false,
};

/// 纯文本：没有高亮规则，识别不出语言时使用。
static PLAIN: Language = DEFAULT;

/// 返回支持高亮的全部语言（不含纯文本），顺序与识别时一致。
pub fn languages() -> &'static [&'static Language] {
    generated::LANGUAGES
}

/// 按 id 或状态栏上显示的名字查找语言，不区分大小写（例如 `json`、`JSON`、`c++`）。
///
/// 纯文本不在查找范围内；找不到时返回 `None`。
pub fn find(key: &str) -> Option<&'static Language> {
    languages()
        .iter()
        .find(|l| l.id.eq_ignore_ascii_case(key) || l.name.eq_ignore_ascii_case(key))
        .copied()
}

/// 按 id 查找语言（区分大小写），包括纯文本 `text`；找不到时返回 `None`。
///
/// 用于读回保存过的语言 id：只按 id 查找，不按名字查找。
pub fn by_id(id: &str) -> Option<&'static Language> {
    if id == PLAIN.id {
        return Some(&PLAIN);
    }
    languages().iter().find(|l| l.id == id).copied()
}

/// 代码块信息字符串中常用、但既不是语言 id 也不是扩展名的写法，以及对应的语言 id。
const FENCE_ALIASES: &[(&str, &str)] = &[
    ("make", "makefile"),
    ("objc", "objective-c"),
    ("golang", "go"),
    ("docker", "dockerfile"),
    ("pwsh", "powershell"),
    ("terraform", "hcl"),
    ("console", "shell"),
];

/// 返回 Markdown 代码块信息字符串（```` ```rust ````、```` ```js {1,3} ````）指明的语言在
/// [`languages`] 中的下标；认不出时返回 `None`。
///
/// 取信息字符串的第一个单词，依次按语言 id 或名字、[`FENCE_ALIASES`] 中的常用写法、扩展名查找。
pub(crate) fn fence_language(info: &str) -> Option<u8> {
    let word = info
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}'))
        .find(|w| !w.is_empty())?
        .trim_start_matches('.');
    let language = find(word)
        .or_else(|| {
            FENCE_ALIASES
                .iter()
                .find(|(alias, _)| alias.eq_ignore_ascii_case(word))
                .and_then(|(_, id)| find(id))
        })
        .or_else(|| {
            let language = detect(&format!("x.{word}"));
            (!std::ptr::eq(language, &PLAIN)).then_some(language)
        })?;
    let index = languages()
        .iter()
        .position(|l| std::ptr::eq(*l, language))?;
    u8::try_from(index).ok()
}

/// 返回 [`languages`] 中下标为 `index` 的语言；超出范围时返回 `None`。
pub(crate) fn language_at(index: u8) -> Option<&'static Language> {
    languages().get(usize::from(index)).copied()
}

/// 按文件名识别语言，依次匹配完整文件名、文件名开头和扩展名（不区分大小写）。
///
/// 都认不出时返回纯文本的规则。
pub fn detect(file_name: &str) -> &'static Language {
    if let Some(language) = languages()
        .iter()
        .find(|l| l.file_names.contains(&file_name))
    {
        return language;
    }

    if let Some(language) = languages()
        .iter()
        .find(|l| l.name_prefixes.iter().any(|p| file_name.starts_with(p)))
    {
        return language;
    }

    let extension = file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase());

    if let Some(extension) = extension {
        if let Some(language) = languages()
            .iter()
            .find(|l| l.extensions.contains(&extension.as_str()))
        {
            return language;
        }
        // 轮转的日志在扩展名之后带序号或日期（`app.log.1`、`app.log.2026-11-16`）。
        let rotated =
            !extension.is_empty() && extension.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        if rotated && let Some((stem, _)) = file_name.rsplit_once('.') {
            let stem = stem.to_ascii_lowercase();
            if stem.rsplit_once('.').is_some_and(|(_, ext)| ext == "log") {
                return &generated::LOG;
            }
        }
    }

    &PLAIN
}

/// 按文件名识别语言，认不出时再按首行 `first_line` 的 `#!` 行识别解释器（见
/// [`Language::interpreters`]）。
pub fn detect_with_first_line(file_name: &str, first_line: &str) -> &'static Language {
    let language = detect(file_name);
    if !std::ptr::eq(language, &PLAIN) {
        return language;
    }
    shebang(first_line).unwrap_or(language)
}

/// 按 `#!` 行识别语言；行首不是 `#!` 或解释器不认识时返回 `None`。
fn shebang(line: &str) -> Option<&'static Language> {
    let mut words = line.strip_prefix("#!")?.split_whitespace();
    let mut program = words.next()?.rsplit('/').next()?;
    // `#!/usr/bin/env -S python3 -u`：`env` 之后第一个不是选项的参数才是解释器。
    if program == "env" {
        program = words.find(|w| !w.starts_with('-'))?;
    }
    let name = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    languages()
        .iter()
        .find(|l| l.interpreters.contains(&name))
        .copied()
}

#[cfg(test)]
mod tests;
