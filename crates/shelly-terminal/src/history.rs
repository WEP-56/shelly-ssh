//! A per-PTY, in-memory shelf of explicit Bash command reports.
//! No keyboard buffer, scrollback search, prompt heuristics or remote file access.
use super::{CellFlags, Events, Mode, Point, SharedTerminal, Term};
use alacritty_terminal::index::Column;
use std::collections::VecDeque;

const LIMIT: usize = 128;
const MAX_LINE: usize = 160;
const MAX_REPORT: usize = MAX_LINE + 24;

// This is not an authentication boundary: use only on trusted hosts. The random
// per-PTY tag prevents accidental cross-talk and stale reports after reconnect.
pub(super) struct History {
    pub(super) enabled: bool,
    marker: Vec<u8>,
    tag: String,
    matched: usize,
    report: Vec<u8>,
    prompt: Option<(u64, Point)>,
    submitted: Option<u64>,
    commands: VecDeque<String>,
}

pub struct Suggestions {
    pub commands: Vec<String>,
    pub prefix_len: usize,
}

impl History {
    fn new(tag: &str) -> Self {
        Self {
            enabled: true,
            tag: tag.to_owned(),
            marker: format!("\x1b]133;Shelly;{tag};").into_bytes(),
            matched: 0,
            report: Vec::new(),
            prompt: None,
            submitted: None,
            commands: VecDeque::new(),
        }
    }

    // The VT processor is still authoritative. Split only at BEL while the hook is
    // armed so the prompt marker can be associated with the exact grid cursor,
    // even if a packet also contains a subsequent Readline redraw.
    pub(super) fn feed(&mut self, term: &Term<Events>, bytes: &[u8]) {
        if term.mode().intersects(Mode::ALT_SCREEN | Mode::MOUSE_MODE) {
            self.invalidate();
            return;
        }
        if self.matched == 0
            && !bytes.contains(&0x1b)
            && term.mode().contains(Mode::BRACKETED_PASTE)
        {
            return;
        }
        for &b in bytes {
            if b == 0x1b {
                self.matched = 1;
                self.report.clear();
            } else if self.matched == 0 {
                continue;
            } else if self.matched < self.marker.len() {
                self.matched = if self.marker[self.matched] == b {
                    self.matched + 1
                } else {
                    0
                };
            } else if b == 7 {
                self.accept(term);
                self.matched = 0;
                self.report.clear();
            } else if self.report.len() < MAX_REPORT && (32..=126).contains(&b) {
                self.report.push(b);
            } else {
                self.invalidate();
            }
        }
        if !term.mode().contains(Mode::BRACKETED_PASTE) {
            self.prompt = None;
        }
    }

    fn accept(&mut self, term: &Term<Events>) {
        self.prompt = None;
        let submitted = self.submitted.take();
        let Ok(report) = std::str::from_utf8(&self.report) else {
            return;
        };
        let mut fields = report.split(';');
        let kind = fields.next();
        let Some(id) = fields.next().and_then(|s| s.parse::<u64>().ok()) else {
            return;
        };
        match (kind, fields.next(), fields.next()) {
            (Some("B"), None, None) if term.mode().contains(Mode::BRACKETED_PASTE) => {
                self.prompt = Some((id, term.grid().cursor.point));
            }
            (Some("C"), Some(cmd), None) if submitted == Some(id) && eligible(cmd) => {
                self.commands.retain(|s| s != cmd);
                self.commands.push_front(cmd.to_owned());
                self.commands.truncate(LIMIT);
            }
            _ => {}
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.matched = 0;
        self.report.clear();
        self.prompt = None;
        self.submitted = None;
    }
}

fn eligible(cmd: &str) -> bool {
    if cmd.len() > MAX_LINE
        || !cmd
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._/-".contains(&b))
        || cmd.split(' ').any(|s| s.is_empty() || s.len() > 48)
    {
        return false;
    }
    let lower = cmd.to_ascii_lowercase();
    !PRIVATE.iter().any(|needle| lower.contains(needle))
        && COMMANDS.contains(&cmd.split(' ').next().unwrap_or_default())
}

// Shared by the Bash-side prefilter and the stricter local validator.
const COMMANDS: &[&str] = &[
    "git",
    "ls",
    "cd",
    "pwd",
    "du",
    "df",
    "free",
    "ps",
    "uname",
    "date",
    "uptime",
    "whoami",
    "hostname",
    "systemctl",
    "journalctl",
    "docker",
    "kubectl",
    "tree",
    "cat",
    "head",
    "tail",
    "less",
    "which",
    "stat",
    "file",
    "ip",
    "wc",
];
const PRIVATE: &[&str] = &[
    "pass",
    "token",
    "secret",
    "auth",
    "login",
    "key",
    "credential",
    "cookie",
    "bearer",
    "private",
    "config",
    "env",
    ".ssh",
    ".pem",
    ".netrc",
    ".kube",
    "shadow",
    "history",
    "access",
    "session",
    "ghp_",
    "sk-",
    "akia",
    "id_rsa",
    "id_ed25519",
    "github_pat_",
    "xoxb-",
];

impl SharedTerminal {
    /// Returns one line for the *user* to review, paste and submit. Never send it automatically.
    pub fn history_hook(&self, tag: &str) -> Option<String> {
        if tag.len() != 32 || !tag.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let mut engine = self.inner.lock().expect("terminal mutex");
        let history = engine.history.get_or_insert_with(|| History::new(tag));
        Some(
            include_str!("history/bash.sh")
                .trim_end()
                .replace("@ID@", &history.tag)
                .replace("@COMMANDS@", &COMMANDS.join("|"))
                .replace("@PRIVATE@", &PRIVATE.join("*|*")),
        )
    }

    /// Only an explicit, unmodified Enter at a marked prompt arms one command report.
    pub fn history_submit(&self) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        if let Some(h) = &mut engine.history {
            h.submitted = h.prompt.take().map(|(id, _)| id);
        }
    }

    /// Paste, snippet execution, interrupted input and resize invalidate the current line.
    pub fn history_cancel_line(&self) {
        if let Some(h) = &mut self.inner.lock().expect("terminal mutex").history {
            h.invalidate();
        }
    }

    /// Keep the tag while disabled so toggling back on does not require reinstalling the hook.
    pub fn update_history(&self, enabled: bool, clear: bool) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        if let Some(h) = &mut engine.history {
            h.enabled = enabled;
            if clear || !enabled {
                h.commands.clear();
                h.invalidate();
            }
        }
    }

    pub fn history_suggestions(&self, revision: u64) -> Option<Suggestions> {
        let engine = self.inner.lock().expect("terminal mutex");
        let history = engine.history.as_ref()?;
        let (_, start) = history.prompt?;
        let grid = engine.term.grid();
        let end = grid.cursor.point;
        let mode = engine.term.mode();
        if self.revision() != revision
            || grid.display_offset() != 0
            || !mode.contains(Mode::BRACKETED_PASTE | Mode::SHOW_CURSOR)
            || mode.intersects(Mode::ALT_SCREEN | Mode::MOUSE_MODE)
            || start.line != end.line
            || start.column >= end.column
            || end.column.0 - start.column.0 > MAX_LINE
            || engine.term.selection.is_some()
            || history.commands.is_empty()
        {
            return None;
        }
        // Only compare the current, visibly echoed single-line prefix after a
        // marked prompt. Never derive stored history from terminal cells.
        let row = &grid[end.line];
        if (end.column.0..engine.size.cols as usize).any(|col| row[Column(col)].c != ' ') {
            return None;
        }
        let mut prefix = String::new();
        for col in start.column.0..end.column.0 {
            let cell = &row[Column(col)];
            if !cell.c.is_ascii()
                || cell
                    .flags
                    .intersects(CellFlags::HIDDEN | CellFlags::WRAPLINE)
                || cell.zerowidth().is_some()
            {
                return None;
            }
            prefix.push(cell.c);
        }
        let commands: Vec<_> = history
            .commands
            .iter()
            .filter(|s| s.len() > prefix.len() && s.starts_with(&prefix))
            .cloned()
            .collect();
        (!commands.is_empty()).then_some(Suggestions {
            commands,
            prefix_len: prefix.len(),
        })
    }
}

#[cfg(test)]
#[path = "history/tests.rs"]
mod tests;
