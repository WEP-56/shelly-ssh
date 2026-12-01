use crate::{engine::Mode, keys::Modifiers};
#[derive(Clone, Copy)]
pub enum MouseEvent {
    Press(u8),
    Release(u8),
    /// Held button (left = 0, middle = 1, right = 2), or unpressed movement.
    Motion(Option<u8>),
    Wheel(bool),
}
pub fn encode(
    event: MouseEvent,
    col: usize,
    row: usize,
    mods: Modifiers,
    mode: Mode,
) -> Option<Vec<u8>> {
    if !mode.intersects(Mode::MOUSE_MODE) {
        return None;
    }
    let (mut code, release) = match event {
        MouseEvent::Press(button) if button < 3 => (button, false),
        MouseEvent::Release(button) if button < 3 => (button, true),
        MouseEvent::Motion(button) if button.is_none_or(|button| button < 3) => {
            if !(mode.contains(Mode::MOUSE_MOTION)
                || button.is_some() && mode.contains(Mode::MOUSE_DRAG))
            {
                return None;
            }
            (32 + button.unwrap_or(3), false)
        }
        MouseEvent::Wheel(up) => (if up { 64 } else { 65 }, false),
        _ => return None,
    };
    code += u8::from(mods.shift) * 4 + u8::from(mods.alt) * 8 + u8::from(mods.ctrl) * 16;
    let x = col + 1;
    let y = row + 1;
    if mode.contains(Mode::SGR_MOUSE) {
        return Some(
            format!("\x1b[<{code};{x};{y}{}", if release { 'm' } else { 'M' }).into_bytes(),
        );
    }
    if release {
        code = (code & !3) | 3;
    }
    let mut bytes = b"\x1b[M".to_vec();
    bytes.push(code + 32);
    if mode.contains(Mode::UTF8_MOUSE) {
        if x > 2015 || y > 2015 {
            return None;
        }
        for coordinate in [x, y] {
            let mut b = [0; 4];
            bytes.extend_from_slice(
                char::from_u32(coordinate as u32 + 32)?
                    .encode_utf8(&mut b)
                    .as_bytes(),
            );
        }
    } else {
        if x > 223 || y > 223 {
            return None;
        }
        bytes.extend_from_slice(&[x as u8 + 32, y as u8 + 32]);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mods() -> Modifiers {
        Modifiers {
            ctrl: false,
            alt: false,
            shift: false,
        }
    }
    #[test]
    fn sgr_legacy_wheel_and_motion_respect_terminal_modes() {
        let mode = Mode::MOUSE_REPORT_CLICK | Mode::SGR_MOUSE;
        assert_eq!(
            encode(MouseEvent::Press(0), 9, 4, mods(), mode).unwrap(),
            b"\x1b[<0;10;5M"
        );
        assert_eq!(
            encode(MouseEvent::Release(0), 9, 4, mods(), mode).unwrap(),
            b"\x1b[<0;10;5m"
        );
        assert!(encode(MouseEvent::Motion(Some(0)), 9, 4, mods(), mode).is_none());
        assert_eq!(
            encode(
                MouseEvent::Wheel(true),
                0,
                0,
                mods(),
                Mode::MOUSE_REPORT_CLICK
            )
            .unwrap(),
            vec![27, b'[', b'M', 96, 33, 33]
        );
        assert!(
            encode(
                MouseEvent::Press(0),
                223,
                0,
                mods(),
                Mode::MOUSE_REPORT_CLICK
            )
            .is_none()
        );
        assert!(
            encode(
                MouseEvent::Press(0),
                300,
                0,
                mods(),
                Mode::MOUSE_REPORT_CLICK | Mode::UTF8_MOUSE
            )
            .is_some()
        );
        assert_eq!(
            encode(
                MouseEvent::Motion(None),
                0,
                0,
                mods(),
                Mode::MOUSE_MOTION | Mode::SGR_MOUSE
            )
            .unwrap(),
            b"\x1b[<35;1;1M"
        );
    }

    #[test]
    fn middle_and_right_drag_preserve_buttons_and_modifiers() {
        let modifiers = Modifiers {
            ctrl: true,
            alt: true,
            shift: false,
        };
        let mode = Mode::MOUSE_DRAG | Mode::SGR_MOUSE;
        for button in 0..3 {
            assert_eq!(
                encode(MouseEvent::Press(button), 2, 3, modifiers, mode).unwrap(),
                format!("\x1b[<{};3;4M", button + 24).as_bytes()
            );
            assert_eq!(
                encode(MouseEvent::Motion(Some(button)), 2, 3, modifiers, mode).unwrap(),
                format!("\x1b[<{};3;4M", button + 56).as_bytes()
            );
            assert_eq!(
                encode(MouseEvent::Release(button), 2, 3, modifiers, mode).unwrap(),
                format!("\x1b[<{};3;4m", button + 24).as_bytes()
            );
            let legacy = encode(
                MouseEvent::Release(button),
                2,
                3,
                modifiers,
                Mode::MOUSE_DRAG,
            )
            .unwrap();
            assert_eq!(legacy, [27, b'[', b'M', 59, 35, 36]);
        }
        assert!(encode(MouseEvent::Motion(None), 0, 0, modifiers, mode).is_none());
        assert!(encode(MouseEvent::Press(9), 0, 0, modifiers, mode).is_none());
        assert!(encode(MouseEvent::Motion(Some(9)), 0, 0, modifiers, mode).is_none());
    }
}
