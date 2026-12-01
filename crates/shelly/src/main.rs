#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    shelly_win32::attach_parent_console();
    shelly_app::run()
}
