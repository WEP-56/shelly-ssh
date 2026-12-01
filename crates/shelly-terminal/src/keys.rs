//! xterm 键位映射，参考 WinSSH Pro keys.rs，参数不依赖 GPUI 或 CPUI。
use crate::engine::Mode;

#[derive(Clone, Copy, Debug)]
pub enum TerminalKey {
    Char(char),
    Enter,
    Backspace,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Insert,
    Delete,
    PageUp,
    PageDown,
    Function(u8),
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Modifiers {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

pub fn encode(key: TerminalKey, mods: Modifiers, mode: Mode) -> Option<Vec<u8>> {
    use TerminalKey::*;
    let modifier = 1 + u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
    let cursor = |last: char| {
        if modifier > 1 {
            format!("\x1b[1;{modifier}{last}")
        } else if mode.contains(Mode::APP_CURSOR) {
            format!("\x1bO{last}")
        } else {
            format!("\x1b[{last}")
        }
    };
    let tilde = |number: u8| {
        if modifier > 1 {
            format!("\x1b[{number};{modifier}~")
        } else {
            format!("\x1b[{number}~")
        }
    };
    let mut bytes = match key {
        Char(ch) => {
            if mods.ctrl {
                let ch = ch.to_ascii_lowercase();
                vec![match ch {
                    'a'..='z' => (ch as u8 - b'a') + 1,
                    ' ' | '@' | '2' => 0,
                    '[' | '3' => 27,
                    '\\' | '4' => 28,
                    ']' | '5' => 29,
                    '^' | '6' => 30,
                    '_' | '7' | '/' => 31,
                    '?' | '8' => 127,
                    _ => return None,
                }]
            } else if mods.alt {
                ch.to_string().into_bytes()
            } else {
                return None;
            }
        }
        Enter => vec![if mods.shift { b'\n' } else { b'\r' }],
        Backspace => vec![if mods.ctrl { 8 } else { 127 }],
        Tab => {
            if mods.shift {
                b"\x1b[Z".to_vec()
            } else {
                vec![9]
            }
        }
        Escape => vec![27],
        Left => return Some(cursor('D').into_bytes()),
        Right => return Some(cursor('C').into_bytes()),
        Up => return Some(cursor('A').into_bytes()),
        Down => return Some(cursor('B').into_bytes()),
        Home => return Some(cursor('H').into_bytes()),
        End => return Some(cursor('F').into_bytes()),
        Insert => return Some(tilde(2).into_bytes()),
        Delete => return Some(tilde(3).into_bytes()),
        PageUp => return Some(tilde(5).into_bytes()),
        PageDown => return Some(tilde(6).into_bytes()),
        Function(number) => {
            if (1..=4).contains(&number) {
                let last = (b'P' + number - 1) as char;
                return Some(
                    if modifier == 1 {
                        format!("\x1bO{last}")
                    } else {
                        format!("\x1b[1;{modifier}{last}")
                    }
                    .into_bytes(),
                );
            }
            let code = match number {
                5 => 15,
                6 => 17,
                7 => 18,
                8 => 19,
                9 => 20,
                10 => 21,
                11 => 23,
                12 => 24,
                _ => return None,
            };
            return Some(tilde(code).into_bytes());
        }
    };
    if mods.alt {
        bytes.insert(0, 27);
    }
    Some(bytes)
}
