use super::disturbed_at_startup;

const QUIET: &str = "\
cpui: event loop running at 30.4 ms
cpui: window created at 53.8 ms
cpui: frame drawn=true damaged=480000 repaint=false
cpui: window shown at 71.2 ms
cpui: event Resized
cpui: event ScaleFactorChanged
cpui: event Focused true
cpui: event Occluded false
cpui: frame drawn=true damaged=0 repaint=false
";

#[test]
fn window_system_events_do_not_count_as_disturbance() {
    assert!(!disturbed_at_startup(QUIET));
}

#[test]
fn pointer_and_keyboard_events_count_as_disturbance() {
    for event in ["CursorMoved", "KeyboardInput", "MouseWheel"] {
        let trace = format!("{QUIET}cpui: event {event}\n");
        assert!(disturbed_at_startup(&trace), "{event}");
    }
}
