//! Exercise the same launch arguments as installed MCP clients, without calling SSH.
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn repeated_discovery_skips_profile_desktop_and_tray_until_eof() {
    let data = std::env::temp_dir().join(format!("shelly-idle-test-{}", std::process::id()));
    assert!(!data.exists());
    for background in [false, false, true] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_shelly"));
        command.arg("--mcp").arg("--data-dir").arg(&data);
        if background {
            command.arg("--background");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(
            br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"ping"}
"#).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("idle MCP did not exit on EOF");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(stdout.lines().count(), 3);
        assert!(stdout.contains("list_connections"));
        // In particular, never passed lock_profile() on the path to CPUI.
        assert!(!data.exists());
    }
}
