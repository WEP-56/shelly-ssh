use super::*;
use cpui::{App, Context, Offscreen};
use shelly_domain::{AppearanceMode, TerminalTone};

struct DrawerApp {
    session: SessionTab,
    height: f32,
    collapsed: bool,
    split_primary_width: f32,
    modal: bool,
}
impl App for DrawerApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if self.modal {
            ui.open_dialog(crate::ui::modals::DIALOG_PREFERENCES);
        }
        let host = self.session.host.clone();
        ui.column().fill().children(|ui| {
            ui.spacer();
            let actions = render_bottom_terminal_drawer(
                ui,
                &mut self.height,
                &mut self.collapsed,
                Some(&mut self.session),
                Some(&host),
                crate::theme::terminal_palette(AppearanceMode::Paper, TerminalTone::Ink),
                13,
                &mut self.split_primary_width,
            );
            if actions.toggle_split {
                self.session.toggle_split(&host);
            }
        });
        ui.dialog(crate::ui::modals::DIALOG_PREFERENCES)
            .title("Modal")
            .children(|ui| {
                ui.text("Test");
            });
    }
}

struct Driver {
    app: DrawerApp,
    ctx: Context,
    target: Offscreen,
}
impl Driver {
    fn new(scale: f32) -> Self {
        let mut driver = Self {
            app: DrawerApp {
                session: SessionTab::new(&HostProfile::default(), 1),
                height: 190.,
                collapsed: false,
                split_primary_width: 360.0,
                modal: false,
            },
            ctx: Context::new(crate::theme::paper_theme(true)),
            target: Offscreen::new(900., 600., scale).unwrap(),
        };
        driver.frame();
        driver.frame();
        driver
    }
    fn frame(&mut self) -> CursorIcon {
        self.ctx.frame(&mut self.target, &mut self.app).cursor
    }
    fn header_y(&self) -> f32 {
        600. - if self.app.collapsed {
            28.
        } else {
            self.app.height
        } + 14.
    }
    fn press(&mut self, x: f32, y: f32) {
        self.ctx.input.pointer = Some((x, y));
        self.ctx.input.pressed = true;
        self.ctx.input.down = true;
        self.frame();
    }
    fn release(&mut self) {
        self.ctx.input.down = false;
        self.ctx.input.released = true;
        self.frame();
        self.frame();
    }
    fn click_toolbar(&mut self, from_right: usize) {
        // 8px right padding, 22px buttons, 2px gaps. Small hand movement
        // must stay a button click, without moving the drawer under the pointer.
        let (x, y) = (900. - 8. - 11. - 24. * from_right as f32, self.header_y());
        self.ctx.input.pointer = Some((x, y));
        assert_eq!(self.frame(), CursorIcon::Pointer);
        assert!(!self.ctx.pointer_grabbed());
        let height = self.app.height;
        self.press(x, y);
        self.ctx.input.pointer = Some((x, y + 4.));
        self.frame();
        assert_eq!(self.app.height, height, "toolbar press must never resize");
        self.release();
    }
}

#[test]
fn drawer_buttons_click_without_resizing_and_clear_only_the_active_pane() {
    for scale in [1., 1.5] {
        let mut d = Driver::new(scale);
        d.click_toolbar(3);
        assert!(d.app.session.split_mode);
        assert_eq!(d.app.session.active_pane, PaneSlot::Secondary);
        assert!(!d.app.session.secondary.as_ref().unwrap().entries.is_empty());
        d.click_toolbar(2);
        assert!(d.app.session.secondary.as_ref().unwrap().entries.is_empty());
        assert!(!d.app.session.primary.entries.is_empty());
        d.click_toolbar(1);
        assert_eq!(d.app.height, 350.);
        d.click_toolbar(1);
        assert_eq!(d.app.height, 190.);
        d.click_toolbar(0);
        assert!(d.app.collapsed);
        d.click_toolbar(0);
        assert!(!d.app.collapsed);
        d.click_toolbar(3);
        assert!(!d.app.session.split_mode);
    }
}

#[test]
fn drawer_handle_tracks_outside_header_and_stops_on_release_focus_loss_and_modal() {
    let mut d = Driver::new(1.);
    let y = d.header_y();
    d.ctx.input.pointer = Some((500., y));
    assert_eq!(d.frame(), CursorIcon::ResizeVertical);
    assert!(d.ctx.pointer_grabbed());
    d.press(500., y);
    d.ctx.input.pointer = Some((500., y - 80.));
    d.frame();
    assert_eq!(d.app.height, 270.);
    d.release();
    d.ctx.input.pointer = Some((500., y - 130.));
    d.frame();
    assert_eq!(d.app.height, 270.);
    d.press(500., d.header_y());
    d.ctx.input.focus_lost = true;
    d.ctx.input.down = false;
    d.ctx.input.cancel = true;
    d.ctx.input.pointer = Some((500., 50.));
    d.frame();
    assert_eq!(d.app.height, 270.);
    d.release();
    d.press(500., d.header_y());
    d.app.modal = true;
    d.ctx.input.pointer = Some((500., 50.));
    d.frame();
    assert_eq!(d.app.height, 270.);
    d.release();
    d.press(809., d.header_y());
    d.release();
    assert!(!d.app.session.split_mode, "modal blocks toolbar clicks");
    d.app.modal = false;
    d.ctx.input.keys.push(Key::Escape);
    d.frame();
    d.frame();
    d.click_toolbar(3);
    assert!(d.app.session.split_mode);
    d.click_toolbar(0);
    assert!(d.app.collapsed);
    let y = d.header_y();
    d.press(500., y);
    d.ctx.input.pointer = Some((500., y - 30.));
    d.frame();
    assert!(!d.app.collapsed);
    assert_eq!(d.app.height, 300.);
    d.ctx.input.pointer = Some((500., -1000.));
    d.frame();
    assert_eq!(d.app.height, 420.);
    d.ctx.input.pointer = Some((500., 1000.));
    d.frame();
    assert_eq!(d.app.height, 110.);
    d.release();
}

#[test]
fn split_terminal_divider_resizes_the_primary_pane() {
    let mut d = Driver::new(1.0);
    let host = d.app.session.host.clone();
    d.app.session.toggle_split(&host);
    d.frame();
    d.frame();
    let divider_x = 362.0;
    let terminal_y = 520.0;
    d.ctx.input.pointer = Some((divider_x, terminal_y));
    assert_eq!(d.frame(), CursorIcon::ResizeHorizontal);
    assert!(d.ctx.pointer_grabbed());

    d.press(divider_x, terminal_y);
    d.ctx.input.pointer = Some((divider_x + 56.0, terminal_y));
    d.frame();
    assert!(d.app.split_primary_width > 400.0);

    d.release();
    let resized = d.app.split_primary_width;
    d.ctx.input.pointer = Some((divider_x - 100.0, terminal_y));
    d.frame();
    assert_eq!(d.app.split_primary_width, resized);
}
