//! Background document search. One lazily started worker per open search retains
//! only the latest pending job; snapshots use Rope's shared storage until scanned.
use regex::{Regex, RegexBuilder};
use ropey::Rope;
use std::{
    ops::Range,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use winc_core::{Change, EditKind, Selection, Transaction};

const MAX_MATCHES: usize = 100_000;
const MAX_BYTES: usize = 20 * 1024 * 1024;
type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}
impl Default for FindOptions {
    fn default() -> Self {
        Self {
            case_sensitive: true,
            whole_word: false,
            regex: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FindStatus {
    Empty,
    Searching,
    Replacing,
    Ready {
        count: usize,
        current: Option<usize>,
        limited: bool,
    },
    Invalid(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    version: u64,
    query: String,
    options: FindOptions,
}

#[derive(Debug)]
struct Match {
    bytes: Range<usize>,
    chars: Range<usize>,
}

#[derive(Debug)]
struct Matches {
    rope: Rope,
    raw: String,
    regex: Regex,
    options: FindOptions,
    hits: Vec<Match>,
    limited: bool,
}

enum Work {
    Scan {
        rope: Rope,
        key: Key,
    },
    Replace {
        matches: Arc<Matches>,
        replacement: String,
        only: Option<usize>,
        selection: Selection,
    },
}

struct Job {
    work: Work,
    cancelled: Arc<AtomicBool>,
    wake: Wake,
}
enum Answer {
    Scanned(Matches),
    Replaced(Replacement),
    Error(String),
}
pub(crate) struct Replacement {
    pub count: usize,
    pub prepared: Option<(Rope, Transaction, usize)>,
}

#[derive(Default)]
struct Slot {
    pending: Option<Job>,
    answer: Option<Answer>,
    stop: bool,
}
struct Worker {
    slot: Arc<(Mutex<Slot>, Condvar)>,
    cancelled: Arc<AtomicBool>,
}

impl Worker {
    fn new() -> Self {
        let slot = Arc::new((Mutex::new(Slot::default()), Condvar::new()));
        let thread_slot = slot.clone();
        std::thread::Builder::new()
            .name("shelly-find".into())
            .spawn(move || {
                loop {
                    let job = {
                        let (lock, changed) = &*thread_slot;
                        let mut slot = lock.lock().unwrap();
                        while slot.pending.is_none() && !slot.stop {
                            slot = changed.wait(slot).unwrap();
                        }
                        if slot.stop {
                            return;
                        }
                        slot.pending.take().unwrap()
                    };
                    let answer = match job.work {
                        Work::Scan { rope, key } => {
                            scan(rope, &key, &job.cancelled).map(Answer::Scanned)
                        }
                        Work::Replace {
                            matches,
                            replacement,
                            only,
                            selection,
                        } => replace(&matches, &replacement, only, selection, &job.cancelled)
                            .map(Answer::Replaced),
                    }
                    .unwrap_or_else(Answer::Error);
                    let mut slot = thread_slot.0.lock().unwrap();
                    if !slot.stop && !job.cancelled.load(Ordering::Acquire) {
                        slot.answer = Some(answer);
                        drop(slot);
                        (job.wake)();
                    }
                }
            })
            .expect("search worker");
        Self {
            slot,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
    fn submit(&mut self, work: Work, wake: Wake) {
        self.cancelled.store(true, Ordering::Release);
        self.cancelled = Arc::new(AtomicBool::new(false));
        let mut slot = self.slot.0.lock().unwrap();
        slot.answer = None;
        slot.pending = Some(Job {
            work,
            cancelled: self.cancelled.clone(),
            wake,
        });
        self.slot.1.notify_one();
    }
    fn cancel(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        let mut slot = self.slot.0.lock().unwrap();
        slot.pending = None;
        slot.answer = None;
    }
    fn take(&self) -> Option<Answer> {
        self.slot.0.lock().unwrap().answer.take()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        let mut slot = self.slot.0.lock().unwrap();
        slot.stop = true;
        slot.pending = None;
        slot.answer = None;
        self.slot.1.notify_one();
    }
}

#[derive(Default)]
pub(crate) struct Search {
    key: Option<Key>,
    worker: Option<Worker>,
    matches: Option<Arc<Matches>>,
    error: Option<String>,
    replacing: bool,
    current: Option<usize>,
    wake: Option<Wake>,
    pub notice: Option<Result<usize, String>>,
}
impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Search")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl Search {
    pub fn refresh(
        &mut self,
        rope: &Rope,
        version: u64,
        query: &str,
        options: FindOptions,
        wake: Wake,
    ) -> Option<Replacement> {
        if !self.matches_key(version, query, options) {
            if let Some(worker) = &mut self.worker {
                worker.cancel();
            }
            self.key = Some(Key {
                version,
                query: query.into(),
                options,
            });
            self.matches = None;
            self.error = None;
            self.current = None;
            self.replacing = false;
            self.notice = None;
            if !query.is_empty() {
                self.worker.get_or_insert_with(Worker::new).submit(
                    Work::Scan {
                        rope: rope.clone(),
                        key: self.key.clone().unwrap(),
                    },
                    wake.clone(),
                );
            }
        }
        self.wake = Some(wake);
        match self.worker.as_ref().and_then(Worker::take) {
            Some(Answer::Scanned(matches)) => self.matches = Some(Arc::new(matches)),
            Some(Answer::Replaced(plan)) => {
                self.replacing = false;
                self.notice = Some(Ok(plan.count));
                return Some(plan);
            }
            Some(Answer::Error(error)) => {
                if self.replacing {
                    self.replacing = false;
                    self.notice = Some(Err(error));
                } else {
                    self.error = Some(error);
                }
            }
            None => {}
        }
        None
    }

    pub fn matches_key(&self, version: u64, query: &str, options: FindOptions) -> bool {
        self.key
            .as_ref()
            .is_some_and(|k| k.version == version && k.query == query && k.options == options)
    }

    pub fn status(&self, selection: Selection) -> FindStatus {
        if self.key.as_ref().is_none_or(|k| k.query.is_empty()) {
            return FindStatus::Empty;
        }
        if let Some(error) = &self.error {
            return FindStatus::Invalid(error.clone());
        }
        if self.replacing {
            return FindStatus::Replacing;
        }
        let Some(matches) = &self.matches else {
            return FindStatus::Searching;
        };
        let current = self.selected(selection).map(|i| i + 1);
        FindStatus::Ready {
            count: matches.hits.len(),
            current,
            limited: matches.limited,
        }
    }

    fn selected(&self, selection: Selection) -> Option<usize> {
        let hits = &self.matches.as_ref()?.hits;
        let range = selection.from()..selection.to();
        let index = hits.partition_point(|m| m.chars.start < range.start);
        hits.get(index)
            .filter(|m| m.chars == range && (!range.is_empty() || self.current == Some(index)))
            .map(|_| index)
    }

    pub fn navigate(&mut self, selection: Selection, backwards: bool) -> Option<Selection> {
        if self.replacing {
            return None;
        }
        let hits = &self.matches.as_ref()?.hits;
        if hits.is_empty() {
            return None;
        }
        let index = if let Some(current) = self.selected(selection) {
            if backwards {
                (current + hits.len() - 1) % hits.len()
            } else {
                (current + 1) % hits.len()
            }
        } else if backwards {
            let from = selection.from();
            hits.iter()
                .rposition(|m| m.chars.end <= from)
                .unwrap_or(hits.len() - 1)
        } else {
            hits.iter()
                .position(|m| m.chars.start >= selection.to())
                .unwrap_or(0)
        };
        self.current = Some(index);
        let range = &hits[index].chars;
        Some(Selection::new(range.start, range.end))
    }

    pub fn replace(&mut self, replacement: &str, selection: Selection, all: bool) -> bool {
        if self.replacing {
            return false;
        }
        let Some(matches) = self.matches.clone() else {
            return false;
        };
        if matches.hits.is_empty() {
            return false;
        }
        let only = if all {
            None
        } else {
            let Some(index) = self.selected(selection) else {
                return false;
            };
            Some(index)
        };
        self.replacing = true;
        self.notice = None;
        self.worker.as_mut().unwrap().submit(
            Work::Replace {
                matches,
                replacement: replacement.into(),
                only,
                selection,
            },
            self.wake.clone().unwrap(),
        );
        true
    }

    pub fn close(&mut self) {
        *self = Self::default();
    }
}

fn scan(rope: Rope, key: &Key, cancelled: &AtomicBool) -> Result<Matches, String> {
    if key.query.len() > 16 * 1024 {
        return Err("查找条件超过 16 KiB，请缩小范围".into());
    }
    let pattern = if key.options.regex {
        key.query.clone()
    } else {
        regex::escape(&key.query)
    };
    let regex = RegexBuilder::new(&pattern)
        .case_insensitive(!key.options.case_sensitive)
        .multi_line(true)
        .size_limit(4 * 1024 * 1024)
        .dfa_size_limit(2 * 1024 * 1024)
        .build()
        .map_err(|e| e.to_string())?;
    let raw = rope.to_string();
    let mut hits = Vec::new();
    let mut limited = false;
    for m in regex.find_iter(&raw) {
        if cancelled.load(Ordering::Acquire) {
            break;
        }
        if key.options.whole_word && !whole_word(&raw, m.range()) {
            continue;
        }
        if hits.len() == MAX_MATCHES {
            limited = true;
            break;
        }
        hits.push(Match {
            chars: rope.byte_to_char(m.start())..rope.byte_to_char(m.end()),
            bytes: m.range(),
        });
    }
    Ok(Matches {
        rope,
        raw,
        regex,
        options: key.options,
        hits,
        limited,
    })
}

// Winc's word rule: alphanumeric or underscore. Punctuation at a matched edge
// does not require a boundary, so operators such as "->" remain searchable.
fn whole_word(raw: &str, range: Range<usize>) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let edge = |outside: Option<char>, inside: Option<char>| {
        !outside.is_some_and(word) || !inside.is_some_and(word)
    };
    edge(
        raw[..range.start].chars().next_back(),
        raw[range.start..].chars().next(),
    ) && edge(
        raw[range.end..].chars().next(),
        raw[..range.end].chars().next_back(),
    )
}

fn unescape(template: &str) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let escaped = match chars.peek() {
                Some('n') => Some('\n'),
                Some('t') => Some('\t'),
                Some('\\') => Some('\\'),
                _ => None,
            };
            if let Some(c) = escaped {
                chars.next();
                out.push(c);
                continue;
            }
        }
        out.push(c);
    }
    out
}

fn replace(
    matches: &Matches,
    replacement: &str,
    only: Option<usize>,
    selection: Selection,
    cancelled: &AtomicBool,
) -> Result<Replacement, String> {
    if only.is_none() && matches.limited {
        return Err("匹配超过 100,000 处，请缩小查找范围；未应用替换".into());
    }
    if replacement.len() > MAX_BYTES {
        return Err("替换文本超过 20 MiB，未应用此操作".into());
    }
    let template = if matches.options.regex {
        unescape(replacement)
    } else {
        replacement.into()
    };
    let template = template.replace("\r\n", "\n").replace('\r', "\n");
    let mut removed_bytes = 0;
    let mut inserted_bytes = 0;
    let mut changes = Vec::new();
    let mut after = selection;
    for (index, hit) in matches.hits.iter().enumerate() {
        if cancelled.load(Ordering::Acquire) {
            return Err("查找条件或文档已变化，替换已取消".into());
        }
        if only.is_some_and(|i| i != index) {
            continue;
        }
        let inserted = if matches.options.regex {
            let caps = matches
                .regex
                .captures_at(&matches.raw, hit.bytes.start)
                .ok_or("匹配已失效")?;
            let m = caps.get(0).ok_or("匹配已失效")?;
            if m.range() != hit.bytes {
                return Err("匹配已失效".into());
            }
            let mut out = String::new();
            let mut exceeded = false;
            regex_automata::util::interpolate::string(
                &template,
                |index, dst| {
                    if let Some(group) = caps.get(index) {
                        if inserted_bytes + dst.len() + group.len() <= MAX_BYTES {
                            dst.push_str(group.as_str());
                        } else {
                            exceeded = true;
                        }
                    }
                },
                |name| {
                    matches
                        .regex
                        .capture_names()
                        .position(|candidate| candidate == Some(name))
                },
                &mut out,
            );
            if exceeded {
                return Err("替换展开超过 20 MiB，未应用此操作".into());
            }
            out
        } else {
            template.clone()
        };
        removed_bytes += hit.bytes.len();
        inserted_bytes += inserted.len();
        if inserted_bytes > MAX_BYTES {
            return Err("替换后文本超过 20 MiB，未应用此操作".into());
        }
        if only.is_some() {
            after = Selection::point(hit.chars.start + inserted.chars().count());
        }
        changes.push(Change {
            start: hit.chars.start,
            removed: matches.raw[hit.bytes.clone()].into(),
            inserted,
        });
    }
    if matches.raw.len() - removed_bytes + inserted_bytes > MAX_BYTES {
        return Err("替换后文本超过 20 MiB，未应用此操作".into());
    }
    let count = changes.len();
    changes.reverse();
    if only.is_none() {
        after = Selection::point(0);
    }
    let prepared = if changes
        .iter()
        .all(|change| change.removed == change.inserted)
    {
        None
    } else {
        let transaction = Transaction::new(changes, selection, after, EditKind::Other);
        let line = matches.rope.char_to_line(transaction.first_offset());
        let mut text = matches.rope.clone();
        for change in &transaction.changes {
            if cancelled.load(Ordering::Acquire) {
                return Err("查找条件或文档已变化，替换已取消".into());
            }
            change.apply(&mut text);
        }
        Some((text, transaction, line))
    };
    Ok(Replacement { count, prepared })
}

#[cfg(test)]
#[path = "search/tests.rs"]
mod tests;
