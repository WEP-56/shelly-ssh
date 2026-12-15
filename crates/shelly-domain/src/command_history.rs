//! One command shelf per Shelly data directory. Never serialized with preferences.
use std::collections::HashSet;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

const MAX_ENTRIES: usize = 20_000;
const MAX_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_COMMAND_BYTES: usize = 16 * 1024;

#[derive(Default)]
struct Shelf {
    // Newest first; repeated imports keep the more recent local ordering.
    commands: Vec<String>,
    cache: Option<(bool, String, Arc<Vec<String>>)>,
    locked: bool,
    version: u64,
}

#[derive(Clone, Default)]
pub struct CommandHistory {
    state: Arc<Mutex<Shelf>>,
    dirty: Arc<AtomicBool>,
}

impl CommandHistory {
    pub fn same_as(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }

    pub fn matching(&self, prefix: &str) -> (u64, Arc<Vec<String>>) {
        self.lookup(prefix, false)
    }

    /// A local search is not a shell prefix: it spans the complete shared shelf.
    pub fn search(&self, text: &str) -> (u64, Arc<Vec<String>>) {
        self.lookup(&text.to_lowercase(), true)
    }

    fn lookup(&self, text: &str, search: bool) -> (u64, Arc<Vec<String>>) {
        let mut shelf = self.state.lock().expect("history mutex");
        if let Some((mode, previous, matches)) = &shelf.cache
            && *mode == search
            && previous == text
        {
            return (shelf.version, matches.clone());
        }
        let matches: Arc<Vec<_>> = Arc::new(
            shelf
                .commands
                .iter()
                .filter(|cmd| {
                    if search {
                        text.is_empty() || cmd.contains(text) || cmd.to_lowercase().contains(text)
                    } else {
                        cmd.len() > text.len() && cmd.starts_with(text)
                    }
                })
                .cloned()
                .collect(),
        );
        shelf.cache = Some((search, text.into(), matches.clone()));
        (shelf.version, matches)
    }

    pub fn is_locked(&self) -> bool {
        self.state.lock().expect("history mutex").locked
    }

    pub fn len(&self) -> usize {
        self.state.lock().expect("history mutex").commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clear(&self) {
        let mut shelf = self.state.lock().expect("history mutex");
        shelf.commands.clear();
        shelf.cache = None;
        shelf.version = shelf.version.wrapping_add(1);
        self.dirty.store(true, Ordering::Release);
    }

    /// Import one chronological batch. Do not re-promote previous entries on reconnect.
    pub fn import(&self, entries: Vec<String>) {
        self.merge(entries, false);
    }

    pub fn record(&self, cmd: String) {
        self.merge(vec![cmd], true);
    }

    fn merge(&self, entries: Vec<String>, newest: bool) {
        let mut shelf = self.state.lock().expect("history mutex");
        if shelf.locked {
            return;
        }
        let mut seen = HashSet::new();
        let duplicates: HashSet<_> = if newest {
            HashSet::new()
        } else {
            shelf.commands.iter().map(String::as_str).collect()
        };
        let mut changes = Vec::new();
        for cmd in entries.iter().rev() {
            if !duplicates.contains(cmd.as_str()) && eligible(cmd) && seen.insert(cmd.as_str()) {
                changes.push(cmd.clone());
            }
        }
        if changes.is_empty() {
            return;
        }
        let mut bytes = 0;
        changes.extend(
            std::mem::take(&mut shelf.commands)
                .into_iter()
                .filter(|s| !seen.contains(s.as_str())),
        );
        let len = changes
            .iter()
            .take(MAX_ENTRIES)
            .take_while(|s| {
                bytes += s.len();
                bytes <= MAX_BYTES
            })
            .count();
        changes.truncate(len);
        shelf.commands = changes;
        shelf.cache = None;
        shelf.version = shelf.version.wrapping_add(1);
        self.dirty.store(true, Ordering::Release);
    }

    /// The Vault worker owns lifecycle and serialization. Never load data around a lock.
    pub fn restore(&self, commands: Option<Vec<String>>) {
        let mut shelf = self.state.lock().expect("history mutex");
        // While locked only clear() can dirty the shelf. Never undo such a
        // request when an already queued unlock finishes reading the old data.
        let clear_pending = shelf.locked && self.is_dirty();
        shelf.locked = commands.is_none();
        if clear_pending {
            return;
        }
        shelf.cache = None;
        shelf.commands = commands
            .unwrap_or_default()
            .into_iter()
            .filter(|cmd| eligible(cmd))
            .take(MAX_ENTRIES)
            .collect();
        shelf.version = shelf.version.wrapping_add(1);
        self.dirty.store(false, Ordering::Release);
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Acquire)
    }
    /// Only the serialized Vault worker may acknowledge pending writes.
    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }
    /// Stop imports and detach the final pending data in a single critical section.
    pub fn lock_and_drain(&self) -> Option<Vec<String>> {
        let mut shelf = self.state.lock().expect("history mutex");
        shelf.locked = true;
        shelf.cache = None;
        shelf.version = shelf.version.wrapping_add(1);
        let commands = std::mem::take(&mut shelf.commands);
        self.take_dirty().then_some(commands)
    }
    pub fn retry(&self) {
        self.dirty.store(true, Ordering::Release);
    }
    pub fn snapshot(&self) -> Vec<String> {
        self.state.lock().expect("history mutex").commands.clone()
    }
}

/// No command-name allowlist. Only single printable lines are safe for suffix fill.
/// Exclude explicit secrets, not commands that merely contain words like 'config'.
fn eligible(cmd: &str) -> bool {
    if cmd.is_empty() || cmd.len() > MAX_COMMAND_BYTES || cmd.starts_with(char::is_whitespace)
        || cmd.contains("133;Shelly;")
        || cmd.chars().any(|c| c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}' | '\u{feff}'))
    { return false; }
    let lower = cmd.to_ascii_lowercase();
    if [
        "password=",
        "passwd=",
        "passphrase=",
        "token=",
        "secret=",
        "api_key=",
        "apikey=",
        "api-key=",
        "access_key=",
        "authorization:",
        "bearer ",
        "cookie:",
        "--password ",
        "--token ",
        "--secret ",
        "--api-key ",
        "--cookie ",
        "-----begin ",
        "ghp_",
        "github_pat_",
        "sk-proj-",
        "xoxb-",
    ]
    .iter()
    .any(|pattern| lower.contains(pattern))
    {
        return false;
    }
    !lower.split_ascii_whitespace().any(|part| {
        part.split_once("://").is_some_and(|(_, tail)| {
            tail.split('/')
                .next()
                .is_some_and(|authority| authority.contains('@') && authority.contains(':'))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_are_global_deduplicated_and_not_restricted_by_program() {
        let shared = CommandHistory::default();
        shared.import(
            ["pnpm dev", "git config --list", "pnpm build", "pnpm dev"]
                .map(str::to_owned)
                .to_vec(),
        );
        shared.clone().record("pnpm build".to_owned());
        shared.import(vec!["pnpm dev".into()]);
        assert_eq!(
            shared.matching("p").1.as_slice(),
            ["pnpm build", "pnpm dev"]
        );
        assert_eq!(shared.matching("g").1.as_slice(), ["git config --list"]);
        shared.clone().clear();
        assert!(shared.snapshot().is_empty());
    }
    #[test]
    fn disallow_terminal_controls_and_obvious_inline_secrets_not_punctuation() {
        for cmd in [
            "sudo apt update",
            "rg '文件.txt' | head",
            "pnpm run custom; printf ok",
            "echo \"$HOME\"",
            "./mytool --opt=123",
            "kubectl get secrets",
        ] {
            assert!(eligible(cmd), "{cmd}");
        }
        for cmd in [
            " hidden",
            "a\rb",
            "a\nb",
            "a\x1bb",
            "a\tb",
            "curl -H 'Authorization: Bearer abc'",
            "tool --token abc",
            "curl https://name:pass@example.com/",
        ] {
            assert!(!eligible(cmd), "{cmd}");
        }
    }
}
