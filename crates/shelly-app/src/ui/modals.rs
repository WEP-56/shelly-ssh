//! 窗口级弹窗组 (`SshModals`)：
//! 1. `CommandPaletteModal` (`Ctrl+K`)：支持模糊搜主机、输入 `user@ip` 快速临时直连、执行全局动作
//! 2. `HostEditorDialog`：新建 / 编辑主机档案
//! 3. `PreferencesDialog` (`Ctrl+,`)：窗口外观、终端表面与字号光标、全局快捷键速查
//! 4. `RemoveHostAlert`：移除主机二次确认框

use cpui::{FileDialog, IconName, Key, Ui, t};
use shelly_domain::{AuthMethod, HostProfile, SnippetItem, UserPreferences};
use zeroize::Zeroizing;

pub const DIALOG_CLEAR_HISTORY: &str = "shelly-clear-history";
pub const DIALOG_PALETTE: &str = "shelly-command-palette";
pub const DIALOG_HOST_EDITOR: &str = "shelly-host-editor";
pub const DIALOG_PREFERENCES: &str = "shelly-preferences";
pub const DIALOG_REMOVE_HOST: &str = "shelly-remove-host";
pub const DIALOG_REMOVE_SNIPPET: &str = "shelly-remove-snippet";

/// 新建 / 编辑主机表单状态。
#[derive(Clone)]
pub struct HostFormState {
    pub editing_id: Option<String>,
    pub alias: String,
    pub group: String,
    pub hostname: String,
    pub port: String,
    pub username: String,
    pub auth_method: AuthMethod,
    pub key_path: String,
    pub password: Zeroizing<String>,
    pub passphrase: Zeroizing<String>,
    pub route: shelly_domain::RouteConfig,
    pub jump_host: String,
    pub socks_host: String,
    pub socks_port: String,
    pub agent_socket: String,
    pub sftp_sudo: bool,
    pub preserve_remote_metadata: bool,
}

impl Default for HostFormState {
    fn default() -> Self {
        Self::new_blank()
    }
}

impl HostFormState {
    pub fn new_blank() -> Self {
        Self {
            editing_id: None,
            alias: String::new(),
            group: "Production".into(),
            hostname: String::new(),
            port: "22".into(),
            username: "deploy".into(),
            auth_method: AuthMethod::PrivateKey,
            key_path: String::new(),
            password: Zeroizing::new(String::new()),
            passphrase: Zeroizing::new(String::new()),
            route: shelly_domain::RouteConfig::Direct,
            jump_host: String::new(),
            socks_host: String::new(),
            socks_port: "1080".into(),
            agent_socket: String::new(),
            sftp_sudo: false,
            preserve_remote_metadata: false,
        }
    }

    pub fn from_host(host: &HostProfile) -> Self {
        Self {
            editing_id: Some(host.id.clone()),
            alias: host.alias.clone(),
            group: host.group.clone(),
            hostname: host.hostname.clone(),
            port: host.port.to_string(),
            username: host.username.clone(),
            auth_method: host.auth_method,
            key_path: host.key_path.clone().unwrap_or_default(),
            password: Zeroizing::new(String::new()),
            passphrase: Zeroizing::new(String::new()),
            route: host.route.clone(),
            jump_host: match &host.route {
                shelly_domain::RouteConfig::ProxyJump { jump_host_id } => jump_host_id.clone(),
                _ => String::new(),
            },
            socks_host: match &host.route {
                shelly_domain::RouteConfig::Socks5 { host, .. } => host.clone(),
                _ => String::new(),
            },
            socks_port: match &host.route {
                shelly_domain::RouteConfig::Socks5 { port, .. } => port.to_string(),
                _ => "1080".into(),
            },
            agent_socket: host.options.agent_socket.clone().unwrap_or_default(),
            sftp_sudo: host.sftp_sudo,
            preserve_remote_metadata: host.preserve_remote_metadata,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrefsTab {
    #[default]
    General,
    Appearance,
    Terminal,
    Connections,
    Mcp,
    Shortcuts,
    Snippets,
    About,
}

#[derive(Debug, Default)]
pub struct SnippetFormState {
    pub editing_id: Option<String>,
    pub label: String,
    pub command: String,
}

impl SnippetFormState {
    pub fn clear(&mut self) {
        self.editing_id = None;
        self.label.clear();
        self.command.clear();
    }
}

#[derive(Debug, Default)]
pub struct ModalActions {
    pub startup: Option<bool>,
    pub quit: bool,
    pub vault_action: Option<u8>,
    pub connect_host: Option<String>,
    pub quick_adhoc: Option<String>,
    pub open_new_host: bool,
    pub save_host_form: bool,
    pub confirm_remove_host: bool,
    pub request_remove_snippet: Option<String>,
    pub confirm_remove_snippet: bool,
    pub snippets_changed: bool,
    pub toggle_split: bool,
    pub toggle_sftp: bool,
    pub toggle_ide_mode: bool,
    pub open_preferences: bool,
    pub prefs_changed: bool,
    pub clear_history: bool,
    pub check_updates: bool,
    pub auto_check_updates_changed: Option<bool>,
    pub open_release_url: Option<String>,
    pub import_ssh_config: bool,
}

enum PaletteChoice {
    AdHoc(String),
    Host(String),
    NewHost,
    Split,
    Sftp,
    IdeMode,
    Prefs,
    Import,
}

/// 渲染全部窗口模态对话框并汇总用户操作。
#[allow(clippy::too_many_arguments)]
pub fn render_modals(
    ui: &mut Ui<'_>,
    hosts: &[HostProfile],
    palette_query: &mut String,
    palette_cursor: &mut usize,
    host_form: &mut HostFormState,
    prefs: &mut UserPreferences,
    prefs_tab: &mut PrefsTab,
    prefs_query: &mut String,
    startup_enabled: bool,
    startup_busy: bool,
    update_status: &crate::updates::Status,
    snippets: &mut Vec<SnippetItem>,
    snippet_form: &mut SnippetFormState,
    remove_target_alias: Option<&str>,
    remove_snippet_label: Option<&str>,
) -> ModalActions {
    let mut actions = ModalActions::default();
    let theme = ui.theme();

    // ==================== 1. Command Palette (Ctrl+K) ====================
    ui.dialog(DIALOG_PALETTE).children(|ui| {
        let input_resp = ui
            .text_input(palette_query)
            .placeholder(t!("palette-placeholder"))
            .icon(IconName::Search)
            .clearable()
            .autofocus()
            .response();

        let q = palette_query.trim();
        let ql = q.to_lowercase();
        let mut items: Vec<(String, String, String, IconName, PaletteChoice)> = Vec::new();

        // 若输入含 `@` 或形如 IPv4，自动置顶“ssh user@host 快速直连”项
        if q.contains('@')
            || q.chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit() && q.contains('.'))
        {
            items.push((
                "adhoc".into(),
                format!("ssh {q}"),
                t!("palette-connect").to_string(),
                IconName::Terminal,
                PaletteChoice::AdHoc(q.to_string()),
            ));
        }

        for h in hosts {
            if ql.is_empty()
                || h.alias.to_lowercase().contains(&ql)
                || h.hostname.to_lowercase().contains(&ql)
                || h.username.to_lowercase().contains(&ql)
            {
                items.push((
                    format!("host-{}", h.id),
                    h.alias.clone(),
                    format!("{}@{}:{}", h.username, h.hostname, h.port),
                    IconName::Server,
                    PaletteChoice::Host(h.id.clone()),
                ));
            }
        }

        let cmd_rows = [
            (
                "act-import",
                t!("host-import-config").to_string(),
                "SSH".into(),
                IconName::Folder,
                PaletteChoice::Import,
            ),
            (
                "act-new",
                t!("palette-new-host").to_string(),
                "Host".to_string(),
                IconName::Plus,
                PaletteChoice::NewHost,
            ),
            (
                "act-ide",
                t!("palette-ide").to_string(),
                "Ctrl+I".to_string(),
                IconName::Code,
                PaletteChoice::IdeMode,
            ),
            (
                "act-split",
                t!("palette-split").to_string(),
                "Ctrl+D".to_string(),
                IconName::SplitView,
                PaletteChoice::Split,
            ),
            (
                "act-sftp",
                t!("palette-sftp").to_string(),
                "Ctrl+E".to_string(),
                IconName::Folder,
                PaletteChoice::Sftp,
            ),
            (
                "act-prefs",
                t!("palette-prefs").to_string(),
                "Ctrl+,".to_string(),
                IconName::Gear,
                PaletteChoice::Prefs,
            ),
        ];
        for (id, label, hint, icon, choice) in cmd_rows {
            if ql.is_empty() || label.to_lowercase().contains(&ql) {
                items.push((id.into(), label, hint, icon, choice));
            }
        }

        if items.is_empty() {
            *palette_cursor = 0;
        } else if *palette_cursor >= items.len() {
            *palette_cursor = 0;
        }

        // 上下方向键切换候选，回车立即执行
        if !items.is_empty() {
            if ui.input().keys.contains(&Key::Down) {
                *palette_cursor = (*palette_cursor + 1) % items.len();
            } else if ui.input().keys.contains(&Key::Up) {
                *palette_cursor = (*palette_cursor + items.len() - 1) % items.len();
            }
        }

        let mut triggered_idx = None;
        if input_resp.submitted() && !items.is_empty() {
            triggered_idx = Some(*palette_cursor);
        }

        ui.scroll().w_fill().max_h(256).gap(2).children(|ui| {
            for (idx, (id, label, hint, icon, _)) in items.iter().enumerate() {
                let active = idx == *palette_cursor;
                ui.key(id, |ui| {
                    let (_, row) = ui
                        .row()
                        .w_fill()
                        .h(theme.row_height + 2.0)
                        .px(8)
                        .rounded_sm()
                        .when(active, |c| c.bg(theme.muted))
                        .hover(|s| s.bg(theme.muted))
                        .justify_between()
                        .items_center()
                        .children_with_response(|ui| {
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.icon(*icon).size(13.5).text_color(theme.muted_foreground);
                                ui.text(label).font_medium().truncate();
                            });
                            ui.text(hint).text_sm().mono().muted();
                        });
                    if row.hovered() {
                        *palette_cursor = idx;
                    }
                    if row.clicked() {
                        triggered_idx = Some(idx);
                    }
                });
            }
        });

        if let Some(idx) = triggered_idx
            && let Some((_, _, _, _, choice)) = items.into_iter().nth(idx)
        {
            ui.close_dialog(DIALOG_PALETTE);
            match choice {
                PaletteChoice::AdHoc(target) => actions.quick_adhoc = Some(target),
                PaletteChoice::Host(id) => actions.connect_host = Some(id),
                PaletteChoice::NewHost => actions.open_new_host = true,
                PaletteChoice::Split => actions.toggle_split = true,
                PaletteChoice::Sftp => actions.toggle_sftp = true,
                PaletteChoice::IdeMode => actions.toggle_ide_mode = true,
                PaletteChoice::Prefs => actions.open_preferences = true,
                PaletteChoice::Import => actions.import_ssh_config = true,
            }
        }
    });

    // ==================== 2. Host Editor Dialog ====================
    let editor_title = if host_form.editing_id.is_some() {
        t!("host-edit-title")
    } else {
        t!("host-new-title")
    };
    ui.dialog(DIALOG_HOST_EDITOR)
        .title(editor_title)
        .children(|ui| {
            let mut submit = false;
            ui.grid_cols(2).gap(10).children(|ui| {
                ui.field(t!("host-alias")).required().children(|ui| {
                    submit |= ui
                        .text_input(&mut host_form.alias)
                        .placeholder("prod-tokyo")
                        .autofocus()
                        .submitted();
                });
                ui.field(t!("host-group")).children(|ui| {
                    submit |= ui
                        .text_input(&mut host_form.group)
                        .placeholder("Production")
                        .submitted();
                });
            });

            ui.row().w_fill().gap(10).children(|ui| {
                ui.column().w_fill().children(|ui| {
                    ui.field(t!("host-address")).required().children(|ui| {
                        submit |= ui
                            .text_input(&mut host_form.hostname)
                            .placeholder("10.24.8.14")
                            .submitted();
                    });
                });
                ui.column().w(92).children(|ui| {
                    ui.field(t!("host-port")).children(|ui| {
                        submit |= ui
                            .text_input(&mut host_form.port)
                            .placeholder("22")
                            .submitted();
                    });
                });
            });

            let auth_options = [
                (AuthMethod::PrivateKey, t!("host-auth-key").to_string()),
                (AuthMethod::SshAgent, t!("host-auth-agent").to_string()),
                (AuthMethod::Password, t!("host-auth-password").to_string()),
            ];
            ui.grid_cols(2).gap(10).children(|ui| {
                ui.field(t!("host-username")).children(|ui| {
                    submit |= ui
                        .text_input(&mut host_form.username)
                        .placeholder("deploy")
                        .submitted();
                });
                ui.field(t!("host-auth")).children(|ui| {
                    ui.select(&mut host_form.auth_method, &auth_options)
                        .w_fill();
                });
            });

            match host_form.auth_method {
                AuthMethod::PrivateKey => {
                    ui.field(t!("host-key-path")).children(|ui| {
                        ui.row().w_fill().gap(6).children(|ui| {
                            ui.text_input(&mut host_form.key_path)
                                .placeholder("~/.ssh/id_ed25519");
                            if ui.button(t!("host-browse-key")).small().clicked() {
                                ui.show_file_dialog("ssh-private-key", FileDialog::open_file());
                            }
                        });
                    });
                    if let Some([path]) = ui.file_dialog_result("ssh-private-key") {
                        host_form.key_path = path.to_string_lossy().into_owned();
                    }
                    ui.field(t!("host-key-passphrase")).children(|ui| {
                        ui.text_input(&mut host_form.passphrase)
                            .password()
                            .placeholder(t!("host-secret-optional"));
                    });
                }
                AuthMethod::Password => {
                    ui.field(t!("host-password")).children(|ui| {
                        ui.text_input(&mut host_form.password)
                            .password()
                            .placeholder(t!("host-secret-optional"));
                    });
                }
                AuthMethod::SshAgent => {
                    ui.field(t!("host-agent-socket")).children(|ui| {
                        ui.text_input(&mut host_form.agent_socket)
                            .placeholder(t!("host-agent-auto"));
                    });
                }
            }
            let mut route_kind = match &host_form.route {
                shelly_domain::RouteConfig::Direct => 0,
                shelly_domain::RouteConfig::ProxyJump { .. } => 1,
                shelly_domain::RouteConfig::Socks5 { .. } => 2,
                shelly_domain::RouteConfig::ProxyJumpChain { .. } => 3,
            };
            ui.field(t!("host-route")).children(|ui| {
                let mut options = vec![
                    (0, t!("host-route-direct").to_string()),
                    (1, "ProxyJump".into()),
                    (2, "SOCKS5".into()),
                ];
                if route_kind == 3 {
                    options.push((3, t!("host-route-imported").to_string()));
                }
                if ui.select(&mut route_kind, &options).changed() {
                    host_form.route = match route_kind {
                        1 => shelly_domain::RouteConfig::ProxyJump {
                            jump_host_id: host_form.jump_host.clone(),
                        },
                        2 => shelly_domain::RouteConfig::Socks5 {
                            host: host_form.socks_host.clone(),
                            port: 1080,
                            username: None,
                            password_secret_id: None,
                        },
                        3 => host_form.route.clone(),
                        _ => shelly_domain::RouteConfig::Direct,
                    };
                }
            });
            if route_kind == 1 {
                let options: Vec<_> = hosts
                    .iter()
                    .filter(|host| Some(&host.id) != host_form.editing_id.as_ref())
                    .map(|host| (host.id.clone(), host.alias.clone()))
                    .collect();
                ui.select(&mut host_form.jump_host, &options).w_fill();
            } else if route_kind == 2 {
                ui.row().w_fill().gap(8).children(|ui| {
                    ui.text_input(&mut host_form.socks_host)
                        .placeholder("127.0.0.1");
                    ui.text_input(&mut host_form.socks_port).placeholder("1080");
                });
            }
            ui.checkbox(&mut host_form.sftp_sudo, t!("host-sftp-sudo"));
            ui.checkbox(
                &mut host_form.preserve_remote_metadata,
                t!("host-preserve-metadata"),
            )
            .tooltip(t!("host-preserve-metadata-help"));
            let valid_port = host_form
                .port
                .trim()
                .parse::<u16>()
                .is_ok_and(|port| port > 0);
            let can_save = !host_form.alias.trim().is_empty()
                && !host_form.hostname.trim().is_empty()
                && valid_port;
            ui.row().w_fill().justify_end().gap(8).pt(4).children(|ui| {
                if ui.button(t!("common-cancel")).clicked() {
                    host_form.password = Zeroizing::new(String::new());
                    host_form.passphrase = Zeroizing::new(String::new());
                    ui.close_dialog(DIALOG_HOST_EDITOR);
                }
                let save_label = if host_form.editing_id.is_some() {
                    t!("common-save")
                } else {
                    t!("host-add-btn")
                };
                if ui
                    .button(save_label)
                    .primary()
                    .disabled(!can_save)
                    .clicked()
                    || (submit && can_save)
                {
                    actions.save_host_form = true;
                    ui.close_dialog(DIALOG_HOST_EDITOR);
                }
            });
        });

    super::preferences::render(
        ui,
        prefs,
        prefs_tab,
        prefs_query,
        startup_enabled,
        startup_busy,
        update_status,
        snippets,
        snippet_form,
        &mut actions,
    );
    actions.clear_history = ui
        .alert_dialog(DIALOG_CLEAR_HISTORY, t!("history-clear-title"))
        .description(t!("history-clear-note"))
        .cancel(t!("common-cancel"))
        .confirm(t!("history-clear"))
        .danger()
        .confirmed();
    // ==================== 4. Remove Host Alert Dialog ====================
    let alias_text = remove_target_alias.unwrap_or("");
    let confirmed = ui
        .alert_dialog(
            DIALOG_REMOVE_HOST,
            t!("menu-remove-title", alias = alias_text),
        )
        .description(t!("menu-remove-desc"))
        .cancel(t!("common-cancel"))
        .confirm(t!("menu-remove"))
        .danger()
        .confirmed();
    if confirmed {
        actions.confirm_remove_host = true;
    }
    let confirmed_snippet = ui
        .alert_dialog(
            DIALOG_REMOVE_SNIPPET,
            t!(
                "snippets-remove-title",
                label = remove_snippet_label.unwrap_or("")
            ),
        )
        .description(t!("snippets-remove-description"))
        .cancel(t!("common-cancel"))
        .confirm(t!("snippets-delete"))
        .danger()
        .confirmed();
    if confirmed_snippet {
        actions.confirm_remove_snippet = true;
    }

    actions
}
