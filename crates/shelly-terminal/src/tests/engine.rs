use super::*;
use crate::keys::{Modifiers, TerminalKey, encode};

#[test]
fn parses_split_utf8_truecolor_alternate_screen_and_terminal_queries() {
    let term = SharedTerminal::new(GridSize::new(80, 24));
    let bytes = "中".as_bytes();
    term.feed(&bytes[..1]);
    term.feed(&bytes[1..]);
    term.feed(b"\x1b[38;2;1;2;3mX");
    let view = term.snapshot();
    assert_eq!(view.cells[0].cell.c, '中');
    assert!(view.cells[0].cell.flags.contains(Flags::WIDE_CHAR));
    assert_eq!(view.cells[2].cell.fg, Color::Spec(Rgb { r: 1, g: 2, b: 3 }));
    let replies = term.feed(b"\x1b[6n");
    assert!(replies.iter().any(|bytes| bytes == b"\x1b[1;4R"));
    term.feed(b"\x1b[?1049hALT");
    assert!(term.snapshot().mode.contains(TermMode::ALT_SCREEN));
    term.feed(b"\x1b[?1049l");
    assert_eq!(term.snapshot().cells[0].cell.c, '中');
}

#[test]
fn selection_and_bracketed_paste_preserve_text_without_escape_injection() {
    let term = SharedTerminal::new(GridSize::new(20, 4));
    term.feed(b"hello world\r\n");
    term.select(0, 0, true, false, false);
    term.select(0, 4, false, false, true);
    assert_eq!(term.selected_text().as_deref(), Some("hello"));
    term.feed(b"\x1b[?2004h");
    assert_eq!(
        term.paste("a\r\nb\x1b[201~"),
        b"\x1b[200~a\nb[201~\x1b[201~"
    );
    let before = term.revision();
    assert!(!term.resize(GridSize::new(20, 4)));
    assert_eq!(before, term.revision());
    assert!(term.resize(GridSize::new(30, 8)));
    assert_eq!(term.snapshot().size.cols, 30);
}

#[test]
fn application_cursor_and_control_keys_follow_xterm_sequences() {
    assert_eq!(
        encode(TerminalKey::Up, Modifiers::default(), Mode::APP_CURSOR).unwrap(),
        b"\x1bOA"
    );
    assert_eq!(
        encode(
            TerminalKey::Char('c'),
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
            Mode::empty()
        )
        .unwrap(),
        b"\x03"
    );
    assert_eq!(
        encode(
            TerminalKey::Left,
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
            Mode::empty()
        )
        .unwrap(),
        b"\x1b[1;5D"
    );
}
