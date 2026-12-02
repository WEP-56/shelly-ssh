//! Keyboard focus and shortcuts.

use cpui::{App, Context, Key, Offscreen, Shortcut, Style, Theme, Ui};

#[derive(Default)]
struct Form {
    name: String,
    clicks: u32,
    agree: bool,
    volume: f64,
    tab: usize,
    fruit: usize,
    dialog: bool,
    dialog_clicks: u32,
    saved: u32,
}

impl App for Form {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.shortcut_pressed(Shortcut::command('s')) {
            self.saved += 1;
        }
        ui.container(Style::column().p(20).gap(10).w(300)).children(|ui| {
            ui.text_input(&mut self.name).placeholder("名字");
            self.clicks += u32::from(ui.button("提交").clicked());
            ui.checkbox(&mut self.agree, "同意");
            ui.slider(&mut self.volume, 0.0..=10.0).step(1.0);
            ui.tabs(&mut self.tab, &[(0, "一"), (1, "二"), (2, "三")]);
            ui.select(&mut self.fruit, &[(0, "苹果"), (1, "香蕉"), (2, "橙子")]);
            let mut clicks = 0;
            if self.dialog {
                ui.open_dialog("dialog");
            }
            ui.dialog("dialog").title("对话框").children(|ui| {
                clicks += u32::from(ui.button("甲").clicked());
                clicks += u32::from(ui.button("乙").clicked());
            });
            self.dialog = ui.is_dialog_open("dialog");
            self.dialog_clicks += clicks;
        });
    }
}

struct Driver {
    r: Offscreen,
    ctx: Context,
    app: Form,
}

impl Driver {
    fn new(app: Form) -> Driver {
        let mut d = Driver {
            r: Offscreen::new(400.0, 400.0, 1.0).unwrap(),
            ctx: Context::new(Theme::light()),
            app,
        };
        d.frame();
        d.frame();
        d
    }

    fn frame(&mut self) {
        self.ctx.frame(&mut self.r, &mut self.app);
    }

    fn keys(&mut self, keys: &[Key]) {
        self.ctx.input.keys.extend_from_slice(keys);
        self.frame();
        self.frame();
    }

    fn tab(&mut self, n: usize, back: bool) {
        self.ctx.input.shift = back;
        for _ in 0..n {
            self.keys(&[Key::Tab]);
        }
        self.ctx.input.shift = false;
    }
}

#[test]
fn tab_moves_focus_in_order_and_space_activates() {
    let mut d = Driver::new(Form::default());
    // The second Tab reaches the button.
    d.tab(2, false);
    d.keys(&[Key::Space]);
    assert_eq!(d.app.clicks, 1);
    d.tab(1, false);
    d.keys(&[Key::Space]);
    assert!(d.app.agree);
    d.tab(1, true);
    d.keys(&[Key::Enter]);
    assert_eq!(d.app.clicks, 2);
    assert_eq!(d.app.name, "", "the space did not land in the input");
}

#[test]
fn tabbing_into_an_input_selects_its_text() {
    let mut d = Driver::new(Form {
        name: "旧名字".into(),
        ..Form::default()
    });
    d.tab(1, false);
    d.ctx.input.text.push('新');
    d.frame();
    assert_eq!(d.app.name, "新");
}

#[derive(Default)]
struct TabCanvas {
    button_focused: bool,
    canvas_focused: bool,
    tab_received: bool,
}

impl App for TabCanvas {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.container(Style::column().p(20).gap(10).w(300)).children(|ui| {
            let button = ui.button("Button").response();
            self.button_focused = button.focused();

            let canvas = ui.canvas(100, 100).keys(&[Key::Tab]).paint(|_| {});
            self.canvas_focused = canvas.focused();
            self.tab_received |= ui.key_pressed_on(&canvas, Key::Tab);
        });
    }
}

#[test]
fn a_focused_canvas_can_claim_tab_without_breaking_other_tab_navigation() {
    let mut app = TabCanvas::default();
    let mut target = Offscreen::new(400.0, 400.0, 1.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let press_tab = |ctx: &mut Context, app: &mut TabCanvas, target: &mut Offscreen| {
        ctx.input.keys.push(Key::Tab);
        ctx.frame(target, app);
        ctx.frame(target, app);
    };

    ctx.frame(&mut target, &mut app);
    press_tab(&mut ctx, &mut app, &mut target);
    assert!(
        app.button_focused,
        "Tab should still focus ordinary controls"
    );

    press_tab(&mut ctx, &mut app, &mut target);
    assert!(app.canvas_focused, "the next Tab should focus the canvas");

    press_tab(&mut ctx, &mut app, &mut target);
    assert!(app.tab_received, "the focused canvas should receive Tab");
    assert!(app.canvas_focused, "the canvas should retain focus");
    assert!(
        !app.button_focused,
        "Tab must not cycle away from the canvas"
    );
}

#[test]
fn arrows_adjust_the_focused_slider_tabs_and_select() {
    let mut d = Driver::new(Form::default());
    d.tab(4, false);
    d.keys(&[Key::Right, Key::Right, Key::Right]);
    assert_eq!(d.app.volume, 3.0);
    d.keys(&[Key::End]);
    assert_eq!(d.app.volume, 10.0);
    d.tab(1, false);
    d.keys(&[Key::Right, Key::Right, Key::Right]);
    assert_eq!(d.app.tab, 2, "stops at the last one");
    d.tab(1, false);
    d.keys(&[Key::Down]);
    assert_eq!(d.app.fruit, 1);
    d.keys(&[Key::Up, Key::Up]);
    assert_eq!(d.app.fruit, 0);
}

#[test]
fn dialogs_keep_focus_inside() {
    let mut d = Driver::new(Form {
        dialog: true,
        ..Form::default()
    });
    for _ in 0..5 {
        d.tab(1, false);
        d.keys(&[Key::Space]);
    }
    assert_eq!(
        (d.app.dialog_clicks, d.app.clicks, d.app.agree),
        (5, 0, false)
    );
}

#[test]
fn shortcuts_are_reported_to_the_ui() {
    let mut d = Driver::new(Form::default());
    d.ctx.input.shortcuts.push(Shortcut::command('S'));
    d.frame();
    d.frame();
    assert_eq!(d.app.saved, 1);
    d.ctx.input.shortcuts.push(Shortcut::command('s').shift());
    d.frame();
    assert_eq!(d.app.saved, 1, "with Shift held it is a different shortcut");
}
