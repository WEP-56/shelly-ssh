//! 窗口级弹窗组 (`SshModals`)：
//! 1. `CommandPaletteModal` (`Ctrl+K`)：支持模糊搜主机、输入 `user@ip` 快速临时直连、执行全局动作
//! 2. `HostEditorDialog`：新建 / 编辑主机档案
//! 3. `PreferencesDialog` (`Ctrl+,`)：窗口外观、终端表面与字号光标、全局快捷键速查
//! 4. `RemoveHostAlert`：移除主机二次确认框

use cpui::{IconName, Key, Shortcut, Ui, t};
use shelly_domain::{
    AppLanguage, AppearanceMode, AuthMethod, CursorStyle, HostProfile, TerminalTone,
    UserPreferences,
};

pub const DIALOG_PALETTE: &str = "shelly-command-palette";
pub const DIALOG_HOST_EDITOR: &str = "shelly-host-editor";
pub const DIALOG_PREFERENCES: &str = "shelly-preferences";
pub const DIALOG_REMOVE_HOST: &str = "shelly-remove-host";

/// 新建 / 编辑主机表单状态。
#[derive(Debug, Clone)]
pub struct HostFormState {
    pub editing_id: Option<String>,
    pub alias: String,
    pub group: String,
    pub hostname: String,
    pub port: String,
    pub username: String,
    pub auth_method: AuthMethod,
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
            auth_method: AuthMethod::Ed25519Key,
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
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PrefsTab {
    #[default]
    Window,
    Terminal,
    Shortcuts,
}

#[derive(Debug, Default)]
pub struct ModalActions {
    pub connect_host: Option<String>,
    pub quick_adhoc: Option<String>,
    pub open_new_host: bool,
    pub save_host_form: bool,
    pub confirm_remove_host: bool,
    pub toggle_split: bool,
    pub toggle_sftp: bool,
    pub toggle_ide_mode: bool,
    pub open_preferences: bool,
    pub prefs_changed: bool,
}

enum PaletteChoice {
    AdHoc(String),
    Host(String),
    NewHost,
    Split,
    Sftp,
    IdeMode,
    Prefs,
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
    remove_target_alias: Option<&str>,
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
                                ui.icon(*icon)
                                    .size(13.5)
                                    .text_color(theme.muted_foreground);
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
                (AuthMethod::Ed25519Key, t!("host-auth-key").to_string()),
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

            let can_save =
                !host_form.alias.trim().is_empty() && !host_form.hostname.trim().is_empty();
            ui.row().w_fill().justify_end().gap(8).pt(4).children(|ui| {
                if ui.button(t!("common-cancel")).clicked() {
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

    // ==================== 3. Preferences Dialog (Ctrl+,) ====================
    ui.dialog(DIALOG_PREFERENCES)
        .title(t!("prefs-title"))
        .children(|ui| {
            let tab_items = [
                (PrefsTab::Window, t!("prefs-tab-window").to_string()),
                (PrefsTab::Terminal, t!("prefs-tab-terminal").to_string()),
                (PrefsTab::Shortcuts, t!("prefs-tab-shortcuts").to_string()),
            ];
            ui.tabs(prefs_tab, &tab_items);

            match *prefs_tab {
                PrefsTab::Window => {
                    ui.column().w_fill().gap(12).children(|ui| {
                        // 外观主题：Paper / Obsidian
                        setting_row(
                            ui,
                            &t!("prefs-appearance").to_string(),
                            Some(&t!("prefs-appearance-note").to_string()),
                            |ui| {
                                let opts = [
                                    (AppearanceMode::Paper, t!("prefs-paper").to_string()),
                                    (AppearanceMode::Obsidian, t!("prefs-obsidian").to_string()),
                                ];
                                if ui.select(&mut prefs.appearance, &opts).w(136).changed() {
                                    actions.prefs_changed = true;
                                }
                            },
                        );

                        // 纸白模式下的终端对比度表面：Sumi Ink / Archival Paper
                        setting_row(
                            ui,
                            &t!("prefs-terminal-surface").to_string(),
                            Some(&t!("prefs-terminal-surface-note").to_string()),
                            |ui| {
                                let opts = [
                                    (TerminalTone::Ink, t!("prefs-ink-shell").to_string()),
                                    (TerminalTone::Paper, t!("prefs-paper-shell").to_string()),
                                ];
                                if ui
                                    .select(&mut prefs.terminal_tone, &opts)
                                    .w(136)
                                    .disabled(prefs.appearance == AppearanceMode::Obsidian)
                                    .changed()
                                {
                                    actions.prefs_changed = true;
                                }
                            },
                        );

                        // CPUI .compact() 紧凑密度
                        setting_row(
                            ui,
                            &t!("prefs-compact").to_string(),
                            Some(&t!("prefs-compact-note").to_string()),
                            |ui| {
                                if ui.switch(&mut prefs.compact, "").changed() {
                                    actions.prefs_changed = true;
                                }
                            },
                        );

                        // 界面语言实时切换：简体中文 / English
                        setting_row(
                            ui,
                            &t!("prefs-language").to_string(),
                            Some(&t!("prefs-language-note").to_string()),
                            |ui| {
                                let langs = [
                                    (AppLanguage::ZhCn, "简体中文"),
                                    (AppLanguage::EnUs, "English"),
                                ];
                                if ui.tabs(&mut prefs.language, &langs).changed() {
                                    actions.prefs_changed = true;
                                }
                            },
                        );
                    });
                }
                PrefsTab::Terminal => {
                    ui.column().w_fill().gap(12).children(|ui| {
                        setting_row(
                            ui,
                            &t!("prefs-mono-size").to_string(),
                            Some("Cascadia Mono / Consolas"),
                            |ui| {
                                let sizes = [
                                    (12u32, "12 px"),
                                    (13u32, "13 px"),
                                    (14u32, "14 px"),
                                    (15u32, "15 px"),
                                ];
                                if ui
                                    .select(&mut prefs.terminal_font_size, &sizes)
                                    .w(136)
                                    .changed()
                                {
                                    actions.prefs_changed = true;
                                }
                            },
                        );

                        setting_row(ui, &t!("prefs-cursor-shape").to_string(), None, |ui| {
                            let shapes = [
                                (CursorStyle::Block, t!("prefs-cursor-block").to_string()),
                                (CursorStyle::Bar, t!("prefs-cursor-bar").to_string()),
                                (
                                    CursorStyle::Underline,
                                    t!("prefs-cursor-underline").to_string(),
                                ),
                            ];
                            if ui.select(&mut prefs.cursor_style, &shapes).w(136).changed() {
                                actions.prefs_changed = true;
                            }
                        });
                    });
                }
                PrefsTab::Shortcuts => {
                    ui.column().w_fill().gap(6).children(|ui| {
                        for (desc, sc) in [
                            (t!("prefs-sc-quick").to_string(), Shortcut::command('k')),
                            (t!("prefs-sc-rail").to_string(), Shortcut::command('\\')),
                            (t!("prefs-sc-split").to_string(), Shortcut::command('d')),
                            (t!("prefs-sc-files").to_string(), Shortcut::command('e')),
                            (t!("prefs-sc-ide").to_string(), Shortcut::command('i')),
                            (t!("prefs-sc-save").to_string(), Shortcut::command('s')),
                            (t!("prefs-sc-clear").to_string(), Shortcut::command('l')),
                        ] {
                            ui.row()
                                .w_fill()
                                .px(10)
                                .py(6)
                                .rounded_sm()
                                .bg(theme.muted)
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(desc);
                                    ui.kbd(sc);
                                });
                        }
                    });
                }
            }
        });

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

    actions
}

fn setting_row(
    ui: &mut Ui<'_>,
    label: &str,
    note: Option<&str>,
    control: impl FnOnce(&mut Ui<'_>),
) {
    ui.row()
        .w_fill()
        .gap(12)
        .justify_between()
        .items_center()
        .children(|ui| {
            ui.column().gap(2).children(|ui| {
                ui.text(label).font_medium();
                if let Some(n) = note {
                    ui.text(n).text_sm().muted();
                }
            });
            control(ui);
        });
}
