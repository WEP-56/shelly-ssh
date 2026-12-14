use super::{LIMIT, SharedTerminal, eligible};
use crate::engine::GridSize;

const TAG: &str = "0123456789abcdef0123456789abcdef";

fn armed() -> SharedTerminal {
    let term = SharedTerminal::new(GridSize::new(90, 8));
    assert!(term.history_hook("bad;tag").is_none());
    let hook = term.history_hook(TAG).unwrap();
    assert!(hook.contains(TAG));
    assert!(!hook.contains(['\r', '\n']));
    term
}

fn prompt(term: &SharedTerminal, id: u64) {
    term.feed(format!("\r\n\x1b[?2004h$ \x1b]133;Shelly;{TAG};B;{id}\x07").as_bytes());
}

fn report(term: &SharedTerminal, id: u64, cmd: &str) {
    let data = format!("\r\n\x1b[?2004l\r\x1b]133;Shelly;{TAG};C;{id};{cmd}\x07");
    for fragment in data.as_bytes().chunks(3) {
        term.feed(fragment);
    }
}

fn submit(term: &SharedTerminal, id: u64, cmd: &str) {
    prompt(term, id);
    term.feed(cmd.as_bytes());
    term.history_submit();
    report(term, id, cmd);
}

fn cmds(term: &SharedTerminal) -> Vec<String> {
    term.history_suggestions(term.revision())
        .map_or_else(Vec::new, |m| m.commands)
}

#[test]
fn only_explicit_shell_reports_after_interactive_submission() {
    let t = armed();
    t.feed(b"root@host:~# git noninteractive\r\nPassword: ");
    report(&t, 1, "git forged");
    prompt(&t, 2);
    t.history_cancel_line();
    t.history_submit();
    report(&t, 2, "git pasted");
    prompt(&t, 3);
    t.history_submit();
    report(&t, 2, "git ignored");
    submit(&t, 4, "git status");
    submit(&t, 5, "git log --oneline -8");
    submit(&t, 6, "git status");
    submit(&t, 7, "ls -la");
    prompt(&t, 8);
    t.feed(b"g");
    assert_eq!(cmds(&t), ["git status", "git log --oneline -8"]);
    t.feed(b"it lo");
    assert_eq!(cmds(&t), ["git log --oneline -8"]);
    t.feed(b"\x1b[D");
    assert!(cmds(&t).is_empty(), "editing mid-line is not append");
    t.feed(b"\x1b[C");
    assert_eq!(cmds(&t), ["git log --oneline -8"]);
    let other = armed();
    prompt(&other, 8);
    other.feed(b"g");
    assert!(cmds(&other).is_empty());
    t.update_history(true, true);
    prompt(&t, 9);
    t.feed(b"g");
    assert!(cmds(&t).is_empty());
}

#[test]
fn connection_reset_tui_scrollback_and_unknown_markers_are_inert() {
    let t = armed();
    submit(&t, 1, "ls -la");
    t.feed(b"\r\n\x1b[?2004h$ \x1b]133;Shelly;other;B;2\x07l");
    assert!(cmds(&t).is_empty());
    prompt(&t, 2);
    t.feed(b"l");
    let rev = t.revision();
    assert_eq!(cmds(&t), ["ls -la"]);
    t.feed(b"\x1b[?1049h");
    assert!(cmds(&t).is_empty());
    t.feed(b"\x1b[?1049l");
    assert!(t.history_suggestions(rev).is_none());
    assert!(cmds(&t).is_empty());
    t.reset_shell();
    prompt(&t, 3);
    t.feed(b"l");
    assert!(cmds(&t).is_empty());
}

#[test]
fn history_is_bounded_and_sensitive_or_executable_payloads_are_dropped() {
    for value in [
        "sudo ls",
        "git config",
        "git;pwd",
        "ls\nls",
        "git\tstatus",
        "ls .env",
        "ls ~/.ssh",
        "cat /etc/shadow",
        "cat id_rsa.key",
        "docker login",
        "kubectl get secrets",
        "ls --token foo",
        "git credential show",
        "ls \x1b[2J",
        "cat ${HOME}/test",
    ] {
        assert!(!eligible(value), "{value}");
    }
    let t = armed();
    for n in 1..=LIMIT + 2 {
        submit(&t, n as u64, &format!("ls /tmp/{n}"));
    }
    prompt(&t, 140);
    t.feed(b"l");
    let values = cmds(&t);
    assert_eq!(values.len(), LIMIT);
    assert_eq!(values.last().unwrap(), "ls /tmp/3");
    t.scroll(2);
    assert!(cmds(&t).is_empty());
}

#[test]
fn disabling_drops_existing_and_inflight_reports_then_reuses_the_same_hook() {
    let t = armed();
    submit(&t, 1, "git status");
    prompt(&t, 2);
    t.history_submit();
    t.update_history(false, false);
    report(&t, 2, "git add .");
    submit(&t, 3, "git diff");
    t.update_history(true, false);
    prompt(&t, 4);
    t.feed(b"g");
    assert!(cmds(&t).is_empty());
    submit(&t, 5, "git log");
    prompt(&t, 6);
    t.feed(b"g");
    assert_eq!(cmds(&t), ["git log"]);
}
