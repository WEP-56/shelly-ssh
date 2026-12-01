//! 编译型词法分析：语言规则在构建期编译成每个模式一个 DFA，运行时逐个 token 查表匹配。
//!
//! 规则来自 `languages/` 下的定义文件，由 `cargo xtask syntax` 编译成 `rules.bin`；DFA 压缩存放，
//! 语言首次使用时解压，不做任何编译。跨行的模式栈驻留成编号，存在 [`LineState::Compiled`] 中。

pub mod format;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use regex_automata::dfa::{Automaton, dense, sparse};
use regex_automata::util::primitives::StateID;
use regex_automata::util::start;
use regex_automata::{Anchored, Input};

use crate::lang::Language;
use crate::{LineState, Token, TokenKind};
use format::{KINDS, Reader, SKIP, TEXT, WORD, action, mode_flags, role, rule_flags};

/// 按 8 字节对齐的数据。
#[repr(C, align(8))]
struct Aligned<B: ?Sized> {
    /// 数据本身。
    bytes: B,
}

/// `cargo xtask syntax` 生成的规则数据。
static BLOB: &Aligned<[u8]> = &Aligned {
    bytes: *include_bytes!("dfa/rules.bin"),
};

/// 已打开的语言，按数据中的语言个数分配；没有打开的语言只占一个空槽。
static LANGS: OnceLock<Box<[OnceLock<Option<Lang>>]>> = OnceLock::new();

/// 匹配引擎：稠密表速度优先，稀疏表体积优先；运行时编译的引擎以后也在这里接入。
enum Matcher {
    /// 没有规则：前一个 token 是否为值决定可用的规则时，其中一种情况可能没有规则。
    Never,
    /// 稠密表及其起始状态（见 [`Starts`]）。
    Dense(dense::DFA<&'static [u32]>, Starts),
    /// 稀疏表及其起始状态。
    Sparse(sparse::DFA<&'static [u8]>, Starts),
}

/// 按前一个字节的类别预先求出的起始状态：行首、单词字符之后、其他字节之后。
///
/// 规则只用到行首与单词边界两种前文，三种类别足以确定起始状态。
type Starts = Option<[StateID; 3]>;

/// 求出 `dfa` 的三种起始状态；无法求出时为 `None`，匹配时按前文逐次计算。
fn starts(dfa: &impl Automaton) -> Starts {
    let at = |behind| {
        let config = start::Config::new()
            .anchored(Anchored::Yes)
            .look_behind(behind);
        dfa.start_state(&config).ok()
    };
    Some([at(None)?, at(Some(b'a'))?, at(Some(b' '))?])
}

impl Matcher {
    /// 从 `at` 处锚定匹配，返回匹配的终点与规则下标。
    fn find(&self, input: &Input<'_>) -> Option<(usize, usize)> {
        match self {
            Matcher::Never => None,
            Matcher::Dense(dfa, starts) => step(dfa, *starts, input),
            Matcher::Sparse(dfa, starts) => step(dfa, *starts, input),
        }
    }
}

/// 逐字节推进 DFA，记下最后一次匹配；到达死状态即停止。
///
/// DFA 的匹配状态比匹配的终点晚一个字节出现，因此进入匹配状态时记下的是当前字节之前的位置；
/// 规则下标在结束时由最后的匹配状态求出。
fn step(dfa: &impl Automaton, starts: Starts, input: &Input<'_>) -> Option<(usize, usize)> {
    let hay = input.haystack();
    let (start, end) = (input.start(), input.end());
    let mut sid = match (starts, start.checked_sub(1).map(|i| hay[i])) {
        (Some(s), None) => s[0],
        (Some(s), Some(b)) if b.is_ascii_alphanumeric() || b == b'_' => s[1],
        (Some(s), Some(_)) => s[2],
        (None, _) => dfa.start_state_forward(input).ok()?,
    };
    let mut last = None;
    let mut at = start;
    while at < end {
        sid = dfa.next_state(sid, hay[at]);
        if dfa.is_special_state(sid) {
            if dfa.is_match_state(sid) {
                last = Some((at, sid));
            } else if dfa.is_dead_state(sid) || dfa.is_quit_state(sid) {
                return last.map(|(at, sid)| (at, dfa.match_pattern(sid, 0).as_usize()));
            }
            // 加速状态只在少数几个字节上离开（注释、字符串的内容），直接找到下一个这样的字节。
            if dfa.is_accel_state(sid) {
                let rest = &hay[at + 1..end];
                let skip = match *dfa.accelerator(sid) {
                    [a] => memchr::memchr(a, rest),
                    [a, b] => memchr::memchr2(a, b, rest),
                    [a, b, c] => memchr::memchr3(a, b, c, rest),
                    _ => Some(0),
                };
                // 跳过的字节停在同一状态；找不到时到本段末尾。
                at += skip.unwrap_or(rest.len());
                if dfa.is_match_state(sid) {
                    last = Some((at, sid));
                }
            }
        }
        at += 1;
    }
    sid = match hay.get(end) {
        Some(&b) => dfa.next_state(sid, b),
        None => dfa.next_eoi_state(sid),
    };
    if dfa.is_match_state(sid) {
        last = Some((end, sid));
    }
    last.map(|(at, sid)| (at, dfa.match_pattern(sid, 0).as_usize()))
}

/// 一个模式的一种匹配变体：前一个 token 是值或不是值时可用的规则不同。
struct Variant {
    /// 本变体全部规则合成的 DFA。
    matcher: Matcher,
    /// DFA 的规则下标到语言规则表下标的映射。
    map: Vec<u16>,
}

/// 一个模式。
struct Mode {
    /// 没有规则匹配的字符的类别。
    kind: u8,
    /// 独占一行的结束定界符的类别（here 文档的结束标记）。
    close: u8,
    /// [`mode_flags`] 中的标志。
    flags: u8,
    /// 本模式自己的规则：`[0]` 用于前一个 token 不是值时，`[1]` 用于是值时；不区分时只有
    /// `[0]`，没有自己的规则时为空。
    variants: Vec<Variant>,
    /// 自己的规则不匹配时再尝试的基础模式；共用的规则只编译一次。
    base: Option<u16>,
    /// 本模式或其基础模式是否按前一个 token 是否为值区分规则。
    conditional: bool,
}

impl Mode {
    /// 本模式或其基础模式是否有规则。
    fn has_rules(&self) -> bool {
        !self.variants.is_empty() || self.base.is_some()
    }

    /// 依次在本模式与各层基础模式中锚定匹配，返回匹配的终点与规则下标。
    fn find(&self, lang: &Lang, input: &Input<'_>, value: bool) -> Option<(usize, u16)> {
        let mut layer = self;
        loop {
            if let Some(v) = layer
                .variants
                .get(usize::from(value && layer.variants.len() > 1))
                && let Some((end, pattern)) = v.matcher.find(input)
                && end > input.start()
            {
                return Some((end, v.map[pattern]));
            }
            layer = &lang.modes[usize::from(layer.base?)];
        }
    }
}

/// 一条规则匹配后的处理。
struct Rule {
    /// 类别（[`KINDS`] 的下标）。
    kind: u8,
    /// [`action`] 中的动作。
    action: u8,
    /// 动作的参数（模式下标）。
    arg: u16,
    /// [`rule_flags`] 中的标志。
    flags: u8,
    /// 从匹配文字两端去掉的字符，剩下的部分代入定界符模板。
    trim: &'static str,
    /// 定界符模板，`$` 代表匹配文字去掉 `trim` 后的部分；为空时没有定界符。
    template: &'static str,
    /// 嵌入的语言 id。
    target: &'static str,
    /// 匹配末尾只用于判断、不属于本 token 的字节数（固定长度的后文）。
    ahead: u8,
    /// 匹配开头按普通文本着色的字节数（标签名之前的 `<`、`</`）。
    lead: u8,
    /// 匹配开头按普通文本着色的部分（行首的缩进与列表标记），为 `None` 时没有。
    lead_re: Option<Box<Matcher>>,
    /// 规则本身（不含之前与之后的部分），用于找出 token 的终点；为 `None` 时 token 到匹配末尾。
    body_re: Option<Box<Matcher>>,
    /// 类别为 [`WORD`] 的规则中，不是关键字的标识符的类别（选择器中的元素名按标签着色）。
    fallback: u8,
}

/// 角色推断的一条规则。
struct Role {
    /// 适用的类别（[`WORD`] 表示不是关键字的标识符）。
    from: u8,
    /// [`role`] 中的条件。
    cond: u8,
    /// 条件中的文字集合，以 `\0` 分隔。
    set: &'static str,
    /// 推断出的类别。
    to: u8,
}

/// 一种已打开的语言。
struct Lang {
    /// 全部模式，第 0 个是起始模式。
    modes: Vec<Mode>,
    /// 全部规则。
    rules: Vec<Rule>,
    /// 关键字散列表在数据中的位置与槽数；每槽 9 字节（文字的偏移、长度与类别），查找时读取数据，
    /// 不复制。
    keywords: (usize, usize),
    /// 关键字长度（1 到 63）与首字节的位集，查表之前先排除大多数标识符。
    keyword_filter: ([u64; 4], u64),
    /// 关键字是否不区分大小写。
    ignore_case: bool,
    /// 每行是否都从起始模式开始（没有跨行的结构），只推算状态时不必分析。
    line_local: bool,
    /// 角色推断规则。
    roles: Vec<Role>,
    /// 有角色规则的类别（[`KINDS`] 的下标）的位集，其他 token 不必逐条比较规则。
    role_kinds: u32,
    /// 只用于文件第一行的模式（Astro 的 frontmatter 开头），在起始模式之上。
    first_line: Option<u8>,
}

/// 返回数据中语言的个数与各语言元数据的偏移；数据缺失或版本不符时为空。
fn index() -> &'static [usize] {
    static INDEX: OnceLock<Vec<usize>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let bytes = &BLOB.bytes;
        if bytes.len() < 16 || &bytes[..4] != format::MAGIC {
            return Vec::new();
        }
        let mut r = Reader::new(bytes, 4);
        if r.u32() != format::VERSION {
            return Vec::new();
        }
        let (meta, count) = (r.u32() as usize, r.u32() as usize);
        let mut r = Reader::new(bytes, meta);
        (0..count).map(|_| r.u32() as usize).collect()
    })
}

/// 返回第 `index` 种编译后的语言；数据中没有时返回 `None`。
fn lang(index: u8) -> Option<&'static Lang> {
    let at = *self::index().get(usize::from(index))?;
    LANGS
        .get_or_init(|| (0..self::index().len()).map(|_| OnceLock::new()).collect())
        .get(usize::from(index))?
        .get_or_init(|| load(at))
        .as_ref()
}

/// 读取一种语言的元数据并解压其中的 DFA。
fn load(at: usize) -> Option<Lang> {
    let mut r = Reader::new(&BLOB.bytes, at);
    let _id = r.str();
    let flags = r.u32();
    let first_line = u8::try_from(r.u16()).ok();
    let mut modes = (0..r.u32())
        .map(|_| read_mode(&mut r))
        .collect::<Option<Vec<_>>>()?;
    // 基础模式区分值时，基于该模式的模式同样区分；基础模式的层数很少，逐层查找。
    for i in 0..modes.len() {
        let (mut base, mut conditional) = (modes[i].base, false);
        for _ in 0..8 {
            let Some(b) = base.and_then(|b| modes.get(usize::from(b))) else {
                break;
            };
            conditional |= b.variants.len() > 1;
            base = b.base;
        }
        modes[i].conditional |= conditional;
    }
    let dense_parts = flags & 4 != 0;
    let rules = (0..r.u32())
        .map(|_| Rule {
            kind: r.u8(),
            action: r.u8(),
            arg: r.u16(),
            flags: r.u8(),
            trim: r.str(),
            template: r.str(),
            target: r.str(),
            ahead: r.u8(),
            lead: r.u8(),
            lead_re: part_matcher(r.slice(), dense_parts).map(Box::new),
            body_re: part_matcher(r.slice(), dense_parts).map(Box::new),
            fallback: r.u8(),
        })
        .collect();
    let slots = r.u32() as usize;
    let keywords = (r.at, slots);
    let mut keyword_filter = ([0u64; 4], 0u64);
    for slot in 0..slots {
        let word = Reader::new(&BLOB.bytes, r.at + slot * 9).slice();
        if let Some(&first) = word.first() {
            keyword_filter.0[usize::from(first >> 6)] |= 1 << (first & 63);
            keyword_filter.1 |= 1 << word.len().min(63);
        }
    }
    r.at += slots * 9;
    let roles: Vec<Role> = (0..r.u32())
        .map(|_| Role {
            from: r.u8(),
            cond: r.u8(),
            set: r.str(),
            to: r.u8(),
        })
        .collect();
    Some(Lang {
        modes,
        rules,
        keywords,
        keyword_filter,
        ignore_case: flags & 1 != 0,
        line_local: flags & 2 != 0,
        role_kinds: roles.iter().fold(0, |m: u32, r: &Role| m | 1 << r.from),
        roles,
        first_line,
    })
}

/// 读取一个模式。
fn read_mode(r: &mut Reader<'static>) -> Option<Mode> {
    let _name = r.str();
    let (kind, flags, dense, count) = (r.u8(), r.u8(), r.u8(), r.u8());
    let base = Some(r.u16()).filter(|&b| b != u16::MAX);
    let close = r.u8();
    let mut variants = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let bytes = unpack(r.slice())?;
        let matcher = if bytes.is_empty() {
            Matcher::Never
        } else if dense != 0 {
            let dfa = dense::DFA::from_bytes(bytes).ok()?.0;
            let starts = starts(&dfa);
            Matcher::Dense(dfa, starts)
        } else {
            let dfa = sparse::DFA::from_bytes(bytes).ok()?.0;
            let starts = starts(&dfa);
            Matcher::Sparse(dfa, starts)
        };
        let map = (0..r.u32()).map(|_| r.u16()).collect();
        variants.push(Variant { matcher, map });
    }
    Some(Mode {
        kind,
        close,
        flags,
        conditional: variants.len() > 1,
        variants,
        base,
    })
}

/// 解压一个 DFA（格式见 `cargo xtask syntax` 的 `pack`），返回按 8 字节对齐的字节；空的 DFA
/// 原样返回，数据损坏时返回 `None`。
///
/// 解压结果随语言一直保留，不释放。
fn unpack(packed: &'static [u8]) -> Option<&'static [u8]> {
    let Some((len, data)) = packed.split_first_chunk::<4>() else {
        return packed.is_empty().then_some(packed);
    };
    let len = u32::from_le_bytes(*len) as usize;
    let buf: &'static mut [u8] = Box::leak(vec![0u8; len + 7].into_boxed_slice());
    let at = buf.as_ptr().align_offset(8);
    let out = &mut buf[at..at + len];
    let n = miniz_oxide::inflate::decompress_slice_iter_to_slice(
        out,
        std::iter::once(data),
        false,
        true,
    )
    .ok()?;
    (n == len).then_some(&*out)
}

/// 读取规则的前文或规则本身的 DFA（`dense` 为真时是稠密表）；数据为空或损坏时为 `None`。
fn part_matcher(bytes: &'static [u8], dense: bool) -> Option<Matcher> {
    let bytes = unpack(bytes)?;
    if bytes.is_empty() {
        return None;
    }
    if dense {
        let dfa = dense::DFA::from_bytes(bytes).ok()?.0;
        let starts = starts(&dfa);
        return Some(Matcher::Dense(dfa, starts));
    }
    let dfa = sparse::DFA::from_bytes(bytes).ok()?.0;
    let starts = starts(&dfa);
    Some(Matcher::Sparse(dfa, starts))
}

/// 判断第 `index` 种编译后的语言是否可用。
pub(crate) fn available(index: u8) -> bool {
    lang(index).is_some()
}

/// 模式栈中的一层。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Frame {
    /// 编译后语言的一个模式。
    Mode {
        /// 语言下标。
        lang: u8,
        /// 模式下标。
        mode: u8,
        /// 括号计数。
        count: u8,
        /// 动态定界符的编号，0 表示没有。
        delim: u16,
    },
    /// 嵌入代码的边界：遇到定界符时回到这一层之下。
    Barrier {
        /// 定界符的编号。
        delim: u16,
        /// 定界符是否只在独占一行时结束。
        line: bool,
        /// 独占一行的定界符是否只在嵌入的代码不在字符串或注释中时结束。
        code: bool,
        /// 定界符所在行的类别。
        kind: u8,
    },
    /// 认不出的嵌入语言（代码块的信息字符串不是已知的语言）：内容按边界的类别着色。
    Unknown,
}

/// 驻留的模式栈与定界符。
#[derive(Default)]
struct Interner {
    /// 编号到模式栈。
    stacks: Vec<Box<[Frame]>>,
    /// 模式栈到编号。
    stack_ids: HashMap<Box<[Frame]>, u16, Fnv>,
    /// 编号到定界符（编号从 1 起）。
    delims: Vec<Box<[u8]>>,
    /// 定界符到编号。
    delim_ids: HashMap<Box<[u8]>, u16, Fnv>,
}

/// 驻留表使用的散列：键很短，用 FNV-1a 代替默认的抗碰撞散列。
#[derive(Default, Clone, Copy)]
struct Fnv;

impl std::hash::BuildHasher for Fnv {
    type Hasher = FnvHasher;

    fn build_hasher(&self) -> FnvHasher {
        FnvHasher(0xCBF2_9CE4_8422_2325)
    }
}

/// FNV-1a 散列的状态。
struct FnvHasher(u64);

impl std::hash::Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3);
        }
    }
}

thread_local! {
    /// 本线程最近一次展开或驻留的模式栈及其编号。
    static LAST: RefCell<Option<(u16, Stack)>> = const { RefCell::new(None) };
}

/// 全部文档共用的驻留表；只增不减，内容由文档中出现过的跨行结构决定。
static INTERNER: Mutex<Option<Interner>> = Mutex::new(None);

/// 在驻留表上执行 `f`。
fn interned<T>(f: impl FnOnce(&mut Interner) -> T) -> T {
    let mut guard = INTERNER.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(Interner::default))
}

/// 返回定界符的编号；表满时返回 0。
fn delim_id(text: &[u8]) -> u16 {
    interned(|i| {
        if let Some(&id) = i.delim_ids.get(text) {
            return id;
        }
        let Ok(id) = u16::try_from(i.delims.len() + 1) else {
            return 0;
        };
        i.delims.push(text.into());
        i.delim_ids.insert(text.into(), id);
        id
    })
}

/// 返回编号为 `id` 的定界符。
fn delim(id: u16) -> Box<[u8]> {
    interned(|i| {
        i.delims
            .get(usize::from(id).wrapping_sub(1))
            .cloned()
            .unwrap_or_default()
    })
}

/// 一行内的模式栈，最多 [`Stack::MAX`] 层，超出的层不再进入。
#[derive(Clone)]
struct Stack {
    /// 各层，`frames[0]` 是语言的起始模式。
    frames: [Frame; Stack::MAX],
    /// 层数。
    len: usize,
    /// 从下一行起进入的模式（见 [`rule_flags::NEXT_LINE`]），在行尾加到栈上。
    pending: Option<Frame>,
}

impl Stack {
    /// 最多保存的层数。
    const MAX: usize = 16;

    /// 返回 `lang` 起始模式的栈。
    fn root(lang: u8) -> Self {
        let root = Frame::Mode {
            lang,
            mode: 0,
            count: 0,
            delim: 0,
        };
        Self {
            frames: [root; Self::MAX],
            len: 1,
            pending: None,
        }
    }

    /// 把行首状态展开成模式栈。
    fn decode(lang: u8, state: LineState) -> Self {
        let mut stack = Self::root(lang);
        let LineState::Compiled(id) = state else {
            if let (LineState::Start, Some(mode)) =
                (state, self::lang(lang).and_then(|l| l.first_line))
            {
                stack.push(Frame::Mode {
                    lang,
                    mode,
                    count: 0,
                    delim: 0,
                });
            }
            return stack;
        };
        // 连续的行多半处在同一结构中，先查本线程最近一次的结果，避免加锁。
        if let Some(cached) = LAST.with_borrow(|last| last.as_ref().filter(|l| l.0 == id).cloned())
        {
            return cached.1;
        }
        interned(|i| {
            if let Some(frames) = i.stacks.get(usize::from(id)) {
                stack.len = frames.len().min(Self::MAX);
                stack.frames[..stack.len].copy_from_slice(&frames[..stack.len]);
            }
        });
        LAST.set(Some((id, stack.clone())));
        stack
    }

    /// 把模式栈驻留成行首状态；只有起始模式时为 [`LineState::Normal`]。
    fn encode(&self) -> LineState {
        if self.len == 1
            && matches!(
                self.frames[0],
                Frame::Mode {
                    mode: 0,
                    count: 0,
                    ..
                }
            )
        {
            return LineState::Normal;
        }
        let frames = &self.frames[..self.len];
        let cached = LAST.with_borrow(|last| {
            last.as_ref()
                .filter(|l| l.1.frames[..l.1.len] == *frames)
                .map(|l| l.0)
        });
        if let Some(id) = cached {
            return LineState::Compiled(id);
        }
        let state = interned(|i| {
            if let Some(&id) = i.stack_ids.get(frames) {
                return LineState::Compiled(id);
            }
            let Ok(id) = u16::try_from(i.stacks.len()) else {
                return LineState::Normal;
            };
            i.stacks.push(frames.into());
            i.stack_ids.insert(frames.into(), id);
            LineState::Compiled(id)
        });
        if let LineState::Compiled(id) = state {
            LAST.set(Some((id, self.clone())));
        }
        state
    }

    /// 返回最上层。
    fn top(&self) -> Frame {
        self.frames[self.len - 1]
    }

    /// 进入一层；超过上限时不进入。
    fn push(&mut self, frame: Frame) {
        if self.len < Self::MAX {
            self.frames[self.len] = frame;
            self.len += 1;
        }
    }

    /// 回到上一层；不离开起始模式，也不越过嵌入代码的起始模式。
    fn pop(&mut self) {
        let floor = match self.len.checked_sub(2).map(|i| self.frames[i]) {
            Some(Frame::Barrier { .. }) | None => true,
            Some(_) => false,
        };
        if !floor {
            self.len -= 1;
        }
    }

    /// 返回最上面的嵌入边界的位置。
    fn barrier(&self) -> Option<(usize, u16, bool, bool, u8)> {
        self.frames[..self.len]
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, f)| match *f {
                Frame::Barrier {
                    delim,
                    line,
                    code,
                    kind,
                } => Some((i, delim, line, code, kind)),
                _ => None,
            })
    }
}

/// 一行内的 token：字节范围、类别，以及是否为不是关键字的标识符。
#[derive(Clone, Copy)]
struct Raw {
    /// 起点（字节）。
    start: u32,
    /// 终点（字节）。
    end: u32,
    /// 类别。
    kind: u8,
    /// 是否为不是关键字的标识符。
    word: bool,
    /// 所属的一组 token（同一行内进入又退出的模式，例如一个完整的字符串）的首项下标；
    /// 不属于任何组时为 `u32::MAX`。
    group: u32,
    /// 产生 token 的编译后语言（嵌入代码时与所在文件的语言不同）；`u8::MAX` 表示不按编译型
    /// 规则分析的语言。
    lang: u8,
}

/// 只推算下一行开头的状态。
pub(crate) fn scan(index: u8, line: &str, state: LineState) -> LineState {
    if state == LineState::Normal && lang(index).is_some_and(|l| l.line_local) {
        return LineState::Normal;
    }
    run(index, line, state, None)
}

/// 对一行做词法分析，`tokens` 按字符偏移存放本行的 token。
pub(crate) fn highlight(
    index: u8,
    line: &str,
    state: LineState,
    tokens: &mut Vec<Token>,
) -> LineState {
    thread_local! {
        /// 本行的 token，按行复用。
        static RAW: RefCell<Vec<Raw>> = const { RefCell::new(Vec::new()) };
    }
    RAW.with_borrow_mut(|raw| {
        raw.clear();
        let next = run(index, line, state, Some(raw));
        // 嵌入的代码按各自语言的角色规则推断。
        for part in raw.chunk_by_mut(|a, b| a.lang == b.lang) {
            if let Some(lang) = lang(part[0].lang) {
                infer_roles(lang, line.as_bytes(), part);
            }
        }
        emit(line, raw, tokens);
        // 超长行之后不长期保留大的缓冲。
        if raw.capacity() > 1 << 16 {
            *raw = Vec::new();
        }
        next
    })
}

/// 返回行首所在嵌入代码的语言；`<style>` 按 CSS（注释的写法以 CSS 为准）。
pub(crate) fn embedded_language(state: LineState) -> Option<&'static Language> {
    let stack = Stack::decode(0, state);
    let (at, ..) = stack.barrier()?;
    let language = match *stack.frames[..stack.len].get(at + 1)? {
        Frame::Mode { lang, .. } => language_of(lang)?,
        Frame::Barrier { .. } | Frame::Unknown => return None,
    };
    match language.id {
        "scss" => crate::lang::find("css"),
        _ => Some(language),
    }
}

/// 返回第 `index` 种编译后的语言对应的 [`Language`]。
fn language_of(index: u8) -> Option<&'static Language> {
    (crate::lang::languages().iter())
        .find(|l| l.compiled == Some(index))
        .copied()
}

/// 判断 `state` 是否停在字符串、注释或嵌入的代码（代码块、`<script>`）中。
pub(crate) fn is_quoted(state: LineState) -> bool {
    let LineState::Compiled(_) = state else {
        return false;
    };
    let stack = Stack::decode(0, state);
    // 嵌入的代码算在其中；frontmatter 属于代码，按其中的代码是否停在字符串或注释中判断。
    match stack.barrier() {
        Some((.., true, _)) | None => is_literal(stack.top()),
        Some(_) => true,
    }
}

/// 判断 `state` 是否在 frontmatter（独占一行的定界符之间、不在字符串或注释中才结束的嵌入代码）中。
pub(crate) fn in_frontmatter(state: LineState) -> bool {
    let LineState::Compiled(_) = state else {
        return false;
    };
    Stack::decode(0, state)
        .barrier()
        .is_some_and(|(_, _, line, code, _)| line && code)
}

/// 判断 `frame` 是否是字符串或注释中的模式。
fn is_literal(frame: Frame) -> bool {
    match frame {
        Frame::Mode { lang: l, mode, .. } => lang(l)
            .and_then(|l| l.modes.get(usize::from(mode)))
            .is_some_and(|m| matches!(KINDS[usize::from(m.kind)].0, "string" | "comment")),
        Frame::Barrier { .. } | Frame::Unknown => false,
    }
}

/// 分析一行时的状态。
struct Scan<'a, 'o> {
    /// 这一行的字节。
    bytes: &'a [u8],
    /// 接收 token 的缓冲；为 `None` 时只推算状态。
    out: Option<&'o mut Vec<Raw>>,
    /// 本行内进入的模式各自第一个 token 的下标，退出时把其间的 token 记为一组。
    groups: Vec<usize>,
    /// 前一个有意义的 token 是否为值。
    value: bool,
    /// 模式栈。
    stack: Stack,
}

/// 记下一个 token；只推算状态时不记。
///
/// `kind` 是类别与是否为不是关键字的标识符，`lang` 是产生 token 的编译后语言。
fn push_raw(
    out: &mut Option<&mut Vec<Raw>>,
    (start, end): (usize, usize),
    kind: (u8, bool),
    lang: u8,
) {
    // 空白不着色，也不参与角色推断，不必记下。
    if let Some(out) = out.as_deref_mut()
        && end > start
        && kind.0 != SKIP
    {
        out.push(Raw {
            start: start as u32,
            end: end as u32,
            kind: kind.0,
            word: kind.1,
            group: u32::MAX,
            lang,
        });
    }
}

/// 分析一行，`out` 为 `None` 时只推算状态。
fn run(index: u8, line: &str, state: LineState, out: Option<&mut Vec<Raw>>) -> LineState {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut scan = Scan {
        bytes,
        out,
        groups: Vec::new(),
        value: false,
        stack: Stack::decode(index, state),
    };
    let mut pos = 0;

    // 独占一行的定界符结束嵌入代码（代码块的围栏）。
    if let Some((at, id, true, code, kind)) = scan.stack.barrier()
        && !(code && is_literal(scan.stack.top()))
        && closes_fence(bytes, &delim(id))
    {
        push_raw(&mut scan.out, (0, len), (kind, false), index);
        scan.stack.len = at;
        pos = len;
    }

    // 最近一次查找的嵌入边界（栈中的位置）与其定界符在本行中的位置；位置之前的部分不必重找。
    let mut found: Option<(usize, u16, usize)> = None;
    while pos < len {
        let mut limit = len;
        if scan.stack.len > 1
            && let Some((at, id, false, ..)) = scan.stack.barrier()
        {
            limit = match found {
                Some((b, d, f)) if (b, d) == (at, id) && f >= pos => f,
                _ => {
                    let f =
                        memchr::memmem::find(&bytes[pos..], &delim(id)).map_or(len, |f| pos + f);
                    found = Some((at, id, f));
                    f
                }
            };
            if limit == pos {
                // 嵌入代码在这里结束，回到边界之下的模式。
                scan.stack.len = at;
                continue;
            }
        }
        match scan.stack.top() {
            Frame::Barrier { .. } => scan.stack.len -= 1,
            Frame::Unknown => {
                // 有类别的边界（代码块）中的内容按字符串着色，其余按普通文本。
                let kind = match scan.stack.barrier() {
                    Some((.., kind)) if kind != TEXT => format::STRING,
                    _ => TEXT,
                };
                push_raw(&mut scan.out, (pos, limit), (kind, false), u8::MAX);
                if limit == len {
                    break;
                }
                if let Some((at, ..)) = scan.stack.barrier() {
                    scan.stack.len = at;
                }
                pos = limit;
            }
            Frame::Mode {
                lang: l,
                mode,
                delim: d,
                ..
            } => {
                let Some(lang) = lang(l) else {
                    scan.stack.len = 1;
                    break;
                };
                let mode = &lang.modes[usize::from(mode)];
                if mode.flags & mode_flags::UNTIL_DELIM != 0
                    && let Some(next) = scan.delimited(l, mode, d, pos, limit)
                {
                    pos = next;
                    continue;
                }
                if mode.flags & mode_flags::UNTIL_DEDENT != 0 && pos == 0 {
                    // 缩进比开始处更深的行（以及空行）是内容，否则回到上一层模式分析这一行。
                    let first = bytes.iter().position(|b| !b.is_ascii_whitespace());
                    match first {
                        Some(first) if first < usize::from(d) => scan.stack.len -= 1,
                        _ => {
                            push_raw(
                                &mut scan.out,
                                (first.unwrap_or(len), len),
                                (mode.kind, false),
                                l,
                            );
                            break;
                        }
                    }
                    continue;
                }
                pos = scan.rules(lang, l, mode, pos, limit);
            }
        }
    }
    end_of_line(scan.stack)
}

impl Scan<'_, '_> {
    /// 处理延续到动态定界符的模式，返回处理到的位置；带规则的 here 文档不是结束行时返回
    /// `None`，这一行交给规则分析。
    fn delimited(&mut self, l: u8, mode: &Mode, d: u16, pos: usize, limit: usize) -> Option<usize> {
        let (d, depth) = (delim(d), self.stack.len);
        let line_rules = mode.flags & mode_flags::DELIM_LINE != 0 && mode.has_rules();
        if line_rules && pos > 0 {
            return None;
        }
        let out = &mut self.out;
        let next = until_delim(
            self.bytes,
            pos,
            limit,
            &d,
            mode,
            &mut self.stack,
            |s, e, k| push_raw(out, (s, e), (k, false), l),
        );
        group(
            &mut self.groups,
            self.out.as_deref_mut(),
            depth,
            self.stack.len,
        );
        (!line_rules || self.stack.len < depth).then_some(next)
    }

    /// 在同一模式中连续匹配，直到规则改变模式栈或到达本段末尾，返回处理到的位置。
    fn rules(&mut self, lang: &Lang, l: u8, mode: &Mode, mut pos: usize, limit: usize) -> usize {
        let bytes = self.bytes;
        let classify = self.out.is_some() || mode.conditional;
        let mut input = Input::new(bytes).range(pos..limit).anchored(Anchored::Yes);
        while pos < limit {
            input.set_start(pos);
            let Some((end, rule)) = mode.find(lang, &input, self.value) else {
                if mode.flags & mode_flags::FALLTHROUGH != 0 && self.stack.len > 1 {
                    let before = self.stack.len;
                    self.stack.pop();
                    if self.stack.len < before {
                        return pos;
                    }
                }
                let (b, width) = (bytes[pos], utf8_width(bytes[pos]).min(bytes.len() - pos));
                if !b.is_ascii_whitespace() {
                    self.value = matches!(b, b')' | b']' | b'}');
                }
                push_raw(&mut self.out, (pos, pos + width), (mode.kind, false), l);
                pos += width;
                continue;
            };
            let rule = &lang.rules[usize::from(rule)];
            let ahead = usize::from(rule.ahead);
            let mut end = if ahead < end - pos { end - ahead } else { end };
            // 带前文与后文的规则：前文按普通文本着色，token 到规则本身的末尾，后文不消耗。
            let mut body_start = pos;
            if let Some(body) = &rule.body_re {
                if let Some(lead) = &rule.lead_re {
                    input.set_start(pos);
                    body_start = lead.find(&input).map_or(pos, |m| m.0);
                }
                input.set_start(body_start);
                if let Some((body_end, _)) = body.find(&input).filter(|m| m.0 <= end) {
                    end = body_end;
                }
            }
            let (mut kind, mut word) = (rule.kind, false);
            if kind == WORD && classify {
                kind = keyword(lang, &bytes[body_start..end]);
                if kind == WORD {
                    kind = rule.fallback;
                }
                word = kind == WORD;
            }
            let start = if rule.flags & rule_flags::LEAD_SPACE != 0 {
                end - bytes[pos..end].trim_ascii_start().len()
            } else {
                (body_start + usize::from(rule.lead)).min(end)
            };
            push_raw(&mut self.out, (start, end), (kind, word), l);
            self.update_value(rule, kind, bytes[end - 1]);
            let matched = &bytes[pos..end];
            pos = end;
            if rule.action != action::NONE {
                let depth = self.stack.len;
                act(lang, l, rule, (matched, start), &mut self.stack);
                group(
                    &mut self.groups,
                    self.out.as_deref_mut(),
                    depth,
                    self.stack.len,
                );
                return pos;
            }
        }
        pos
    }

    /// 按本 token 更新「前一个 token 是否为值」，`last` 是 token 的最后一个字节。
    fn update_value(&mut self, rule: &Rule, kind: u8, last: u8) {
        // `close` 的 `not-value` 只在退出模式时生效（`if (…)` 的右括号）。
        let pops = rule.action == action::CLOSE
            && matches!(self.stack.top(), Frame::Mode { count: 0, .. });
        let not_value =
            rule.flags & rule_flags::NOT_VALUE != 0 && (rule.action != action::CLOSE || pops);
        if rule.flags & rule_flags::VALUE != 0 {
            self.value = true;
        } else if not_value {
            self.value = false;
        } else if kind != SKIP {
            self.value = is_value(kind) || matches!(last, b')' | b']' | b'}');
        }
    }
}

/// 在行尾结束只在一行内有效的模式，加上从下一行起进入的模式，返回下一行行首的状态。
fn end_of_line(mut stack: Stack) -> LineState {
    while let Frame::Mode { lang: l, mode, .. } = stack.top()
        && stack.len > 1
        && lang(l)
            .is_some_and(|lang| lang.modes[usize::from(mode)].flags & mode_flags::EOL_POP != 0)
    {
        let before = stack.len;
        stack.pop();
        if stack.len == before {
            break;
        }
    }
    if let Some(frame) = stack.pending.take() {
        stack.push(frame);
    }
    stack.encode()
}

/// 在模式栈从 `before` 层变为 `after` 层后更新本行的 token 组。
fn group(groups: &mut Vec<usize>, out: Option<&mut Vec<Raw>>, before: usize, after: usize) {
    let Some(out) = out else {
        return;
    };
    if after > before {
        groups.push(out.len().saturating_sub(1));
    } else if after < before
        && let Some(start) = groups.pop()
    {
        // 内层的组已有编号，保留最内层的归属。
        for t in &mut out[start..] {
            if t.group == u32::MAX {
                t.group = start as u32;
            }
        }
    }
}

/// 处理延续到动态定界符的模式，返回处理到的位置。
fn until_delim(
    bytes: &[u8],
    pos: usize,
    limit: usize,
    d: &[u8],
    mode: &Mode,
    stack: &mut Stack,
    mut push: impl FnMut(usize, usize, u8),
) -> usize {
    if mode.flags & mode_flags::DELIM_LINE != 0 {
        let line = &bytes[pos..limit];
        let trimmed = if mode.flags & mode_flags::DELIM_INDENT != 0 {
            line.trim_ascii_start()
        } else {
            line
        };
        let closes = if mode.flags & mode_flags::DELIM_PREFIX != 0 {
            trimmed.strip_prefix(d).is_some_and(|rest| {
                !rest
                    .first()
                    .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_')
            })
        } else {
            trimmed.trim_ascii_end() == d
        };
        if pos == 0 && closes {
            let at = limit - trimmed.len();
            push(at, at + d.len(), mode.close);
            stack.len -= 1;
        } else if !mode.has_rules() {
            push(pos, limit, mode.kind);
        }
        return limit;
    }
    match memchr::memmem::find(&bytes[pos..limit], d) {
        Some(f) if !d.is_empty() => {
            push(pos, pos + f + d.len(), mode.kind);
            stack.len -= 1;
            pos + f + d.len()
        }
        _ => {
            push(pos, limit, mode.kind);
            limit
        }
    }
}

/// 执行规则的动作。
///
/// `column` 是 token 在行内的起点，延续到缩进变浅为止的模式记下这一列（见
/// [`mode_flags::UNTIL_DEDENT`]）。
fn act(lang: &Lang, index: u8, rule: &Rule, (text, column): (&[u8], usize), stack: &mut Stack) {
    let make_delim = || {
        if rule.template.is_empty() {
            return 0;
        }
        let captured = if rule.flags & rule_flags::DELIM_RUN != 0 {
            let text = text.trim_ascii_start();
            let Some(&first) = text.first() else {
                return 0;
            };
            &text[..text.iter().take_while(|&&b| b == first).count()]
        } else {
            trim(text, rule.trim.as_bytes())
        };
        // 模板中的 `$` 代入捕获的部分，`\$` 与 `\\` 是字面的 `$` 与 `\`。
        let mut d = Vec::with_capacity(rule.template.len() + captured.len());
        let mut bytes = rule.template.bytes();
        while let Some(b) = bytes.next() {
            match b {
                b'$' => d.extend_from_slice(captured),
                b'\\' => match bytes.next() {
                    Some(next @ (b'$' | b'\\')) => d.push(next),
                    Some(next) => d.extend_from_slice(&[b, next]),
                    None => d.push(b),
                },
                _ => d.push(b),
            }
        }
        delim_id(&d)
    };
    let mode = |m: u16| Frame::Mode {
        lang: index,
        mode: m as u8,
        count: 0,
        delim: 0,
    };
    match rule.action {
        action::PUSH => {
            let mut frame = mode(rule.arg);
            let dedent = lang
                .modes
                .get(usize::from(rule.arg))
                .is_some_and(|m| m.flags & mode_flags::UNTIL_DEDENT != 0);
            if let Frame::Mode { delim, .. } = &mut frame {
                // 延续到缩进变浅的模式记下开始处的列加一，其余模式记下定界符。
                *delim = if dedent {
                    u16::try_from(column + 1).unwrap_or(u16::MAX)
                } else {
                    make_delim()
                };
            }
            // 一行有多个 here 文档时，下一行起是第一个的内容。
            if rule.flags & rule_flags::NEXT_LINE != 0 {
                stack.pending.get_or_insert(frame);
            } else {
                stack.push(frame);
            }
        }
        action::POP => stack.pop(),
        action::SWITCH => {
            if let Frame::Mode { mode, .. } = &mut stack.frames[stack.len - 1] {
                *mode = rule.arg as u8;
            }
        }
        action::OPEN => {
            if let Frame::Mode { count, .. } = &mut stack.frames[stack.len - 1] {
                *count = count.saturating_add(1);
            }
        }
        action::CLOSE => match &mut stack.frames[stack.len - 1] {
            Frame::Mode { count, .. } if *count > 0 => *count -= 1,
            _ => stack.pop(),
        },
        action::EMBED | action::EMBED_INFO => {
            let target = if rule.action == action::EMBED {
                crate::lang::by_id(rule.target)
            } else {
                info_language(text)
            };
            stack.push(Frame::Barrier {
                delim: make_delim(),
                line: rule.flags & rule_flags::DELIM_LINE != 0,
                code: rule.flags & rule_flags::DELIM_CODE != 0,
                kind: rule.kind,
            });
            let frame = embedded_frame(target);
            stack.push(frame);
            // 嵌入的语言同样有第一行（代码块中 Astro 的 frontmatter）；独占多行的嵌入代码从下一行
            // 开始。
            if let Frame::Mode { lang: l, .. } = frame
                && let Some(mode) = self::lang(l).and_then(|l| l.first_line)
            {
                let first = Frame::Mode {
                    lang: l,
                    mode,
                    count: 0,
                    delim: 0,
                };
                if rule.flags & rule_flags::DELIM_LINE != 0 {
                    stack.pending.get_or_insert(first);
                } else {
                    stack.push(first);
                }
            }
        }
        _ => {}
    }
}

/// 返回嵌入语言的起始层。
fn embedded_frame(target: Option<&'static Language>) -> Frame {
    match target.and_then(|l| l.compiled).filter(|&i| available(i)) {
        Some(lang) => Frame::Mode {
            lang,
            mode: 0,
            count: 0,
            delim: 0,
        },
        None => Frame::Unknown,
    }
}

/// 按代码块开头的信息字符串找出语言（```` ```rust ````）。
fn info_language(text: &[u8]) -> Option<&'static Language> {
    let text = text.trim_ascii_start();
    let first = *text.first()?;
    let info = std::str::from_utf8(&text[text.iter().take_while(|&&b| b == first).count()..])
        .ok()?
        .trim();
    let index = crate::lang::fence_language(info)?;
    crate::lang::language_at(index)
}

/// 判断独占一行的 `line` 是否结束以 `fence` 开始的代码块。
fn closes_fence(line: &[u8], fence: &[u8]) -> bool {
    let line = line.trim_ascii();
    let Some(&first) = fence.first() else {
        return false;
    };
    line.len() >= fence.len() && line.iter().all(|&b| b == first)
}

/// 去掉 `text` 两端属于 `set` 的字节。
fn trim<'a>(text: &'a [u8], set: &[u8]) -> &'a [u8] {
    let start = text.iter().take_while(|b| set.contains(b)).count();
    let end = text.len()
        - text[start..]
            .iter()
            .rev()
            .take_while(|b| set.contains(b))
            .count();
    &text[start..end]
}

/// 返回 UTF-8 首字节对应的字符字节数。
fn utf8_width(b: u8) -> usize {
    match b {
        0xF0..=0xFF => 4,
        0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        _ => 1,
    }
}

/// 判断类别为 `kind` 的 token 是否算作值（其后的 `/` 是除号）。
fn is_value(kind: u8) -> bool {
    /// 算作值的类别：标识符、内置名、类型、字符串、数字、属性、变量。
    const VALUES: u32 = 1 << WORD | 1 << 4 | 1 << 5 | 1 << 6 | 1 << 8 | 1 << 12 | 1 << 13;
    kind < 32 && VALUES & (1 << kind) != 0
}

/// 在关键字表中查找标识符，不是关键字时返回 [`WORD`]。
fn keyword(lang: &Lang, word: &[u8]) -> u8 {
    let (at, slots) = lang.keywords;
    let (firsts, lengths) = lang.keyword_filter;
    let Some(&first) = word.first() else {
        return WORD;
    };
    // 不区分大小写时按小写比较，首字节两种写法都算。
    let first = if lang.ignore_case {
        first.to_ascii_lowercase()
    } else {
        first
    };
    if slots == 0
        || word.len() > 63
        || lengths & (1 << word.len()) == 0
        || firsts[usize::from(first >> 6)] & (1 << (first & 63)) == 0
    {
        return WORD;
    }
    let mut buf = [0u8; 64];
    let word = if lang.ignore_case {
        buf[..word.len()].copy_from_slice(word);
        buf[..word.len()].make_ascii_lowercase();
        &buf[..word.len()]
    } else {
        word
    };
    let mask = slots - 1;
    let mut slot = format::hash(word) as usize & mask;
    loop {
        let mut r = Reader::new(&BLOB.bytes, at + slot * 9);
        let text = r.slice();
        if text.is_empty() {
            return WORD;
        }
        if text == word {
            return r.u8();
        }
        slot = (slot + 1) & mask;
    }
}

/// 按语言的角色规则推断标识符等 token 的类别；同一组的 token（一个完整的字符串）作为一个整体。
fn infer_roles(lang: &Lang, line: &[u8], raw: &mut [Raw]) {
    if lang.roles.is_empty() {
        return;
    }
    let text = |t: &Raw| &line[t.start as usize..t.end as usize];
    let significant = |t: &Raw| t.kind != SKIP && !text(t).trim_ascii().is_empty();
    let (mut i, mut inside) = (0, 0);
    while i < raw.len() {
        let first = raw[i];
        let j = if first.group == u32::MAX || i < inside {
            i + 1
        } else {
            i + raw[i..]
                .iter()
                .take_while(|t| t.group == first.group)
                .count()
        };
        let from = if first.word { WORD } else { first.kind };
        if lang.role_kinds & (1 << from) == 0 {
            // 整组不适用时，组内的 token 各自推断。
            inside = inside.max(j);
            i += 1;
            continue;
        }
        let mut applied = false;
        for role in lang.roles.iter().filter(|r| r.from == from) {
            let ok = match role.cond {
                role::AFTER => raw[..i]
                    .iter()
                    .rev()
                    .find(|t| significant(t))
                    .is_some_and(|p| in_set(role.set, text(p))),
                // 后一个 token 可能是连在一起的标点（`:{`），按开头比较。
                role::BEFORE => raw[j..].iter().find(|t| significant(t)).is_some_and(|n| {
                    let next = text(n);
                    role.set.split('\0').any(|s| next.starts_with(s.as_bytes()))
                }),
                role::CAPITALIZED => {
                    let w = std::str::from_utf8(text(&first)).unwrap_or("");
                    w.chars().next().is_some_and(char::is_uppercase)
                        && w.chars().any(char::is_lowercase)
                }
                _ => false,
            };
            if ok {
                for t in &mut raw[i..j] {
                    if t.kind == first.kind {
                        t.kind = role.to;
                        t.word = false;
                    }
                }
                applied = true;
                break;
            }
        }
        // 整组没有适用的规则时，组内的 token（插值中的代码）各自推断，从组的第一项开始。
        if !applied && j > i + 1 {
            inside = j;
        } else {
            i = j;
        }
    }
}

/// 判断 `text` 是否在以 `\0` 分隔的集合中。
fn in_set(set: &str, text: &[u8]) -> bool {
    set.split('\0').any(|s| s.as_bytes() == text)
}

/// 把字节范围的 token 换成字符偏移的 [`Token`]，合并同一字面量中相邻的段，丢弃普通文本。
fn emit(line: &str, raw: &[Raw], tokens: &mut Vec<Token>) {
    tokens.clear();
    if line.is_ascii() {
        emit_tokens(raw, tokens, |b| b as usize);
        return;
    }
    // token 的边界按位置递增，从上一个边界起数到下一个边界之间的字符（不计 UTF-8 后续字节）。
    let bytes = line.as_bytes();
    let (mut byte, mut chars) = (0, 0);
    emit_tokens(raw, tokens, |b| {
        let b = b as usize;
        if b >= byte {
            chars += bytes[byte..b].iter().filter(|&&c| c & 0xC0 != 0x80).count();
        } else {
            chars -= bytes[b..byte].iter().filter(|&&c| c & 0xC0 != 0x80).count();
        }
        byte = b;
        chars
    });
}

/// 按 `at` 换算位置，写出合并后的 token。
fn emit_tokens(raw: &[Raw], tokens: &mut Vec<Token>, mut at: impl FnMut(u32) -> usize) {
    let mut group = u32::MAX;
    for t in raw {
        let Some(Some(kind)) = KINDS.get(usize::from(t.kind)).map(|k| k.1) else {
            continue;
        };
        if kind == TokenKind::Text {
            continue;
        }
        let (start, end) = (at(t.start), at(t.end));
        // 相邻的字符串段与注释段合成一个 token；其他类别只合并同一组中的段（`${PATH}`），
        // 相邻的转义序列逐个保留。
        let joins = matches!(kind, TokenKind::String | TokenKind::Comment)
            || (kind != TokenKind::Escape && t.group != u32::MAX && group == t.group);
        match tokens.last_mut() {
            Some(last) if joins && last.kind == kind && last.end == start => last.end = end,
            _ => tokens.push(Token { start, end, kind }),
        }
        group = t.group;
    }
}

#[cfg(test)]
mod tests;
