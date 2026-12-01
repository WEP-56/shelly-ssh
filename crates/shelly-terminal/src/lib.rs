//! 终端窗格状态与交互缓冲（无 GUI 依赖）。
//!
//! 在 `shelly-app` 中使用 `cpui::Ui::custom` + `cpui_render::Frame::cell_char` 逐格渲染，
//! 并通过 `revision` 版本号让 `cpui` 在终端无新输出时跳过重绘（0 CPU 开销）。
//! M2 阶段可将内部 `entries` 直接替换为 `alacritty_terminal::Term` 的 `GridCell` 快照。

use shelly_domain::{HostProfile, demo_host_files};

pub mod engine;
pub mod keys;
pub mod live;
pub mod mouse;

/// 分屏窗格槽位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaneSlot {
    Primary,
    Secondary,
}

/// 终端连接状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Connected,
    Disconnected,
}

/// 终端缓冲区行类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Command,
    Output,
    Dim,
    Error,
}

/// 终端缓冲区单行记录。
#[derive(Debug, Clone)]
pub struct TerminalEntry {
    pub kind: EntryKind,
    pub prompt: Option<String>,
    pub text: String,
}

/// 单个终端窗格实例（Classic 模式与 Remote IDE 底部终端共用同一实例，切换布局不断连）。
#[derive(Debug, Clone)]
pub struct TerminalPane {
    pub live: Option<live::LiveTerminal>,
    pub id: String,
    pub cwd: String,
    pub connection_state: ConnectionState,
    pub entries: Vec<TerminalEntry>,
    pub history: Vec<String>,
    pub history_index: Option<usize>,
    pub draft: String,
    /// 从底部向上回卷的行数（0 表示贴底跟随最新输出）。
    pub scroll_offset: usize,
    /// 每次内容、输入或光标变化时自增，供 `cpui::CustomOptions::revision` 脏区检测使用。
    pub revision: u64,
}

const KNOWN_COMMANDS: &[&str] = &[
    "ls",
    "ls -la",
    "pwd",
    "cd",
    "cat",
    "whoami",
    "uname -a",
    "uptime",
    "df -h",
    "docker ps",
    "ss -tlnp",
    "ping",
    "clear",
    "help",
    "exit",
];

impl TerminalPane {
    pub fn new_initial(host: &HostProfile, is_split: bool) -> Self {
        let cwd = if host.os_label.starts_with("macOS") {
            "~/Projects".to_string()
        } else {
            "/srv".to_string()
        };
        let prompt = format!("{}@{}:~", host.username, host.alias);
        let entries = if is_split {
            vec![TerminalEntry {
                kind: EntryKind::Dim,
                prompt: None,
                text: format!("Split shell · {}@{}", host.username, host.alias),
            }]
        } else {
            vec![
                TerminalEntry {
                    kind: EntryKind::Dim,
                    prompt: None,
                    text: format!(
                        "Connected to {} ({}:{}) · {}",
                        host.alias, host.hostname, host.port, host.os_label
                    ),
                },
                TerminalEntry {
                    kind: EntryKind::Command,
                    prompt: Some(prompt),
                    text: "uptime".into(),
                },
                TerminalEntry {
                    kind: EntryKind::Output,
                    prompt: None,
                    text: " 14:22:08 up 48 days,  6:14,  1 user,  load average: 0.14, 0.11, 0.09"
                        .into(),
                },
            ]
        };

        Self {
            live: None,
            id: format!("pane-{}-{}", host.id, if is_split { 2 } else { 1 }),
            cwd,
            connection_state: ConnectionState::Connected,
            entries,
            history: vec!["uptime".into(), "ls -la".into()],
            history_index: None,
            draft: String::new(),
            scroll_offset: 0,
            revision: 1,
        }
    }

    pub fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn prompt_prefix(&self, host: &HostProfile) -> String {
        format!("{}@{}:{}", host.username, host.alias, self.cwd)
    }

    pub fn push_input_text(&mut self, text: &str) {
        if self.connection_state != ConnectionState::Connected || text.is_empty() {
            return;
        }
        // Handle multi-line paste: execute complete lines, keep trailing fragment in draft.
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        if !normalized.contains('\n') {
            self.draft.push_str(&normalized);
            self.scroll_offset = 0;
            self.bump();
        }
    }

    pub fn backspace(&mut self) {
        if self.draft.pop().is_some() {
            self.bump();
        }
    }

    pub fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next = match self.history_index {
            None => self.history.len() - 1,
            Some(i) => i.saturating_sub(1),
        };
        self.history_index = Some(next);
        self.draft = self.history[next].clone();
        self.bump();
    }

    pub fn history_down(&mut self) {
        let Some(idx) = self.history_index else {
            return;
        };
        if idx + 1 >= self.history.len() {
            self.history_index = None;
            self.draft.clear();
        } else {
            self.history_index = Some(idx + 1);
            self.draft = self.history[idx + 1].clone();
        }
        self.bump();
    }

    pub fn tab_complete(&mut self) {
        let trimmed = self.draft.trim_start();
        if trimmed.is_empty() {
            return;
        }
        if let Some(matched) = KNOWN_COMMANDS.iter().find(|c| c.starts_with(trimmed)) {
            self.draft = (*matched).to_string();
            self.bump();
        }
    }

    pub fn clear(&mut self) {
        if let Some(live) = &self.live {
            live.engine.clear();
            return;
        }
        self.entries.clear();
        self.scroll_offset = 0;
        self.bump();
    }

    pub fn interrupt(&mut self, host: &HostProfile) {
        let prompt = self.prompt_prefix(host);
        let aborted = std::mem::take(&mut self.draft);
        self.history_index = None;
        self.entries.push(TerminalEntry {
            kind: EntryKind::Command,
            prompt: Some(prompt),
            text: format!("{aborted}^C"),
        });
        self.scroll_offset = 0;
        self.bump();
    }

    pub fn reconnect(&mut self, host: &HostProfile) {
        self.connection_state = ConnectionState::Connected;
        self.entries.push(TerminalEntry {
            kind: EntryKind::Dim,
            prompt: None,
            text: format!("Reconnected to {} ({}ms)", host.hostname, host.latency_ms),
        });
        self.scroll_offset = 0;
        self.bump();
    }

    pub fn submit_draft(&mut self, host: &HostProfile) {
        let raw = std::mem::take(&mut self.draft);
        self.history_index = None;
        self.run_command(&raw, host);
    }

    pub fn run_command(&mut self, raw_command: &str, host: &HostProfile) {
        if let Some(live) = &self.live {
            if self.connection_state == ConnectionState::Connected {
                let command = format!("{}\r", raw_command.trim_end_matches(['\r', '\n']));
                live.input(command.into_bytes());
            }
            return;
        }
        if self.connection_state != ConnectionState::Connected {
            return;
        }
        let prompt = self.prompt_prefix(host);
        let cmd = raw_command.trim();

        if !cmd.is_empty() && self.history.last().map(String::as_str) != Some(cmd) {
            self.history.push(cmd.to_string());
        }

        if cmd == "clear" {
            self.clear();
            return;
        }

        self.entries.push(TerminalEntry {
            kind: EntryKind::Command,
            prompt: Some(prompt),
            text: raw_command.to_string(),
        });

        let parts: Vec<&str> = cmd.split_whitespace().collect();
        let bin = parts.first().copied().unwrap_or("");
        let arg = parts.get(1).copied().unwrap_or("");

        fn push(entries: &mut Vec<TerminalEntry>, kind: EntryKind, text: impl Into<String>) {
            entries.push(TerminalEntry {
                kind,
                prompt: None,
                text: text.into(),
            });
        }

        match bin {
            "" => {}
            "exit" | "logout" => {
                push(
                    &mut self.entries,
                    EntryKind::Dim,
                    format!("Connection to {} closed.", host.hostname),
                );
                self.connection_state = ConnectionState::Disconnected;
            }
            "help" => {
                push(
                    &mut self.entries,
                    EntryKind::Dim,
                    "Available demo commands (M1):",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "  ls, ls -la, pwd, cd <dir>, cat <file>, whoami, uname -a",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "  uptime, df -h, docker ps, ss -tlnp, ping, clear, exit",
                );
            }
            "whoami" => push(&mut self.entries, EntryKind::Output, host.username.clone()),
            "pwd" => push(&mut self.entries, EntryKind::Output, self.cwd.clone()),
            "uname" => {
                let kernel = if host.os_label.starts_with("macOS") {
                    format!(
                        "Darwin {} 24.2.0 Darwin Kernel Version 24.2.0 arm64",
                        host.alias
                    )
                } else {
                    format!(
                        "Linux {} 6.1.0-28-amd64 #1 SMP PREEMPT_DYNAMIC x86_64 GNU/Linux",
                        host.alias
                    )
                };
                push(&mut self.entries, EntryKind::Output, kernel);
            }
            "uptime" => push(
                &mut self.entries,
                EntryKind::Output,
                " 14:24:19 up 48 days,  6:16,  1 user,  load average: 0.12, 0.10, 0.08",
            ),
            "df" => {
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "Filesystem      Size  Used Avail Use% Mounted on",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "/dev/nvme0n1p1   64G   18G   43G  30% /",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "tmpfs           3.9G  1.2M  3.9G   1% /run",
                );
            }
            "docker" => {
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "CONTAINER ID   IMAGE                         STATUS          PORTS",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "8f21a904c31e   ghcr.io/shelly/edge:2.4.1     Up 14 days      0.0.0.0:443->8443/tcp",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "3c90e112b7a0   postgres:16-alpine            Up 48 days      127.0.0.1:5432->5432/tcp",
                );
            }
            "ss" => {
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "State    Recv-Q   Send-Q     Local Address:Port      Peer Address:Port",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "LISTEN   0        511              0.0.0.0:443            0.0.0.0:*",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    format!(
                        "LISTEN   0        128              0.0.0.0:{:<14} 0.0.0.0:*",
                        host.port
                    ),
                );
            }
            "ls" => {
                let files = demo_host_files(&host.id);
                if parts.contains(&"-la") || parts.contains(&"-l") {
                    for f in &files {
                        let suffix = if f.is_dir() { "/" } else { "" };
                        let sz = f.size.as_deref().unwrap_or("4.0K");
                        push(
                            &mut self.entries,
                            EntryKind::Output,
                            format!(
                                "{}  1 {:<6} {:<6} {:>6} {:<9} {}{}",
                                f.permissions,
                                host.username,
                                host.username,
                                sz,
                                f.modified,
                                f.name,
                                suffix
                            ),
                        );
                    }
                } else {
                    let row: Vec<String> = files
                        .iter()
                        .map(|f| {
                            if f.is_dir() {
                                format!("{}/", f.name)
                            } else {
                                f.name.clone()
                            }
                        })
                        .collect();
                    push(&mut self.entries, EntryKind::Output, row.join("   "));
                }
            }
            "cd" => {
                if arg.is_empty() || arg == "~" {
                    self.cwd = "~".into();
                } else if arg == ".." {
                    let mut segs: Vec<&str> =
                        self.cwd.split('/').filter(|s| !s.is_empty()).collect();
                    segs.pop();
                    self.cwd = if segs.is_empty() {
                        "/".into()
                    } else {
                        format!("/{}", segs.join("/"))
                    };
                } else if arg.starts_with('/') {
                    self.cwd = arg.to_string();
                } else if self.cwd == "/" {
                    self.cwd = format!("/{arg}");
                } else {
                    self.cwd = format!("{}/{arg}", self.cwd);
                }
            }
            "cat" => {
                if arg.is_empty() {
                    push(
                        &mut self.entries,
                        EntryKind::Error,
                        "cat: missing file operand",
                    );
                } else {
                    let clean_name = arg.rsplit('/').next().unwrap_or(arg);
                    let files = demo_host_files(&host.id);
                    let mut found_content = None;
                    for item in &files {
                        if item.name == clean_name {
                            found_content = item.content.clone();
                            break;
                        }
                        for child in &item.children {
                            if child.name == clean_name {
                                found_content = child.content.clone();
                                break;
                            }
                        }
                    }
                    if let Some(content) = found_content {
                        for line in content.lines() {
                            push(&mut self.entries, EntryKind::Output, line);
                        }
                    } else {
                        push(
                            &mut self.entries,
                            EntryKind::Error,
                            format!("cat: {arg}: No such file or directory"),
                        );
                    }
                }
            }
            "ping" => {
                let target = if arg.is_empty() { &host.hostname } else { arg };
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    format!("PING {target}: 56 data bytes"),
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    format!(
                        "64 bytes from {target}: icmp_seq=0 ttl=58 time={}.2 ms",
                        host.latency_ms
                    ),
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    format!(
                        "64 bytes from {target}: icmp_seq=1 ttl=58 time={}.0 ms",
                        host.latency_ms
                    ),
                );
            }
            "./deploy.sh" | "bash" | "sh" => {
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "=== [Shelly Remote Deploy] Tokyo Cluster ===",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "Pulling latest edge containers...",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "Running health checks... HTTP 200 OK",
                );
                push(
                    &mut self.entries,
                    EntryKind::Output,
                    "✓ Deploy completed successfully",
                );
            }
            _ => {
                push(
                    &mut self.entries,
                    EntryKind::Error,
                    format!("zsh: command not found: {bin}  (try \"help\")"),
                );
            }
        }
        self.scroll_offset = 0;
        self.bump();
    }
}

/// 单个主机标签页会话（承载主/副终端分屏、当前是否处于 Remote IDE 模式及已打开的远程文档）。
#[derive(Debug, Clone)]
pub struct SessionTab {
    pub host: HostProfile,
    pub id: String,
    pub host_id: String,
    pub title: String,
    pub split_mode: bool,
    pub active_pane: PaneSlot,
    pub primary: TerminalPane,
    pub secondary: Option<TerminalPane>,
    /// 该会话是否处于“类 VS Code Remote IDE”变幻模式。
    pub ide_mode: bool,
}

impl SessionTab {
    pub fn new(host: &HostProfile, seq: u64) -> Self {
        Self {
            host: host.clone(),
            id: format!("sess-{}-{seq}", host.id),
            host_id: host.id.clone(),
            title: host.alias.clone(),
            split_mode: false,
            active_pane: PaneSlot::Primary,
            primary: TerminalPane::new_initial(host, false),
            secondary: None,
            ide_mode: false,
        }
    }

    pub fn active_pane_mut(&mut self) -> &mut TerminalPane {
        match self.active_pane {
            PaneSlot::Secondary if self.split_mode && self.secondary.is_some() => {
                self.secondary.as_mut().expect("checked")
            }
            _ => &mut self.primary,
        }
    }

    pub fn toggle_split(&mut self, host: &HostProfile) {
        if self.split_mode {
            self.split_mode = false;
            self.active_pane = PaneSlot::Primary;
        } else {
            if self.secondary.is_none() {
                self.secondary = Some(TerminalPane::new_initial(host, true));
            }
            self.split_mode = true;
            self.active_pane = PaneSlot::Secondary;
        }
    }
}
