use super::*;
use cpui::{Key, KeyCode};
use shelly_terminal::{
    engine::{GridSize, SharedTerminal},
    live::{LiveTerminal, TerminalRequest},
};
use std::sync::Mutex;

const TAG: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn real_canvas_history_fill_is_local_and_never_submits_a_command() {
    for bottom in [false, true] {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let sink = sent.clone();
        let mut target = Offscreen::new(1080., 680., 1.).unwrap();
        let mut ctx = Context::new(if bottom {
            obsidian_theme(true)
        } else {
            paper_theme(true)
        });
        let mut app = ShellyApp::new_for_test();
        app.prefs.history_enabled = true;
        app.prefs.terminal_tone = shelly_domain::TerminalTone::Paper;
        app.prefs.sidebar_open = false;
        let term = SharedTerminal::new(GridSize::new(80, 24));
        app.sessions[0].primary.live = Some(LiveTerminal::new(term.clone(), move |request| {
            if let TerminalRequest::Input(bytes) = request {
                sink.lock().unwrap().push(bytes);
            }
            true
        }));
        let start = Instant::now();
        let shared = app.vault.command_history();
        let mut step = 0;
        let mut frame = |ctx: &mut Context| {
            step += 1;
            ctx.input.time = Some(start + Duration::from_millis(step * 50));
            ctx.frame(&mut target, &mut app);
            if step == 13
                && let Some(dir) = std::env::var_os("SHELLY_HISTORY_PREVIEW")
            {
                let suffix = if bottom { "up" } else { "down" };
                save_snapshot_png(
                    target.snapshot(),
                    &std::path::Path::new(&dir).join(format!("history-{suffix}-{step}.png")),
                );
            }
        };
        frame(&mut ctx);
        frame(&mut ctx);
        ctx.input.pointer = Some((350., 120.));
        ctx.input.pressed = true;
        ctx.input.down = true;
        frame(&mut ctx);
        ctx.input.released = true;
        ctx.input.down = false;
        frame(&mut ctx);
        term.history_hook(TAG).unwrap();
        let commands = [
            "git log -1",
            "git branch --show-current",
            "git diff --stat",
            "git log --oneline -8",
            "git status",
        ];
        for (i, cmd) in commands.iter().enumerate() {
            term.feed(format!("\r\n\x1b[?2004h$ \x1b]133;Shelly;{TAG};B;{i}\x07{cmd}").as_bytes());
            ctx.input.shortcuts.push(Shortcut {
                key: KeyCode::Named(Key::Enter),
                mods: Default::default(),
            });
            frame(&mut ctx);
            shared.record(cmd.to_string());
        }
        sent.lock().unwrap().clear();
        let row = if bottom { term.snapshot().size.rows } else { 3 };
        term.feed(
            format!(
                "\x1b[2J\x1b[{row};1H\x1b[?2004huser@dev:~/project$ \x1b]133;Shelly;{TAG};B;6\x07g"
            )
            .as_bytes(),
        );
        for _ in 0..4 {
            frame(&mut ctx);
        }
        assert_eq!(
            term.history_suggestions(term.revision())
                .unwrap()
                .commands
                .len(),
            5
        );
        let mut press = |key| {
            ctx.input.keys.push(key);
            ctx.input.shortcuts.push(Shortcut {
                key: KeyCode::Named(key),
                mods: Default::default(),
            });
            frame(&mut ctx);
        };
        press(Key::Down);
        press(Key::Tab);
        assert!(sent.lock().unwrap().is_empty());
        press(Key::Tab);
        assert_eq!(*sent.lock().unwrap(), vec![b"it log --oneline -8".to_vec()]);
        term.feed(format!("\r\n\x1b[?2004h$ \x1b]133;Shelly;{TAG};B;7\x07g").as_bytes());
        press(Key::Escape);
        press(Key::Tab);
        assert_eq!(sent.lock().unwrap().last().unwrap(), b"\t");
        assert_eq!(sent.lock().unwrap().len(), 2);

        term.feed(
            format!(
                "\x1b[2J\x1b[{row};1H\x1b[?2004huser@dev:~/project$ \x1b]133;Shelly;{TAG};B;8\x07g"
            )
            .as_bytes(),
        );
        for _ in 0..4 {
            frame(&mut ctx);
        }
        ctx.input.pointer = Some((255., if bottom { 520. } else { 160. }));
        ctx.input.pressed = true;
        ctx.input.down = true;
        frame(&mut ctx);
        ctx.input.released = true;
        ctx.input.down = false;
        frame(&mut ctx);
        assert_eq!(sent.lock().unwrap().last().unwrap(), b"it status");
        assert_eq!(sent.lock().unwrap().len(), 3);

        // The header accepts IME input locally, including composition confirmation.
        // The search term is not a prefix of the replacement.
        shared.record("rg '数据' | sort".to_owned());
        let new_prompt = |id| {
            term.feed(format!("\x1b[2J\x1b[{row};1H\x1b[?2004huser@dev:~/project$ \x1b]133;Shelly;{TAG};B;{id}\x07g").as_bytes());
        };
        let mut press = |ctx: &mut Context, key: Option<Key>| {
            if let Some(key) = key {
                ctx.input.keys.push(key);
                ctx.input.shortcuts.push(Shortcut {
                    key: KeyCode::Named(key),
                    mods: Default::default(),
                });
            }
            frame(ctx);
        };
        new_prompt(9);
        // First frame updates the live snapshot; second frame paints the new picker.
        press(&mut ctx, None);
        press(&mut ctx, Some(Key::Tab));
        ctx.input.preedit = "shu ju".to_owned();
        press(&mut ctx, Some(Key::Enter));
        ctx.input.preedit.clear();
        ctx.input.text = "数据".to_owned();
        press(&mut ctx, Some(Key::Enter));
        assert_eq!(sent.lock().unwrap().len(), 3);
        press(&mut ctx, Some(Key::Enter));
        assert_eq!(
            sent.lock().unwrap().last().unwrap(),
            "\x15\x1b[200~rg '数据' | sort\x1b[201~".as_bytes()
        );

        new_prompt(10);
        press(&mut ctx, None);
        press(&mut ctx, Some(Key::Tab));
        ctx.input.text = "no-hit".to_owned();
        press(&mut ctx, Some(Key::Enter));
        press(&mut ctx, Some(Key::Enter));
        press(&mut ctx, Some(Key::Escape));
        assert_eq!(sent.lock().unwrap().len(), 4);
        press(&mut ctx, Some(Key::Tab));
        assert_eq!(sent.lock().unwrap().last().unwrap(), b"\t");
    }
}
