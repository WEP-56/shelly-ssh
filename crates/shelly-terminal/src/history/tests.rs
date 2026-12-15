use super::{CommandHistory, STANDARD, SharedTerminal};
use crate::engine::GridSize;
use base64::Engine as _;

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
    let cmd = STANDARD.encode(format!("{id:5}  {cmd}\n"));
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
        .map_or_else(Vec::new, |m| m.commands.to_vec())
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
    t.inner
        .lock()
        .unwrap()
        .history
        .as_ref()
        .unwrap()
        .commands
        .clear();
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
fn history_import_and_fresh_commands_follow_the_vault_across_tabs() {
    let shelf = CommandHistory::default();
    let first = armed();
    first.share_history(&shelf);
    let mut batch = String::new();
    for n in 0..210 {
        batch.push_str(&format!("{n:5}  {TAG}:pnpm custom --mode={n}\n"));
    }
    batch.push_str(&format!(
        "  211  {TAG}:echo 'multi\nline'\n  212  {TAG}:pnpm test | grep '测试'\n"
    ));
    let data = format!("\x1b]133;Shelly;{TAG};I;{}\x07", STANDARD.encode(batch));
    for fragment in data.as_bytes().chunks(7) {
        first.feed(fragment);
    }
    assert_eq!(first.take_history_import(), Some(Ok(211)));
    assert!(shelf.matching("echo").1.is_empty());
    submit(&first, 213, "pnpm build && ./my-app");
    let other = SharedTerminal::new(GridSize::new(90, 8));
    for _ in 0..2 {
        other.reset_shell();
        other.share_history(&shelf);
        other.feed(b"\r\n\x1b[?2004huser@host:~$ ");
        other.history_begin_edit();
        other.feed(b"p");
        let seen = other.history_suggestions(other.revision()).unwrap();
        assert_eq!(seen.commands.len(), 212);
        assert_eq!(
            other.history_fill(other.revision(), &seen, 0).unwrap(),
            b"npm build && ./my-app"
        );
        other.feed("npm test | grep '测".as_bytes());
        assert_eq!(cmds(&other), ["pnpm test | grep '测试'"]);
        assert!(other.history_fill(other.revision(), &seen, 0).is_none());
    }
    other.feed(b"\r\n\x1b[?2004lPassword: ");
    other.history_begin_edit();
    other.feed(b"p");
    assert!(cmds(&other).is_empty());
    first.update_history(false, false);
    shelf.clear();
    first.feed(data.as_bytes());
    assert!(shelf.is_empty());
    shelf.restore(None);
    first.update_history(true, false);
    assert!(first.history_hook(TAG).is_none());
    submit(&first, 214, "pnpm build");
    assert!(shelf.is_empty());
}

#[test]
fn disabling_pauses_collection_without_losing_saved_commands() {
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
    assert_eq!(cmds(&t), ["git status"]);
    submit(&t, 5, "git log");
    prompt(&t, 6);
    t.feed(b"g");
    assert_eq!(cmds(&t), ["git log", "git status"]);
}

/// Exercises the exact one-line command with a real shell, never user data.
#[cfg(target_os = "linux")]
#[test]
fn real_interactive_bash_import_and_subsequent_reports() {
    let shelf = CommandHistory::default();
    let t = armed();
    t.share_history(&shelf);
    let hook = t.history_hook(TAG).unwrap();
    let script = r#"
import os, pty, sys, select, time, base64, tempfile, signal
with tempfile.TemporaryDirectory() as home:
    f = home + '/history'
    open(f, 'w').write("custom_cli --arg='old command'\nrg 数据 | sort\n")
    pid, fd = pty.fork()
    if not pid:
        os.execve('/bin/bash', ['bash','--noprofile','--norc','-i'],
            dict(HOME=home, PATH='/usr/bin:/bin', TERM='xterm-256color', HISTFILE=f, LANG='C.UTF-8',
              HISTCONTROL='ignoreboth', HISTIGNORE='echo hidden', PS1='qa@host:~$ '))
    def read_until(marker):
        data = b''
        stop = time.monotonic() + 5
        while marker not in data:
            assert time.monotonic() < stop, data[-240:]
            if select.select([fd],[],[],0.1)[0]:
                data += os.read(fd,16384)
        print(base64.b64encode(data).decode('ascii'))
    try:
        read_until(b'qa@host:~$ ')
        os.write(fd, b'\x1b[200~' + sys.argv[1].encode() + b'\x1b[201~\r')
        read_until(b';B;3\x07')
        os.write(fd, "echo '中文入库' | cat\r".encode())
        read_until(b';B;4\x07')
        os.write(fd, b'echo hidden\r')
        read_until(b';B;4\x07')
        os.write(fd, b"read -s -p 'Password: ' pw\r")
        read_until(b'\x07Password: ')
        os.write(fd, b'not-a-command\r')
        read_until(b';B;5\x07')
    finally:
        os.kill(pid,signal.SIGKILL)
        os.waitpid(pid,0)
"#;
    let out = std::process::Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(hook)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for (i, line) in std::str::from_utf8(&out.stdout)
        .unwrap()
        .lines()
        .enumerate()
    {
        if i >= 2 {
            t.history_submit();
        }
        let output = STANDARD.decode(line).unwrap();
        for chunk in output.chunks(23) {
            t.feed(chunk);
        }
        if i == 1 {
            assert_eq!(t.take_history_import(), Some(Ok(2)));
        }
    }
    assert_eq!(
        shelf.snapshot(),
        [
            "read -s -p 'Password: ' pw",
            "echo '中文入库' | cat",
            "rg 数据 | sort",
            "custom_cli --arg='old command'"
        ]
    );
    t.feed(b"e");
    assert_eq!(cmds(&t), ["echo '中文入库' | cat"]);
}

#[test]
fn explicit_search_spans_hosts_and_revalidates_the_original_prompt() {
    let t = armed();
    let shelf = CommandHistory::default();
    t.share_history(&shelf);
    shelf.import(vec![
        "git log --oneline".into(),
        "echo 'PaTh 数据'".into(),
        "数据脚本".into(),
    ]);
    prompt(&t, 8);
    let rev = t.revision();
    assert!(t.history_suggestions(rev).is_none());
    let all = t.history_lookup(rev, Some("")).unwrap();
    assert_eq!(all.commands.len(), 3);
    assert_eq!(
        t.history_fill(rev, &all, 0).unwrap(),
        "\x1b[200~数据脚本\x1b[201~".as_bytes()
    );
    t.feed("数据".as_bytes());
    let rev = t.revision();
    let result = t.history_lookup(rev, Some("PATH")).unwrap();
    assert_eq!(result.commands.as_slice(), ["echo 'PaTh 数据'"]);
    let wire = t.history_fill(rev, &result, 0).unwrap();
    assert_eq!(wire, "\x15\x1b[200~echo 'PaTh 数据'\x1b[201~".as_bytes());
    assert!(!wire.contains(&b'\r') && !wire.contains(&b'\n'));
    #[cfg(target_os = "linux")]
    {
        // Query Readline's current edit buffer without pressing Return.
        let script = r#"
import os, pty, sys, select, time, tempfile, signal
with tempfile.TemporaryDirectory() as home:
    pid, fd = pty.fork()
    if not pid:
        os.execve('/bin/bash', ['bash','--noprofile','--norc','-i'],
            dict(HOME=home, PATH='/usr/bin:/bin', TERM='xterm-256color', LANG='C.UTF-8', PS1='qa@host:~$ '))
    def read_until(marker):
        data = b''
        stop = time.monotonic() + 5
        while marker not in data:
            assert time.monotonic() < stop, data[-240:]
            if select.select([fd],[],[],0.1)[0]:
                data += os.read(fd,16384)
        return data
    try:
        read_until(b'qa@host:~$ ')
        os.write(fd, b"""bind -x '"\\C-x\\C-v": printf "\\nLINE:%s/END\\n" "$READLINE_LINE"'\r""")
        read_until(b'qa@host:~$ ')
        os.write(fd, "数据".encode())
        read_until("数据".encode())
        os.write(fd, sys.argv[1].encode())
        os.write(fd,b"\x18\x16")
        data=read_until(b'/END')
        assert ("LINE:echo 'PaTh 数据'/END".encode() in data), data[-240:]
        assert b'qa@host:~$ ' not in data.split(b'LINE:')[0]
    finally:
        os.kill(pid,signal.SIGKILL)
        os.waitpid(pid,0)
"#;
        let out = std::process::Command::new("python3")
            .arg("-c")
            .arg(script)
            .arg(std::str::from_utf8(&wire).unwrap())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        t.history_lookup(rev, Some("unmatched"))
            .unwrap()
            .commands
            .is_empty()
    );
    assert_eq!(cmds(&t), ["数据脚本"]);
    shelf.record("ls -lh".to_owned());
    assert!(t.history_fill(rev, &result, 0).is_none());
    let result = t.history_lookup(rev, Some("path")).unwrap();
    t.feed(b"\r\n\x1b[?2004lPassword: ");
    assert!(t.history_fill(rev, &result, 0).is_none());
    assert!(t.history_lookup(t.revision(), Some("path")).is_none());
}
