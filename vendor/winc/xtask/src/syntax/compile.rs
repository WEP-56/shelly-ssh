//! 把语言定义编译成运行时读取的数据：每个模式一个 DFA，加上规则表、关键字表与角色规则。

use std::collections::HashMap;

use regex_automata::dfa::{Automaton, StartKind, dense};
use regex_automata::util::syntax;
use regex_automata::{Anchored, Input, MatchKind};
use winc_syntax::dfa_format::{
    self as format, KINDS, WORD, Writer, action, mode_flags, role, rule_flags,
};

use super::parse::{Def, Item, RuleDef};

/// 编译一种语言时的统计，用于报告体积。
#[derive(Debug, Default, Clone)]
pub struct Stats {
    /// 语言 id。
    pub id: String,
    /// 模式数。
    pub modes: usize,
    /// 规则数。
    pub rules: usize,
    /// 关键字数。
    pub keywords: usize,
    /// DFA 的字节数。
    pub dfa_bytes: usize,
    /// 全部改用稀疏表时 DFA 的字节数。
    pub sparse_bytes: usize,
    /// 全部改用稠密表时 DFA 的字节数。
    pub dense_bytes: usize,
    /// 这种语言占用的总字节数（元数据与数据池）。
    pub total_bytes: usize,
}

/// 编译全部语言，返回数据与各语言的统计。
pub fn compile(
    defs: &[Def],
    shared: &HashMap<String, Vec<Item>>,
) -> Result<(Vec<u8>, Vec<Stats>), String> {
    let mut pool = Pool::default();
    let mut metas = Vec::new();
    let mut stats = Vec::new();
    for def in defs {
        let before = pool.bytes.len();
        let mut meta = Writer::default();
        let mut s = language(def, shared, &mut pool, &mut meta)?;
        s.total_bytes = pool.bytes.len() - before + meta.bytes.len();
        metas.push(meta.bytes);
        stats.push(s);
    }
    pool.align();
    let header = 16;
    let meta_at = header + pool.bytes.len();
    let mut out = Writer::default();
    out.bytes.extend_from_slice(format::MAGIC);
    out.u32(format::VERSION);
    out.u32(meta_at as u32);
    out.u32(defs.len() as u32);
    out.bytes.extend_from_slice(&pool.bytes);
    // 元数据开头是各语言记录的偏移。
    let mut at = meta_at + 4 * metas.len();
    for m in &metas {
        out.u32(at as u32);
        at += m.len();
    }
    for m in metas {
        out.bytes.extend_from_slice(&m);
    }
    Ok((out.bytes, stats))
}

/// 数据开头的长度；数据池中的偏移加上此长度，得到在整份数据中的位置。
const HEADER: usize = 16;

/// 数据池：字符串与 DFA；相同的 DFA（继承来的模式）只存一份。
#[derive(Default)]
struct Pool {
    /// 已写出的字节。
    bytes: Vec<u8>,
    /// 已存放的 DFA 及其位置。
    seen: HashMap<Vec<u8>, (u32, u32)>,
}

impl Pool {
    /// 补零到 8 字节对齐。
    fn align(&mut self) {
        while !self.bytes.len().is_multiple_of(8) {
            self.bytes.push(0);
        }
    }
}

/// 压缩一个 DFA：开头 4 字节是原始长度，之后是 deflate 数据；空的 DFA 保持为空。
fn pack(bytes: &[u8]) -> Vec<u8> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let mut out = (bytes.len() as u32).to_le_bytes().to_vec();
    out.extend(miniz_oxide::deflate::compress_to_vec(bytes, 10));
    out
}

/// 把字节放进数据池，返回在整份数据中的偏移与长度；`align` 为真时按 8 字节对齐并去重。
fn add(pool: &mut Pool, bytes: &[u8], align: bool) -> (u32, u32) {
    if align {
        if let Some(&at) = pool.seen.get(bytes) {
            return at;
        }
        pool.align();
    }
    let at = ((HEADER + pool.bytes.len()) as u32, bytes.len() as u32);
    pool.bytes.extend_from_slice(bytes);
    if align {
        pool.seen.insert(bytes.to_vec(), at);
    }
    at
}

/// 写一个字符串（偏移与长度）。
fn put_str(meta: &mut Writer, pool: &mut Pool, s: &str) {
    let (at, len) = add(pool, s.as_bytes(), false);
    meta.u32(at);
    meta.u32(len);
}

/// 返回类别名在 [`KINDS`] 中的下标。
fn kind(name: &str, at: &str) -> Result<u8, String> {
    KINDS
        .iter()
        .position(|k| k.0 == name)
        .map(|i| i as u8)
        .ok_or_else(|| {
            let all: Vec<&str> = KINDS.iter().map(|k| k.0).collect();
            format!("{at}: unknown kind `{name}` (one of {})", all.join(", "))
        })
}

/// 去掉字符串开头的引号标记。
fn unquote(s: &str) -> &str {
    s.strip_prefix('"').unwrap_or(s)
}

/// 编译后的一条规则。
struct Rule {
    /// 类别。
    kind: u8,
    /// 动作。
    action: u8,
    /// 动作参数（模式下标）。
    arg: u16,
    /// 标志。
    flags: u8,
    /// 定界符的去除字符集。
    trim: String,
    /// 定界符模板。
    template: String,
    /// 嵌入的语言。
    target: String,
    /// 匹配末尾不属于本 token 的字节数。
    ahead: u8,
    /// 匹配开头按普通文本着色的字节数。
    lead: u8,
    /// 按普通文本着色的前文的正则。
    lead_re: Option<String>,
    /// 不消耗的后文的正则。
    ahead_re: Option<String>,
    /// 规则本身的正则与出处（有前文或后文时单独编译）。
    body: (String, String),
    /// 仅在前一个 token 是值（`Some(true)`）或不是值（`Some(false)`）时使用。
    when: Option<bool>,
    /// 类别为 `word` 时，不是关键字的标识符的类别。
    fallback: u8,
}

/// 展开模式中的片段。
fn expand(
    items: &[Item],
    def: &Def,
    shared: &HashMap<String, Vec<Item>>,
    depth: usize,
    out: &mut Vec<RuleDef>,
) -> Result<(), String> {
    for item in items {
        match item {
            Item::Rule(r) => out.push(r.clone()),
            Item::Fragment(name, at) => {
                if depth > 8 {
                    return Err(format!("{at}: fragments nest too deeply"));
                }
                let f = def
                    .fragments
                    .get(name)
                    .or_else(|| shared.get(name))
                    .ok_or_else(|| format!("{at}: unknown fragment `@{name}`"))?;
                expand(f, def, shared, depth + 1, out)?;
            }
        }
    }
    Ok(())
}

/// 编译一种语言，元数据写入 `meta`，DFA 与字符串写入 `pool`。
fn language(
    def: &Def,
    shared: &HashMap<String, Vec<Item>>,
    pool: &mut Pool,
    meta: &mut Writer,
) -> Result<Stats, String> {
    let mut stats = Stats {
        id: def.id.clone(),
        modes: def.modes.len(),
        ..Stats::default()
    };
    if def.modes.is_empty() {
        return Err(format!(
            "{}: a language needs at least one mode",
            def.file.display()
        ));
    }
    let names: HashMap<&str, u16> = def
        .modes
        .iter()
        .enumerate()
        .map(|(i, m)| (m.name.as_str(), i as u16))
        .collect();
    check_bases(def, &names)?;
    put_str(meta, pool, &def.id);
    let flags_at = meta.bytes.len();
    meta.u32(u32::from(def.ignore_case));
    let first_line = match &def.first_line {
        Some(name) => *names.get(name.as_str()).ok_or_else(|| {
            format!(
                "{}: unknown mode `{name}` in `first-line`",
                def.file.display()
            )
        })?,
        None => u16::MAX,
    };
    meta.u16(first_line);
    meta.u32(def.modes.len() as u32);

    let mut rules: Vec<Rule> = Vec::new();
    for mode in &def.modes {
        let mut defs = Vec::new();
        expand(&mode.items, def, shared, 0, &mut defs)?;
        let first = rules.len();
        for r in &defs {
            rules.push(rule(r, &names)?);
        }
        let mut flags = 0;
        let mut mode_kind = 0;
        let mut base = u16::MAX;
        let mut close = None;
        let mut options = mode.options.iter();
        while let Some(o) = options.next() {
            match o.as_str() {
                "kind" => {
                    let k = options
                        .next()
                        .ok_or_else(|| format!("{}: `kind` needs a value", mode.at))?;
                    mode_kind = kind(k, &mode.at)?;
                }
                "eol-pop" => flags |= mode_flags::EOL_POP,
                "until-delim" => flags |= mode_flags::UNTIL_DELIM,
                "line" => flags |= mode_flags::DELIM_LINE,
                "indent" => flags |= mode_flags::DELIM_INDENT,
                "fallthrough" => flags |= mode_flags::FALLTHROUGH,
                "prefix" => flags |= mode_flags::DELIM_PREFIX,
                "until-dedent" => flags |= mode_flags::UNTIL_DEDENT,
                "close" => {
                    let k = options
                        .next()
                        .ok_or_else(|| format!("{}: `close` needs a kind", mode.at))?;
                    close = Some(kind(k, &mode.at)?);
                }
                // 继承时整体替换父语言的同名模式，在读取定义时已处理。
                "replace" => {}
                "base" => {
                    let b = options
                        .next()
                        .ok_or_else(|| format!("{}: `base` needs a mode", mode.at))?;
                    base = *names
                        .get(b.as_str())
                        .ok_or_else(|| format!("{}: unknown base mode `{b}`", mode.at))?;
                }
                other => return Err(format!("{}: unknown mode option `{other}`", mode.at)),
            }
        }
        put_str(meta, pool, &mode.name);
        meta.u8(mode_kind);
        meta.u8(flags);
        meta.u8(u8::from(def.dense));
        let conditional = rules[first..].iter().any(|r| r.when.is_some());
        let variants: &[bool] = if defs.is_empty()
            && (base != u16::MAX
                || flags & (mode_flags::UNTIL_DELIM | mode_flags::UNTIL_DEDENT) != 0)
        {
            &[]
        } else if conditional {
            &[false, true]
        } else {
            &[false]
        };
        meta.u8(variants.len() as u8);
        meta.u16(base);
        meta.u8(close.unwrap_or(mode_kind));
        for &value in variants {
            let chosen: Vec<usize> = (first..rules.len())
                .filter(|&i| rules[i].when.is_none_or(|w| w == value))
                .collect();
            // 带前文与后文的规则在模式的 DFA 中按整体匹配。
            let whole: Vec<String> = chosen
                .iter()
                .map(|&i| {
                    let (rule, body) = (&rules[i], &defs[i - first].regex);
                    match (&rule.lead_re, &rule.ahead_re) {
                        (None, None) => body.clone(),
                        (lead, ahead) => format!(
                            "(?:{})(?:{body})(?:{})",
                            lead.as_deref().unwrap_or(""),
                            ahead.as_deref().unwrap_or("")
                        ),
                    }
                })
                .collect();
            let patterns: Vec<&str> = whole.iter().map(String::as_str).collect();
            let ats: Vec<&str> = chosen
                .iter()
                .map(|&i| defs[i - first].at.as_str())
                .collect();
            // 只在前一个 token 是值（或不是值）时可用的规则之外没有别的规则时，这一种情况不匹配。
            let bytes = if patterns.is_empty() {
                Vec::new()
            } else {
                stats.sparse_bytes += build(&patterns, &ats, true, &mode.at)?.len();
                stats.dense_bytes += build(&patterns, &ats, false, &mode.at)?.len();
                build(&patterns, &ats, !def.dense, &mode.at)?
            };
            stats.dfa_bytes += bytes.len();
            let (at, len) = add(pool, &pack(&bytes), true);
            meta.u32(at);
            meta.u32(len);
            meta.u32(chosen.len() as u32);
            for i in chosen {
                meta.u16(i as u16);
            }
        }
    }
    stats.rules = rules.len();
    // 起始模式之外的模式都在行尾退出、没有从下一行开始的模式与嵌入时，每行都从起始模式开始。
    let line_local = def.modes[1..]
        .iter()
        .all(|m| m.options.iter().any(|o| o == "eol-pop"))
        && def.first_line.is_none()
        && rules.iter().all(|r| {
            r.flags & rule_flags::NEXT_LINE == 0
                && !matches!(r.action, action::EMBED | action::EMBED_INFO)
        });
    // 第 2 位：每行从起始模式开始；第 3 位：规则的前文与本身也用稠密表。
    let flags = u32::from(def.ignore_case) | u32::from(line_local) << 1 | u32::from(def.dense) << 2;
    meta.patch(flags_at, flags);
    meta.u32(rules.len() as u32);
    for r in &rules {
        meta.u8(r.kind);
        meta.u8(r.action);
        meta.u16(r.arg);
        meta.u8(r.flags);
        put_str(meta, pool, &r.trim);
        put_str(meta, pool, &r.template);
        put_str(meta, pool, &r.target);
        meta.u8(r.ahead);
        meta.u8(r.lead);
        // 前文与规则本身各自的 DFA（稀疏表，只在这条规则匹配后使用）。
        let parts = r.lead_re.is_some() || r.ahead_re.is_some();
        for part in [r.lead_re.as_deref(), parts.then_some(r.body.0.as_str())] {
            let bytes = match part {
                Some(re) => build_part(re, &r.body.1, def.dense)?,
                None => Vec::new(),
            };
            let (at, len) = add(pool, &pack(&bytes), true);
            meta.u32(at);
            meta.u32(len);
        }
        meta.u8(r.fallback);
    }

    stats.keywords = keywords(def, pool, meta)?;
    roles(def, pool, meta)?;
    Ok(stats)
}

/// 写出关键字散列表，返回关键字数：容量是二的幂，至少为关键字数的两倍，线性探测。
fn keywords(def: &Def, pool: &mut Pool, meta: &mut Writer) -> Result<usize, String> {
    let mut words: Vec<(String, u8)> = Vec::new();
    for (k, list, _) in &def.keywords {
        let code = kind(k, &def.id)?;
        for w in list {
            let w = if def.ignore_case {
                w.to_ascii_lowercase()
            } else {
                w.clone()
            };
            if !words.iter().any(|(x, _)| *x == w) {
                words.push((w, code));
            }
        }
    }
    let cap = if words.is_empty() {
        0
    } else {
        (words.len() * 2).next_power_of_two().max(4)
    };
    let mut table: Vec<Option<usize>> = vec![None; cap];
    for (i, (w, _)) in words.iter().enumerate() {
        let mut slot = format::hash(w.as_bytes()) as usize & (cap - 1);
        while table[slot].is_some() {
            slot = (slot + 1) & (cap - 1);
        }
        table[slot] = Some(i);
    }
    meta.u32(cap as u32);
    for slot in table {
        match slot {
            Some(i) => {
                put_str(meta, pool, &words[i].0);
                meta.u8(words[i].1);
            }
            None => {
                meta.u32(0);
                meta.u32(0);
                meta.u8(0);
            }
        }
    }

    Ok(words.len())
}

/// 写出角色推断规则。
fn roles(def: &Def, pool: &mut Pool, meta: &mut Writer) -> Result<(), String> {
    meta.u32(def.roles.len() as u32);
    for r in &def.roles {
        meta.u8(kind(&r.from, &r.at)?);
        meta.u8(match r.cond.as_str() {
            "after" => role::AFTER,
            "before" => role::BEFORE,
            "capitalized" => role::CAPITALIZED,
            other => return Err(format!("{}: unknown role condition `{other}`", r.at)),
        });
        let set: Vec<&str> = r.set.iter().map(|s| unquote(s)).collect();
        put_str(meta, pool, &set.join("\0"));
        meta.u8(kind(&r.to, &r.at)?);
    }
    Ok(())
}

/// 检查 `base` 引用的模式存在且没有循环，层数不超过 8。
fn check_bases(def: &Def, names: &HashMap<&str, u16>) -> Result<(), String> {
    let base_of = |m: &super::parse::ModeDef| {
        let at = m.options.iter().position(|o| o == "base")?;
        m.options
            .get(at + 1)
            .and_then(|b| names.get(b.as_str()))
            .copied()
    };
    for mode in &def.modes {
        let mut next = base_of(mode);
        for _ in 0..8 {
            let Some(b) = next else {
                break;
            };
            next = base_of(&def.modes[usize::from(b)]);
        }
        if next.is_some() {
            return Err(format!(
                "{}: `base` modes form a cycle or nest too deeply",
                mode.at
            ));
        }
    }
    Ok(())
}

/// 编译一条规则的动作与选项。
fn rule(r: &RuleDef, names: &HashMap<&str, u16>) -> Result<Rule, String> {
    let mut out = Rule {
        kind: kind(&r.kind, &r.at)?,
        action: action::NONE,
        arg: 0,
        flags: 0,
        trim: String::new(),
        template: String::new(),
        target: String::new(),
        ahead: 0,
        lead: 0,
        lead_re: None,
        ahead_re: None,
        body: (r.regex.clone(), r.at.clone()),
        when: None,
        fallback: WORD,
    };
    let mut it = r.actions.iter();
    let mode = |name: Option<&String>| -> Result<u16, String> {
        let name = name.ok_or_else(|| format!("{}: expected a mode name", r.at))?;
        names
            .get(name.as_str())
            .copied()
            .ok_or_else(|| format!("{}: unknown mode `{name}`", r.at))
    };
    let set_action = |out: &mut Rule, a: u8| -> Result<(), String> {
        if out.action != action::NONE {
            return Err(format!(
                "{}: a rule has at most one of push/pop/switch/open/close/embed",
                r.at
            ));
        }
        out.action = a;
        Ok(())
    };
    while let Some(a) = it.next() {
        match a.as_str() {
            "push" => {
                set_action(&mut out, action::PUSH)?;
                out.arg = mode(it.next())?;
            }
            "switch" => {
                set_action(&mut out, action::SWITCH)?;
                out.arg = mode(it.next())?;
            }
            "pop" => set_action(&mut out, action::POP)?,
            "open" => set_action(&mut out, action::OPEN)?,
            "close" => set_action(&mut out, action::CLOSE)?,
            "embed" => {
                set_action(&mut out, action::EMBED)?;
                out.target = it
                    .next()
                    .ok_or_else(|| format!("{}: `embed` needs a language id", r.at))?
                    .clone();
            }
            "embed-info" => set_action(&mut out, action::EMBED_INFO)?,
            "value" => out.flags |= rule_flags::VALUE,
            "not-value" => out.flags |= rule_flags::NOT_VALUE,
            "if-value" => out.when = Some(true),
            "if-not-value" => out.when = Some(false),
            "delim-line" => out.flags |= rule_flags::DELIM_LINE,
            "delim-code" => out.flags |= rule_flags::DELIM_CODE,
            "lead-space" => out.flags |= rule_flags::LEAD_SPACE,
            "next-line" => out.flags |= rule_flags::NEXT_LINE,
            "lead" => match it.next() {
                Some(re) if re.starts_with('/') => out.lead_re = Some(re[1..].to_owned()),
                n => {
                    let n = n.and_then(|n| n.parse().ok());
                    out.lead =
                        n.ok_or_else(|| format!("{}: `lead` needs a byte count or /regex/", r.at))?;
                }
            },
            "ahead" => match it.next() {
                Some(re) if re.starts_with('/') => out.ahead_re = Some(re[1..].to_owned()),
                n => {
                    let n = n.and_then(|n| n.parse().ok());
                    out.ahead = n.ok_or_else(|| {
                        format!("{}: `ahead` needs a byte count or /regex/", r.at)
                    })?;
                }
            },
            "delim" => {
                let trim = it
                    .next()
                    .ok_or_else(|| format!("{}: `delim` needs \"trim\" \"template\"", r.at))?;
                let template = it
                    .next()
                    .ok_or_else(|| format!("{}: `delim` needs \"trim\" \"template\"", r.at))?;
                out.trim = unquote(trim).to_owned();
                out.template = unquote(template).to_owned();
            }
            "else" => {
                let k = it
                    .next()
                    .ok_or_else(|| format!("{}: `else` needs a kind", r.at))?;
                if out.kind != WORD {
                    return Err(format!("{}: `else` applies only to `word` rules", r.at));
                }
                out.fallback = kind(k, &r.at)?;
            }
            "delim-run" => {
                out.flags |= rule_flags::DELIM_RUN;
                out.template = "$".to_owned();
            }
            other => return Err(format!("{}: unknown action `{other}`", r.at)),
        }
    }
    Ok(out)
}

/// 编译规则的前文或规则本身（稀疏表）；前文可以匹配空文本。
fn build_part(re: &str, at: &str, dense: bool) -> Result<Vec<u8>, String> {
    let dfa = dense::Builder::new()
        .configure(
            dense::Config::new()
                .match_kind(MatchKind::LeftmostFirst)
                .start_kind(StartKind::Anchored)
                .minimize(true),
        )
        .syntax(syntax::Config::new().unicode(false).utf8(false))
        .build(re)
        .map_err(|e| format!("{at}: regex /{re}/ cannot be compiled to a DFA: {e}"))?;
    if dense {
        return Ok(dfa.to_bytes_little_endian().0);
    }
    let sparse = dfa.to_sparse().map_err(|e| format!("{at}: {e}"))?;
    Ok(sparse.to_bytes_little_endian())
}

/// 构建期使用的稠密 DFA。
type Dfa = dense::DFA<Vec<u32>>;

/// 把一个模式的全部规则合成一个 DFA 并序列化；出错时指出出错的规则。
fn build(patterns: &[&str], ats: &[&str], sparse: bool, mode_at: &str) -> Result<Vec<u8>, String> {
    let builder = |pats: &[&str]| -> Result<Dfa, Box<dense::BuildError>> {
        dense::Builder::new()
            .configure(
                dense::Config::new()
                    .match_kind(MatchKind::LeftmostFirst)
                    .start_kind(StartKind::Anchored)
                    .minimize(true),
            )
            .syntax(syntax::Config::new().unicode(false).utf8(false))
            .build_many(pats)
            .map_err(Box::new)
    };
    // 逐条检查，报错时给出规则所在的行。
    for (p, at) in patterns.iter().zip(ats) {
        let dfa = builder(&[p]).map_err(|e| {
            // 错误的具体原因（不支持的环视、反向引用等）在错误链的末端。
            let mut cause: &dyn std::error::Error = &e;
            while let Some(next) = cause.source() {
                cause = next;
            }
            let cause = cause
                .to_string()
                .lines()
                .last()
                .unwrap_or_default()
                .trim()
                .to_owned();
            format!("{at}: regex /{p}/ cannot be compiled to a DFA: {cause}")
        })?;
        let empty = dfa
            .try_search_fwd(&Input::new("").anchored(Anchored::Yes))
            .ok()
            .flatten()
            .is_some();
        if empty {
            return Err(format!("{at}: regex /{p}/ can match empty text"));
        }
    }
    if patterns.is_empty() {
        return Err(format!("{mode_at}: a mode needs at least one rule"));
    }
    let dfa = builder(patterns).map_err(|e| format!("{mode_at}: {e}"))?;
    Ok(if sparse {
        dfa.to_sparse()
            .map_err(|e| format!("{mode_at}: {e}"))?
            .to_bytes_little_endian()
    } else {
        let (bytes, pad) = dfa.to_bytes_little_endian();
        bytes[pad..].to_vec()
    })
}
