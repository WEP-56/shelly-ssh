use super::*;
use shelly_terminal::live::{LiveTerminal, TerminalRequest};

pub(crate) fn lock_profile(dir: &std::path::Path) -> anyhow::Result<std::fs::File> {
    std::fs::create_dir_all(dir)?;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    use anyhow::Context;
    options.open(dir.join("instance.lock")).context("This Shelly profile is already open or inaccessible. Close its other window/MCP client, or use --data-dir with another directory.")
}

impl ShellyApp {
    pub(crate) fn request_close(&mut self, explicit: bool) -> bool {
        self.save_window();
        if !self.mcp_mode && !explicit && !self.allow_quit && self.prefs.close_to_tray {
            if self.tray.as_ref().is_some_and(|tray| tray.hide()) {
                return false;
            }
        }
        if self.allow_quit || !self.has_unsaved_work() {
            return true;
        }
        if let Some(tray) = &self.tray {
            tray.show();
        }
        self.confirm_quit = true;
        false
    }

    pub(crate) fn initialize_desktop(&mut self, ui: &mut Ui<'_>) {
        if cfg!(windows) {
            if let Some(window) = &self.native_window {
                let hook = if self.mcp_mode {
                    shelly_win32::desktop::Tray::supervisor(window)
                } else {
                    shelly_win32::desktop::Tray::attach(
                        window,
                        &t!("tray-show").to_string(),
                        &t!("tray-quit").to_string(),
                    )
                };
                match hook {
                    Ok(tray) => self.tray = Some(tray),
                    Err(error) => {
                        ui.toast(format!("{}: {error}", t!("tray-unavailable")))
                            .danger();
                    }
                }
            }
            self.configure_startup(None);
            if std::mem::take(&mut self.start_background) {
                if let Some(tray) = &self.tray {
                    tray.hide_after_first_frame();
                }
            }
        }
    }

    pub(crate) fn configure_startup(&mut self, enabled: Option<bool>) {
        let Some(events) = self.backend_events.clone() else {
            return;
        };
        if self.startup_busy {
            return;
        }
        self.startup_busy = true;
        let dir = self.vault.data_dir().clone();
        shelly_ssh::runtime().spawn_blocking(move || {
            let result = (|| {
                let exe = std::env::current_exe()?;
                if let Some(enabled) = enabled {
                    shelly_win32::desktop::set_startup(&exe, &dir, enabled)?;
                }
                shelly_win32::desktop::startup_enabled(&exe, &dir)
            })()
            .map_err(|e: std::io::Error| format!("Login startup: {e}"));
            events.send("", 0, backend::Event::StartupResult(result));
        });
    }

    pub(crate) fn poll_mcp(&mut self, ui: &mut Ui<'_>) {
        if let Some(pending) = self.pending_mcp.take() {
            // A Windows launcher can override the first ShowWindow. Restore once,
            // then fail closed instead of dispatching invisibly or repainting forever.
            let visible = || {
                self.native_window.as_ref().is_some_and(|window| {
                    window.is_visible() == Some(true) && window.is_minimized() != Some(true)
                })
            };
            if !visible()
                && let Some(hook) = &self.tray
            {
                hook.show();
            }
            if !visible() || (cfg!(windows) && self.tray.is_none()) {
                eprintln!("Shelly MCP: cannot show the supervisor; no tool was run");
                self.mcp_mode = false;
                if self.request_close(true) {
                    ui.quit();
                }
                return;
            }
            let events = self.backend_events.as_ref().unwrap().clone();
            let interaction = shelly_ssh::interaction::Interaction::new(move |prompt| {
                events.send("", 0, backend::Event::Prompt(prompt))
            });
            let server = shelly_mcp::Server::new(self.vault.clone(), interaction);
            let waker = ui.waker();
            server.set_waker(move || waker.wake());
            let worker = server.clone();
            let exit = self.tray.as_ref().map(|tray| tray.exit_notifier());
            std::thread::Builder::new()
                .name("shelly-mcp-stdio".into())
                .spawn(move || {
                    if let Err(error) =
                        pending.serve(worker, std::io::stdin().lock(), std::io::stdout().lock())
                    {
                        eprintln!("Shelly MCP: {error}");
                    }
                    if let Some(exit) = exit {
                        exit();
                    }
                })
                .expect("MCP stdio thread");
            self.mcp = Some(server);
        }
        let Some(server) = self.mcp.clone() else {
            return;
        };
        for view in server.views() {
            if let Some(session) = self.sessions.iter_mut().find(|s| s.id == view.id) {
                session.primary.connection_state = view.state;
                continue;
            }
            // Reconnecting replaces the former supervisor view for this profile.
            self.sessions
                .retain(|s| !s.id.starts_with("mcp-") || s.host_id != view.host.id);
            let mut session = SessionTab::new(&view.host, self.next_id());
            session.id = view.id.clone();
            session.title = format!("MCP · {}", view.host.alias);
            session.primary.entries.clear();
            session.primary.history.clear();
            session.primary.cwd = "MCP · exec".into();
            session.primary.connection_state = view.state;
            let engine = view.terminal.clone();
            session.primary.live =
                Some(LiveTerminal::new(
                    view.terminal,
                    move |request| match request {
                        TerminalRequest::Resize(size) => {
                            engine.resize(size);
                            true
                        }
                        TerminalRequest::Input(_) => false,
                    },
                ));
            self.sessions.push(session);
            self.focus_session(view.id);
        }
        let views = server.views();
        for session in self
            .sessions
            .iter_mut()
            .filter(|s| s.id.starts_with("mcp-"))
        {
            if !views.iter().any(|v| v.id == session.id) {
                session.primary.connection_state = ConnectionState::Disconnected;
            }
        }
        if server.is_stopped() && self.mcp_mode {
            self.mcp_mode = false;
            // Stdio EOF is a shutdown signal. Keep unsaved interactive work reviewable.
            if self.request_close(true) {
                ui.quit();
            }
        }
    }
}

impl Drop for ShellyApp {
    fn drop(&mut self) {
        if let Some(server) = &self.mcp {
            server.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    fn profile_excludes_concurrent_writers_and_unlocks_after_exit() {
        let dir = tempfile::tempdir().unwrap();
        let first = lock_profile(dir.path()).unwrap();
        assert!(lock_profile(dir.path()).is_err());
        drop(first);
        assert!(lock_profile(dir.path()).is_ok());
    }
    #[test]
    fn supervisor_close_respects_dirty_work_even_when_desktop_prefers_the_tray() {
        let mut app = ShellyApp::from_snapshot(
            VaultStore::new_ephemeral(),
            VaultSnapshot::demo(),
            None,
            true,
        );
        app.mcp_mode = true;
        app.prefs.close_to_tray = true;
        app.workspace.documents[0].is_modified = true;
        assert!(!app.request_close(false));
        assert!(app.confirm_quit);
        app.workspace.documents[0].is_modified = false;
        assert!(app.request_close(false));
    }

    #[test]
    fn close_without_tray_never_hides_or_discards_dirty_work() {
        let mut app = ShellyApp::from_snapshot(
            VaultStore::new_ephemeral(),
            VaultSnapshot::demo(),
            None,
            true,
        );
        app.prefs.close_to_tray = true;
        app.workspace.documents[0].is_modified = true;
        assert!(!app.request_close(false));
        assert!(app.confirm_quit);
        app.allow_quit = true;
        assert!(app.request_close(true));
    }
}
