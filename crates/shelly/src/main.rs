#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    let mut launch = shelly_app::LaunchOptions::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--mcp") => launch.mcp = true,
            Some("--background") => launch.background = true,
            Some("--headless") => launch.headless = true,
            Some("--data-dir") => {
                let dir = std::path::PathBuf::from(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--data-dir requires a path"))?,
                );
                launch.data_dir = Some(std::path::absolute(dir)?);
            }
            Some("--help" | "-h") => {
                println!(
                    "Shelly {}\n  --mcp          Start local stdio MCP; show supervisor on first non-discovery tool use\n  --headless     With --mcp: no window; requires saved credentials and trusted host keys\n  --background   Start in the Windows tray\n  --data-dir DIR Use a separate configuration directory",
                    env!("CARGO_PKG_VERSION")
                );
                return Ok(());
            }
            Some("--version" | "-V") => {
                println!("Shelly {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => anyhow::bail!("Unknown argument: {}", arg.to_string_lossy()),
        }
    }
    anyhow::ensure!(!launch.headless || launch.mcp, "--headless requires --mcp");
    if !launch.mcp {
        shelly_win32::attach_parent_console();
    }
    shelly_app::run_with_options(launch)
}
