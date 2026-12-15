//! A PTY only supplies a prompt and reports from its explicitly connected Bash.
//! The command shelf itself is shared by every interactive pane in one Vault.
use super::{CellFlags, Events, Mode, Point, SharedTerminal, Term};
use alacritty_terminal::index::Column;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use shelly_domain::command_history::{CommandHistory, MAX_COMMAND_BYTES};

const MAX_REPORT: usize = MAX_COMMAND_BYTES * 2 + 64;
const MAX_IMPORT: usize = 6 * 1024 * 1024;

/// A random per-PTY tag avoids accidental cross-talk, not a trust boundary.
pub(super) struct History {
    pub(super) enabled: bool,
    marker: Vec<u8>,
    tag: String,
    matched: usize,
    report: Vec<u8>,
    prompt: Option<(Option<u64>, Point)>,
    submitted: Option<u64>,
    importing: bool,
    import_result: Option<Result<usize, ()>>,
    commands: CommandHistory,
}

pub struct Suggestions {
    pub commands: std::sync::Arc<Vec<String>>,
    prefix: String,
    query: Option<String>,
    pub version: u64,
}

impl History {
    fn new(commands: CommandHistory) -> Self {
        Self {
            enabled: true,
            tag: String::new(),
            marker: Vec::new(),
            matched: 0,
            report: Vec::new(),
            prompt: None,
            submitted: None,
            importing: false,
            import_result: None,
            commands,
        }
    }

    // The VT processor is authoritative. Split at BEL to locate the exact prompt
    // cursor, even if another Readline redraw is included in the same packet.
    pub(super) fn feed(&mut self, term: &Term<Events>, bytes: &[u8]) {
        if term.mode().intersects(Mode::ALT_SCREEN | Mode::MOUSE_MODE) {
            self.invalidate();
            return;
        }
        if !term.mode().contains(Mode::BRACKETED_PASTE) {
            self.prompt = None;
        }
        if self.marker.is_empty() || (self.matched == 0 && !bytes.contains(&0x1b)) {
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
                if self.report.capacity() > MAX_REPORT {
                    self.report = Vec::new();
                }
            } else if (32..=126).contains(&b)
                && (self.report.len() < MAX_REPORT
                    || (self.importing
                        && self.report.starts_with(b"I;")
                        && self.report.len() < MAX_IMPORT))
            {
                self.report.push(b);
            } else {
                self.invalidate();
            }
        }
    }

    fn accept(&mut self, term: &Term<Events>) {
        self.prompt = None;
        let submitted = self.submitted.take();
        let Ok(report) = std::str::from_utf8(&self.report) else {
            return;
        };
        let Some((kind, data)) = report.split_once(';') else {
            return;
        };
        match kind {
            "I" | "X" if self.importing => {
                self.importing = false;
                self.import_result = Some(if kind == "I" {
                    import(&self.commands, &self.tag, data)
                } else {
                    Err(())
                });
            }
            "B" if term.mode().contains(Mode::BRACKETED_PASTE) => {
                if let Ok(id) = data.parse() {
                    self.prompt = Some((Some(id), term.grid().cursor.point));
                }
            }
            "C" => {
                let Some((id, encoded)) = data.split_once(';') else {
                    return;
                };
                let Ok(id) = id.parse::<u64>() else { return };
                if submitted != Some(id) {
                    return;
                }
                let Ok(bytes) = STANDARD.decode(encoded) else {
                    return;
                };
                let Ok(line) = std::str::from_utf8(&bytes) else {
                    return;
                };
                if let Some((number, cmd)) = line.strip_suffix('\n').and_then(history_row)
                    && id == number
                {
                    self.commands.record(cmd.to_owned());
                }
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

fn history_row(row: &str) -> Option<(u64, &str)> {
    let row = row.trim_start_matches(' ');
    let end = row.find(|c: char| !c.is_ascii_digit())?;
    let id = row[..end].parse().ok()?;
    let rest = &row[end..];
    Some((
        id,
        rest.strip_prefix("  ")
            .or_else(|| rest.strip_prefix("* "))?,
    ))
}

// Each Bash record starts with HISTTIMEFORMAT's unique prefix; a multiline
// command is skipped as a whole, never split into separately executable lines.
fn import(commands: &CommandHistory, tag: &str, data: &str) -> Result<usize, ()> {
    let bytes = STANDARD.decode(data).map_err(|_| ())?;
    let prefix = format!("{tag}:");
    let mut rows = Vec::new();
    let mut current = None;
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        let row = std::str::from_utf8(line)
            .ok()
            .and_then(|l| l.strip_suffix('\n'))
            .and_then(history_row)
            .and_then(|(_, cmd)| cmd.strip_prefix(&prefix));
        if let Some(s) = row {
            if let Some(value) = current.take() {
                rows.push(value);
            }
            current = Some(s.to_owned());
        } else {
            current = None;
        }
    }
    if let Some(value) = current {
        rows.push(value);
    }
    if commands.is_locked() {
        return Err(());
    }
    commands.import(rows);
    Ok(commands.len())
}

impl SharedTerminal {
    pub fn share_history(&self, shelf: &CommandHistory) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        let h = engine
            .history
            .get_or_insert_with(|| History::new(shelf.clone()));
        if !h.commands.same_as(shelf) {
            h.commands = shelf.clone();
            h.invalidate();
        }
        h.enabled = true;
    }

    /// Return a single reviewable line. The caller must never submit it.
    pub fn history_hook(&self, tag: &str) -> Option<String> {
        if tag.len() != 32 || !tag.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let mut engine = self.inner.lock().expect("terminal mutex");
        let h = engine
            .history
            .get_or_insert_with(|| History::new(CommandHistory::default()));
        if !h.enabled || h.commands.is_locked() {
            return None;
        }
        if h.tag.is_empty() {
            h.tag = tag.into();
            h.marker = format!("\x1b]133;Shelly;{tag};").into_bytes();
        }
        h.importing = true;
        h.import_result = None;
        Some(
            include_str!("history/bash.sh")
                .trim_end()
                .replace("@ID@", &h.tag),
        )
    }

    pub fn take_history_import(&self) -> Option<Result<usize, ()>> {
        self.inner
            .lock()
            .ok()?
            .history
            .as_mut()?
            .import_result
            .take()
    }

    /// Permit a shared lookup even before importing from a second shell. Only
    /// recognize an empty conventional prompt at the start of a *local* edit.
    /// This fallback can never record anything or arm a Bash submission.
    pub fn history_begin_edit(&self) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        let Some(history) = &engine.history else {
            return;
        };
        if !history.enabled || history.prompt.is_some() || !plain_prompt(&engine.term) {
            return;
        }
        let point = engine.term.grid().cursor.point;
        engine.history.as_mut().unwrap().prompt = Some((None, point));
    }

    pub fn history_at_prompt(&self) -> bool {
        let engine = self.inner.lock().expect("terminal mutex");
        if !engine
            .term
            .mode()
            .contains(Mode::BRACKETED_PASTE | Mode::SHOW_CURSOR)
            || engine
                .term
                .mode()
                .intersects(Mode::ALT_SCREEN | Mode::MOUSE_MODE)
            || engine.term.grid().display_offset() != 0
            || engine
                .term
                .selection
                .as_ref()
                .and_then(|s| s.to_range(&engine.term))
                .is_some()
        {
            return false;
        }
        plain_prompt(&engine.term)
            || engine.history.as_ref().is_some_and(|h| {
                h.prompt
                    .is_some_and(|(id, p)| id.is_some() && p == engine.term.grid().cursor.point)
            })
    }

    pub fn history_submit(&self) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        if let Some(h) = &mut engine.history {
            h.submitted = h.prompt.take().and_then(|(id, _)| id);
        }
    }

    pub fn history_cancel_line(&self) {
        if let Some(h) = &mut self.inner.lock().expect("terminal mutex").history {
            h.invalidate();
        }
    }

    pub fn update_history(&self, enabled: bool, clear: bool) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        if let Some(h) = &mut engine.history {
            h.enabled = enabled;
            if clear || !enabled {
                h.importing = false;
                h.import_result = None;
                h.invalidate();
            }
        }
    }

    pub fn history_suggestions(&self, revision: u64) -> Option<Suggestions> {
        self.history_lookup(revision, None)
    }

    /// Some(query) keeps the picker active even with no search hits.
    pub fn history_lookup(&self, revision: u64, query: Option<&str>) -> Option<Suggestions> {
        let engine = self.inner.lock().expect("terminal mutex");
        let history = engine.history.as_ref()?;
        let (_, start) = history.prompt?;
        let grid = engine.term.grid();
        let end = grid.cursor.point;
        let mode = engine.term.mode();
        if !history.enabled
            || history.commands.is_locked()
            || self.revision() != revision
            || grid.display_offset() != 0
            || !mode.contains(Mode::BRACKETED_PASTE | Mode::SHOW_CURSOR)
            || mode.intersects(Mode::ALT_SCREEN | Mode::MOUSE_MODE)
            || start.line != end.line
            || start.column > end.column
            || engine
                .term
                .selection
                .as_ref()
                .and_then(|s| s.to_range(&engine.term))
                .is_some()
        {
            return None;
        }
        let row = &grid[end.line];
        if (end.column.0..engine.size.cols as usize).any(|col| row[Column(col)].c != ' ') {
            return None;
        }
        let mut prefix = String::new();
        for col in start.column.0..end.column.0 {
            let cell = &row[Column(col)];
            if cell
                .flags
                .intersects(CellFlags::HIDDEN | CellFlags::WRAPLINE)
            {
                return None;
            }
            if !cell.flags.contains(CellFlags::WIDE_CHAR_SPACER) {
                prefix.push(cell.c);
                if let Some(chars) = cell.zerowidth() {
                    prefix.extend(chars.iter());
                }
            }
        }
        if prefix.trim().is_empty() && !(prefix.is_empty() && query.is_some()) {
            return None;
        }
        let (version, commands) = match query {
            Some(q) if !q.is_empty() || prefix.is_empty() => history.commands.search(q),
            _ => history.commands.matching(&prefix),
        };
        (query.is_some() || !commands.is_empty()).then_some(Suggestions {
            commands,
            query: query.map(str::to_owned),
            prefix,
            version,
        })
    }

    /// Recheck the terminal and shelf after the keyboard or pointer event.
    pub fn history_fill(
        &self,
        revision: u64,
        shown: &Suggestions,
        index: usize,
    ) -> Option<Vec<u8>> {
        let current = self.history_lookup(revision, shown.query.as_deref())?;
        let cmd = current.commands.get(index)?;
        if current.version != shown.version
            || shown.commands.get(index)? != cmd
            || current.prefix != shown.prefix
        {
            return None;
        }
        if !current.prefix.is_empty()
            && let Some(suffix) = cmd.strip_prefix(&current.prefix)
        {
            return Some(suffix.as_bytes().to_vec());
        }
        // Only explicit search can replace the line. The verified prompt starts
        // an unwrapped line, cursor at its end, bracketed paste still enabled.
        // Readline Ctrl+U clears to the start regardless of Unicode cell width.
        // Never replay control bytes from a command, or synthesize a Return.
        shown.query.as_ref()?;
        let clear = if current.prefix.is_empty() {
            ""
        } else {
            "\x15"
        };
        Some(format!("{clear}\x1b[200~{cmd}\x1b[201~").into_bytes())
    }
}

fn plain_prompt(term: &Term<Events>) -> bool {
    use alacritty_terminal::grid::Dimensions;
    let grid = term.grid();
    let pos = grid.cursor.point;
    let mode = term.mode();
    if pos.column.0 < 2
        || grid.display_offset() != 0
        || term
            .selection
            .as_ref()
            .and_then(|s| s.to_range(term))
            .is_some()
        || !mode.contains(Mode::BRACKETED_PASTE | Mode::SHOW_CURSOR)
        || mode.intersects(Mode::ALT_SCREEN | Mode::MOUSE_MODE)
    {
        return false;
    }
    let row = &grid[pos.line];
    let chars: String = (0..pos.column.0).map(|i| row[Column(i)].c).collect();
    let Some(base) = ["$ ", "# ", "% ", "❯ "]
        .iter()
        .find_map(|end| chars.strip_suffix(end))
    else {
        return false;
    };
    (base.is_empty() || base.contains('@') || base.starts_with("bash-") || base.starts_with("zsh-"))
        && (pos.column.0..term.columns()).all(|i| row[Column(i)].c == ' ')
}

#[cfg(test)]
#[path = "history/tests.rs"]
mod tests;
