use shelly_domain::WindowGeometry;
use winit::{dpi::PhysicalPosition, window::Window};

pub fn restore(window: &Window, saved: &WindowGeometry) {
    if let (Some(x), Some(y)) = (saved.x, saved.y) {
        let visible = window.available_monitors().any(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            // Keep the caption visible even after disconnecting a monitor or changing DPI.
            x as i64 >= position.x as i64 - 8
                && (x as i64) < position.x as i64 + size.width as i64 - 80
                && y as i64 >= position.y as i64
                && (y as i64) < position.y as i64 + size.height as i64 - 60
        });
        if visible {
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
    }
    window.set_maximized(saved.maximized);
}

pub fn capture(window: &Window, saved: &mut WindowGeometry) -> bool {
    if window.is_minimized() == Some(true) {
        return false;
    }
    let old = saved.clone();
    saved.maximized = window.is_maximized();
    if !saved.maximized {
        let size = window.inner_size().to_logical::<u32>(window.scale_factor());
        if size.width >= 720 && size.height >= 460 {
            saved.width = size.width;
            saved.height = size.height;
            if let Ok(position) = window.outer_position() {
                saved.x = Some(position.x);
                saved.y = Some(position.y);
            }
        }
    }
    *saved != old
}
