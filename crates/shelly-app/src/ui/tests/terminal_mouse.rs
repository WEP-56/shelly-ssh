use super::*;
use cpui::{App, Context, Offscreen, Ui};
use shelly_domain::{AppearanceMode, HostProfile, TerminalTone};
use shelly_terminal::{
    TerminalPane,
    engine::{GridSize, SharedTerminal},
    live::TerminalRequest,
};
use std::sync::{Arc, Mutex};

type Output = Arc<Mutex<Vec<Vec<u8>>>>;

fn terminal() -> (LiveTerminal, Output) {
    let output = Output::default();
    let sent = output.clone();
    (
        LiveTerminal::new(SharedTerminal::new(GridSize::new(80, 24)), move |request| {
            if let TerminalRequest::Input(bytes) = request {
                sent.lock().unwrap().push(bytes);
            }
            true
        }),
        output,
    )
}

fn reports(output: &Output) -> Vec<String> {
    std::mem::take(&mut *output.lock().unwrap())
        .into_iter()
        .map(|bytes| String::from_utf8(bytes).unwrap())
        .collect()
}

#[test]
fn physical_buttons_drag_and_release_only_on_their_own_pane() {
    let (mut a, a_out) = terminal();
    let (mut b, b_out) = terminal();
    let mode = Mode::MOUSE_DRAG | Mode::SGR_MOUSE;
    let mut input = Input::default();
    input.modifiers.alt = true;
    input.middle_pressed = true;
    input.middle_down = true;
    update(&mut a, &input, Some((2, 3)), true, true, mode);
    update(&mut b, &input, Some((0, 3)), false, true, mode);
    assert_eq!(reports(&a_out), ["\x1b[<9;3;4M"]);
    assert!(reports(&b_out).is_empty());
    input.middle_pressed = false;
    update(&mut a, &input, Some((79, 4)), false, true, mode);
    update(&mut b, &input, Some((2, 4)), true, true, mode);
    assert_eq!(reports(&a_out), ["\x1b[<41;80;5M"]);
    assert!(
        reports(&b_out).is_empty(),
        "must not drag into a pane which did not receive the press"
    );
    input.middle_down = false;
    input.middle_released = true;
    update(&mut a, &input, None, false, true, mode);
    update(&mut b, &input, Some((2, 4)), true, true, mode);
    assert_eq!(reports(&a_out), ["\x1b[<9;80;5m"]);
    assert!(reports(&b_out).is_empty());
    input = Input::default();
    input.secondary = true;
    input.secondary_down = true;
    update(&mut a, &input, Some((2, 3)), true, true, mode);
    assert_eq!(
        reports(&a_out),
        ["\x1b[<2;3;4M"],
        "right press must wait for real release"
    );
    input.secondary = false;
    update(&mut a, &input, Some((3, 3)), true, true, mode);
    assert_eq!(reports(&a_out), ["\x1b[<34;4;4M"]);
    input.secondary_down = false;
    input.secondary_released = true;
    update(&mut a, &input, Some((3, 3)), true, true, mode);
    assert_eq!(reports(&a_out), ["\x1b[<2;4;4m"]);
}

#[test]
fn focus_loss_modal_and_shift_release_once_but_disabled_modes_do_not_emit_old_protocol() {
    let mode = Mode::MOUSE_DRAG | Mode::SGR_MOUSE;
    for (focus_lost, shift, enabled) in [
        (true, false, true),
        (false, true, false),
        (false, false, false),
    ] {
        let (mut live, output) = terminal();
        let mut input = Input::default();
        input.pressed = true;
        input.down = true;
        update(&mut live, &input, Some((1, 1)), true, true, mode);
        reports(&output);
        input.pressed = false;
        input.focus_lost = focus_lost;
        input.shift = shift;
        update(&mut live, &input, None, false, enabled, mode);
        assert_eq!(
            reports(&output),
            [if shift {
                "\x1b[<4;2;2m"
            } else {
                "\x1b[<0;2;2m"
            }]
        );
        update(&mut live, &input, None, false, enabled, mode);
        assert!(reports(&output).is_empty());
        assert_eq!(live.mouse_buttons, [false; 3]);
    }
    let (mut live, output) = terminal();
    let mut input = Input::default();
    input.pressed = true;
    input.down = true;
    update(&mut live, &input, Some((1, 1)), true, true, mode);
    reports(&output);
    input.pressed = false;
    input.released = true;
    input.down = false;
    update(&mut live, &input, Some((1, 1)), true, true, Mode::empty());
    assert!(
        reports(&output).is_empty(),
        "a Shell after vim exits must not receive a stale mouse escape"
    );
}

#[test]
fn mouse_motion_mode_deduplicates_cells_and_handles_coalesced_clicks() {
    let (mut live, output) = terminal();
    let mode = Mode::MOUSE_MOTION | Mode::SGR_MOUSE;
    let mut input = Input::default();
    update(&mut live, &input, Some((1, 1)), true, true, mode);
    assert_eq!(reports(&output), ["\x1b[<35;2;2M"]);
    update(&mut live, &input, Some((1, 1)), true, true, mode);
    assert!(reports(&output).is_empty());
    input.middle_pressed = true;
    input.middle_released = true;
    update(&mut live, &input, Some((1, 1)), true, true, mode);
    assert_eq!(reports(&output), ["\x1b[<1;2;2M", "\x1b[<1;2;2m"]);
    input.middle_released = false;
    input.middle_down = true;
    update(&mut live, &input, Some((1, 1)), true, true, mode);
    reports(&output);
    input.middle_released = true;
    update(&mut live, &input, Some((1, 1)), true, true, mode);
    assert_eq!(reports(&output), ["\x1b[<1;2;2m", "\x1b[<1;2;2M"]);
    assert!(live.mouse_buttons[1]);
    input = Input::default();
    // The release edge can have happened while another tab was being rendered.
    update(&mut live, &input, Some((1, 1)), true, true, mode);
    assert_eq!(reports(&output), ["\x1b[<1;2;2m"]);
    assert!(!live.mouse_buttons[1]);
}

struct TerminalCanvas {
    pane: TerminalPane,
    modal: bool,
}
impl App for TerminalCanvas {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if self.modal {
            ui.open_dialog(crate::ui::modals::DIALOG_PREFERENCES);
        }
        let mut actions = crate::ui::terminal_stage::TerminalActions::default();
        crate::ui::live_terminal::render(
            ui,
            101,
            &mut self.pane,
            crate::theme::terminal_palette(AppearanceMode::Paper, TerminalTone::Ink),
            13,
            true,
            &mut actions,
        );
        ui.dialog(crate::ui::modals::DIALOG_PREFERENCES)
            .title("Test")
            .children(|ui| {
                ui.text("Modal");
            });
    }
}

#[test]
fn real_canvas_routes_middle_alt_and_wheel_then_gates_shift_and_dialogs() {
    let (live, output) = terminal();
    live.engine.feed(b"\x1b[?1003h\x1b[?1006h");
    let mut pane = TerminalPane::new_initial(&HostProfile::default(), false);
    pane.live = Some(live);
    let mut app = TerminalCanvas { pane, modal: false };
    let mut ctx = Context::new(crate::theme::paper_theme(true));
    let mut target = Offscreen::new(500., 300., 1.).unwrap();
    ctx.frame(&mut target, &mut app);
    ctx.frame(&mut target, &mut app);
    ctx.input.pointer = Some((70., 70.));
    ctx.input.middle_pressed = true;
    ctx.input.middle_down = true;
    ctx.input.modifiers.alt = true;
    ctx.frame(&mut target, &mut app);
    let pressed = reports(&output);
    assert_eq!(pressed.len(), 1);
    assert!(pressed[0].starts_with("\x1b[<9;"));
    ctx.input.pointer = Some((90., 70.));
    assert!(ctx.pointer_tracked());
    ctx.frame(&mut target, &mut app);
    let moved = reports(&output);
    assert_eq!(moved.len(), 1);
    assert!(moved[0].starts_with("\x1b[<41;"));
    ctx.input.middle_down = false;
    ctx.input.middle_released = true;
    ctx.frame(&mut target, &mut app);
    assert!(reports(&output)[0].ends_with('m'));
    ctx.input.scroll = -28.;
    ctx.frame(&mut target, &mut app);
    assert!(reports(&output)[0].starts_with("\x1b[<72;"));
    ctx.input.shift = true;
    ctx.input.middle_pressed = true;
    ctx.input.middle_down = true;
    ctx.frame(&mut target, &mut app);
    assert!(reports(&output).is_empty());
    ctx.input.shift = false;
    ctx.input.middle_pressed = true;
    ctx.frame(&mut target, &mut app);
    reports(&output);
    app.modal = true;
    ctx.frame(&mut target, &mut app);
    assert!(
        reports(&output)[0].ends_with('m'),
        "opening a modal releases a held remote button"
    );
    ctx.input.middle_pressed = true;
    ctx.input.scroll = -28.;
    ctx.frame(&mut target, &mut app);
    assert!(reports(&output).is_empty());
}
