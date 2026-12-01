//! Opt-in pointer tracking follows the current hit target without waking covered canvases.
use cpui::{App, Context, Offscreen, Theme, Ui};

struct Canvas {
    tracking: bool,
    covered: bool,
}
impl App for Canvas {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.stack().fill().children(|ui| {
            let canvas = ui.canvas(200, 100).paint(|_| {});
            if self.tracking {
                ui.track_pointer(&canvas);
            }
            if self.covered {
                ui.canvas(200, 100).paint(|_| {});
            }
        });
    }
}

#[test]
fn motion_tracking_is_opt_in_and_respects_the_topmost_widget() {
    let mut target = Offscreen::new(300., 200., 1.).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut app = Canvas {
        tracking: true,
        covered: false,
    };
    ctx.frame(&mut target, &mut app);
    ctx.input.pointer = Some((20., 20.));
    ctx.frame(&mut target, &mut app);
    ctx.input.pointer = Some((30., 20.));
    assert!(!ctx.hover_changed());
    assert!(
        ctx.pointer_tracked(),
        "same-widget motion still needs a frame"
    );
    ctx.frame(&mut target, &mut app);
    app.covered = true;
    ctx.frame(&mut target, &mut app);
    assert!(
        !ctx.pointer_tracked(),
        "an overlay must not wake the canvas beneath it"
    );
    app.covered = false;
    app.tracking = false;
    ctx.frame(&mut target, &mut app);
    assert!(!ctx.pointer_tracked());
}
