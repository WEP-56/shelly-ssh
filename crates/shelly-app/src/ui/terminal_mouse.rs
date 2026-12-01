//! Route each physical button to the PTY that received its press. Focus loss,
//! dialogs and Shift selection must never leave a remote TUI believing it is held.
use cpui::Input;
use shelly_terminal::{
    engine::Mode,
    keys::Modifiers,
    live::LiveTerminal,
    mouse::{MouseEvent, encode},
};

pub(super) fn update(
    live: &mut LiveTerminal,
    input: &Input,
    position: Option<(usize, usize)>,
    hovered: bool,
    enabled: bool,
    mode: Mode,
) {
    let mode = mode & (Mode::MOUSE_MODE | Mode::SGR_MOUSE | Mode::UTF8_MOUSE);
    let mods = Modifiers {
        ctrl: input.modifiers.ctrl,
        alt: input.modifiers.alt,
        shift: input.shift,
    };
    let enabled = enabled && mode.intersects(Mode::MOUSE_MODE);
    if live.mouse_mode != mode {
        // A program disabling reporting no longer understands the old protocol.
        live.mouse_buttons = [false; 3];
        live.last_mouse = None;
    }
    if !enabled || input.focus_lost || input.cancel {
        if let Some((col, row)) = live.mouse_position {
            for button in 0..3 {
                if live.mouse_buttons[button] {
                    if let Some(bytes) =
                        encode(MouseEvent::Release(button as u8), col, row, mods, mode)
                    {
                        live.mouse_input(bytes);
                    }
                }
            }
        }
        live.mouse_buttons = [false; 3];
        live.last_mouse = None;
    }
    live.mouse_mode = mode;
    if !enabled || input.focus_lost || input.cancel {
        return;
    }
    // Outside the native window, release at the last known cell of this terminal.
    let Some((col, row)) = position.or(live.mouse_position) else {
        return;
    };
    let pressed = [
        input.pressed,
        input.middle_pressed,
        input.secondary && !input.touch,
    ];
    let released = [
        input.released,
        input.middle_released,
        input.secondary_released,
    ];
    let held = [input.down, input.middle_down, input.secondary_down];
    let mut sent_button = false;
    for button in 0..3 {
        // Like CPUI's primary click handling, preserve the final held state if
        // release and press were coalesced into one frame.
        let release_first = pressed[button] && released[button] && held[button];
        let events = if release_first {
            [
                MouseEvent::Release(button as u8),
                MouseEvent::Press(button as u8),
            ]
        } else {
            [
                MouseEvent::Press(button as u8),
                MouseEvent::Release(button as u8),
            ]
        };
        for event in events {
            let send = match event {
                MouseEvent::Press(_) => hovered && pressed[button] && !live.mouse_buttons[button],
                MouseEvent::Release(_) => {
                    (released[button] || !held[button]) && live.mouse_buttons[button]
                }
                _ => unreachable!(),
            };
            if send {
                if let Some(bytes) = encode(event, col, row, mods, mode) {
                    let accepted = live.mouse_input(bytes);
                    live.mouse_buttons[button] = matches!(event, MouseEvent::Press(_)) && accepted;
                    sent_button = true;
                }
            }
        }
    }
    // Touch long-press is a completed secondary click, with no physical release.
    if hovered && input.secondary && input.touch {
        for event in [MouseEvent::Press(2), MouseEvent::Release(2)] {
            if let Some(bytes) = encode(event, col, row, mods, mode) {
                live.mouse_input(bytes);
            }
        }
        sent_button = true;
    }
    let button = live
        .mouse_buttons
        .iter()
        .position(|&held| held)
        .map(|b| b as u8);
    let tracked = hovered || button.is_some();
    if tracked && !sent_button && position.is_some() && live.last_mouse != Some((col, row)) {
        if let Some(bytes) = encode(MouseEvent::Motion(button), col, row, mods, mode) {
            live.mouse_input(bytes);
        }
    }
    if tracked || sent_button {
        live.mouse_position = Some((col, row));
    }
    live.last_mouse = tracked.then_some((col, row));
}

#[cfg(test)]
#[path = "tests/terminal_mouse.rs"]
mod tests;
