//! 编译后规则数据的格式：`cargo xtask syntax` 写出，运行时按同一格式读取。
//!
//! 整数一律按小端序存放。字符串存为数据内的偏移与长度；DFA 存为原始长度（4 字节）加 deflate
//! 压缩的数据，运行时解压到按 8 字节对齐的内存。

use crate::TokenKind;

/// 数据开头的标记。
pub const MAGIC: &[u8; 4] = b"WSYN";
/// 格式版本；读取时版本不同即视为没有编译后的规则。
pub const VERSION: u32 = 6;

/// 规则的类别：前三项是引擎内部使用的类别，其余与 [`TokenKind`] 一一对应。
pub const KINDS: &[(&str, Option<TokenKind>)] = &[
    ("text", Some(TokenKind::Text)),
    ("skip", Some(TokenKind::Text)),
    ("word", None),
    ("keyword", Some(TokenKind::Keyword)),
    ("builtin", Some(TokenKind::Builtin)),
    ("type", Some(TokenKind::Type)),
    ("string", Some(TokenKind::String)),
    ("escape", Some(TokenKind::Escape)),
    ("number", Some(TokenKind::Number)),
    ("comment", Some(TokenKind::Comment)),
    ("function", Some(TokenKind::Function)),
    ("decorator", Some(TokenKind::Decorator)),
    ("property", Some(TokenKind::Property)),
    ("variable", Some(TokenKind::Variable)),
    ("tag", Some(TokenKind::Tag)),
    ("attribute", Some(TokenKind::Attribute)),
    ("heading", Some(TokenKind::Heading)),
    ("emphasis", Some(TokenKind::Emphasis)),
    ("strong", Some(TokenKind::Strong)),
    ("link", Some(TokenKind::Link)),
    ("inserted", Some(TokenKind::Inserted)),
    ("deleted", Some(TokenKind::Deleted)),
    ("warning", Some(TokenKind::Warning)),
    ("separator", Some(TokenKind::Separator)),
];
/// 普通文本。
pub const TEXT: u8 = 0;
/// 空白：按普通文本绘制，不算作有意义的 token（不影响「前一个 token」）。
pub const SKIP: u8 = 1;
/// 字符串的类别。
pub const STRING: u8 = 6;
/// 标识符：按关键字表分类，不是关键字时交给角色推断。
pub const WORD: u8 = 2;

/// 规则匹配后的动作。
pub mod action {
    /// 不改变模式。
    pub const NONE: u8 = 0;
    /// 进入 `arg` 指定的模式。
    pub const PUSH: u8 = 1;
    /// 回到上一层模式。
    pub const POP: u8 = 2;
    /// 把当前模式换成 `arg` 指定的模式。
    pub const SWITCH: u8 = 3;
    /// 当前模式的括号计数加一。
    pub const OPEN: u8 = 4;
    /// 括号计数减一；计数为零时回到上一层模式。
    pub const CLOSE: u8 = 5;
    /// 嵌入 `arg` 指定的语言，直到遇到定界符。
    pub const EMBED: u8 = 6;
    /// 嵌入匹配文字中信息字符串指明的语言，直到遇到定界符。
    pub const EMBED_INFO: u8 = 7;
}

/// 规则的标志位。
pub mod rule_flags {
    /// 匹配的 token 算作值（其后的 `/` 是除号）。
    pub const VALUE: u8 = 1;
    /// 匹配的 token 不算作值。
    pub const NOT_VALUE: u8 = 2;
    /// 定界符取匹配文字开头同一字符的连续部分（代码块的围栏）。
    pub const DELIM_RUN: u8 = 4;
    /// 定界符只在独占一行时结束（here 文档、代码块）。
    pub const DELIM_LINE: u8 = 8;
    /// 匹配开头的空格与制表符按普通文本着色（缩进的列表标记）。
    pub const LEAD_SPACE: u8 = 16;
    /// 进入的模式从下一行开始生效（here 文档的内容从开始标记的下一行起）。
    pub const NEXT_LINE: u8 = 32;
    /// 独占一行的定界符只在嵌入的代码不在字符串或注释中时结束（Astro 的 frontmatter）。
    pub const DELIM_CODE: u8 = 64;
}

/// 模式的标志位。
pub mod mode_flags {
    /// 行尾自动回到上一层模式。
    pub const EOL_POP: u8 = 1;
    /// 内容一直延续到动态定界符为止。
    pub const UNTIL_DELIM: u8 = 2;
    /// 定界符只在独占一行时结束。
    pub const DELIM_LINE: u8 = 4;
    /// 结束行可以缩进。
    pub const DELIM_INDENT: u8 = 8;
    /// 没有规则匹配时不消耗字符，回到上一层模式继续分析（表达式结束）。
    pub const FALLTHROUGH: u8 = 16;
    /// 结束行以定界符开头、之后不是名字字符即可（PHP 的 `EOT;`）。
    pub const DELIM_PREFIX: u8 = 32;
    /// 内容延续到缩进不深于开始处所在列的非空行为止（YAML 的块标量）。
    pub const UNTIL_DEDENT: u8 = 64;
}

/// 角色推断的条件。
pub mod role {
    /// 前一个有意义的 token 的文字在集合中。
    pub const AFTER: u8 = 0;
    /// 后一个有意义的 token 的文字以集合中的某一项开头。
    pub const BEFORE: u8 = 1;
    /// 首字母是大写字母。
    pub const CAPITALIZED: u8 = 2;
}

/// 读取编译后数据的游标。
pub struct Reader<'a> {
    /// 完整的数据。
    pub bytes: &'a [u8],
    /// 当前位置。
    pub at: usize,
}

impl<'a> Reader<'a> {
    /// 从 `at` 处开始读取。
    pub fn new(bytes: &'a [u8], at: usize) -> Self {
        Self { bytes, at }
    }

    /// 读取一个字节。
    pub fn u8(&mut self) -> u8 {
        let b = self.bytes[self.at];
        self.at += 1;
        b
    }

    /// 读取一个 `u16`。
    pub fn u16(&mut self) -> u16 {
        let v = u16::from_le_bytes([self.bytes[self.at], self.bytes[self.at + 1]]);
        self.at += 2;
        v
    }

    /// 读取一个 `u32`。
    pub fn u32(&mut self) -> u32 {
        let b = &self.bytes[self.at..self.at + 4];
        self.at += 4;
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    }

    /// 读取一段字节（偏移与长度）。
    pub fn slice(&mut self) -> &'a [u8] {
        let (off, len) = (self.u32() as usize, self.u32() as usize);
        &self.bytes[off..off + len]
    }

    /// 读取一个字符串（偏移与长度）。
    pub fn str(&mut self) -> &'a str {
        std::str::from_utf8(self.slice()).unwrap_or("")
    }
}

/// 写出编译后数据的缓冲，供 `xtask` 使用。
#[derive(Default)]
pub struct Writer {
    /// 已写出的字节。
    pub bytes: Vec<u8>,
}

impl Writer {
    /// 写一个字节。
    pub fn u8(&mut self, v: u8) {
        self.bytes.push(v);
    }

    /// 写一个 `u16`。
    pub fn u16(&mut self, v: u16) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }

    /// 写一个 `u32`。
    pub fn u32(&mut self, v: u32) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }

    /// 在 `at` 处改写一个 `u32`（回填偏移）。
    pub fn patch(&mut self, at: usize, v: u32) {
        self.bytes[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// 补零到 8 字节对齐。
    pub fn align(&mut self) {
        while !self.bytes.len().is_multiple_of(8) {
            self.bytes.push(0);
        }
    }
}

/// 关键字表使用的散列（FNV-1a）。
pub fn hash(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811C_9DC5;
    for &b in bytes {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}
