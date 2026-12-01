#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> Result<(), cpui::Error> {
    shelly_win32::attach_parent_console();
    shelly_app::run()
}
