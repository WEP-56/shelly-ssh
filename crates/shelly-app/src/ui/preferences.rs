//! Winc-inspired category rail and grouped cards, built with CPUI controls.
use super::modals::{DIALOG_PREFERENCES, ModalActions, PrefsTab, SnippetFormState};
use crate::theme::appearance_theme;
use cpui::{IconName, Shortcut, Ui, t};
use shelly_domain::{
    AppLanguage, AppearanceMode, AppearanceSetting, CursorStyle, SnippetItem, TerminalTone,
    UserPreferences,
};

fn theme_name(mode: AppearanceMode) -> String {
    let label = match mode {
        AppearanceMode::Paper => t!("prefs-paper"),
        AppearanceMode::Obsidian => t!("prefs-obsidian"),
        AppearanceMode::WincDay => t!("theme-winc-day"),
        AppearanceMode::WincPaper => t!("theme-winc-paper"),
        AppearanceMode::Sky => t!("theme-sky"),
        AppearanceMode::PlainPaper => t!("theme-plain-paper"),
        AppearanceMode::Vermilion => t!("theme-vermilion"),
        AppearanceMode::Mist => t!("theme-mist"),
        AppearanceMode::SnowVeil => t!("theme-snow-veil"),
        AppearanceMode::LinenVeil => t!("theme-linen-veil"),
        AppearanceMode::WincNight => t!("theme-winc-night"),
        AppearanceMode::WincSlate => t!("theme-winc-slate"),
        AppearanceMode::Ink => t!("theme-ink"),
        AppearanceMode::Ember => t!("theme-ember"),
        AppearanceMode::Midnight => t!("theme-midnight"),
        AppearanceMode::Dusk => t!("theme-dusk"),
        AppearanceMode::NightVeil => t!("theme-night-veil"),
        AppearanceMode::UmberVeil => t!("theme-umber-veil"),
    };
    label.to_string()
}

fn theme_card(ui: &mut Ui<'_>, mode: AppearanceMode, selected: bool) -> bool {
    let label = theme_name(mode);
    let preview = appearance_theme(mode, false);
    let border = if selected {
        preview.accent
    } else {
        preview.border
    };
    let (_, response) = ui
        .column()
        .w(132)
        .p(7)
        .gap(6)
        .rounded_lg()
        .border(if selected { 2 } else { 1 }, border)
        .bg(preview.surface)
        .hover(|style| style.border(2, preview.accent))
        .children_with_response(|ui| {
            // Sidebar, editor surface, active line and terminal: miniature live theme sample.
            ui.row()
                .w_fill()
                .h(64)
                .rounded_md()
                .overflow_hidden()
                .bg(preview.background)
                .children(|ui| {
                    ui.column()
                        .w(30)
                        .h_fill()
                        .p(5)
                        .gap(4)
                        .bg(preview.muted)
                        .children(|ui| {
                            ui.row().w_fill().h(4).rounded_sm().bg(preview.accent);
                            ui.row()
                                .w_fill()
                                .h(3)
                                .rounded_sm()
                                .bg(preview.muted_foreground);
                            ui.row()
                                .w(17)
                                .h(3)
                                .rounded_sm()
                                .bg(preview.muted_foreground);
                        });
                    ui.column()
                        .fill()
                        .p(5)
                        .gap(4)
                        .bg(preview.background)
                        .children(|ui| {
                            ui.row().w_fill().h(4).rounded_sm().bg(preview.muted);
                            ui.row().w(26).h(3).rounded_sm().bg(preview.accent);
                            ui.column()
                                .w_fill()
                                .h(23)
                                .p(4)
                                .gap(3)
                                .rounded_sm()
                                .bg(preview.tooltip)
                                .children(|ui| {
                                    ui.row().w(29).h(3).rounded_sm().bg(preview.success);
                                    ui.row()
                                        .w(38)
                                        .h(3)
                                        .rounded_sm()
                                        .bg(preview.tooltip_foreground);
                                });
                        });
                });
            ui.row().w_fill().gap(4).items_center().children(|ui| {
                ui.text(label).text_sm().font_medium().truncate();
                ui.spacer();
                if selected {
                    ui.text("✓").text_sm().font_semibold();
                }
            });
        });
    response.clicked()
}

fn theme_group(
    ui: &mut Ui<'_>,
    title: String,
    themes: &[AppearanceMode],
    prefs: &mut UserPreferences,
    dark_theme: bool,
    actions: &mut ModalActions,
) {
    group(ui, title, |ui| {
        for row_modes in themes.chunks(4) {
            ui.row().w_fill().gap(8).children(|ui| {
                for &mode in row_modes {
                    let selected = if dark_theme {
                        prefs.dark_theme == mode
                    } else {
                        prefs.light_theme == mode
                    };
                    if theme_card(ui, mode, selected) && !selected {
                        if dark_theme {
                            prefs.dark_theme = mode;
                        } else {
                            prefs.light_theme = mode;
                        }
                        actions.prefs_changed = true;
                    }
                }
            });
        }
    });
}

fn categories() -> [(PrefsTab, String, IconName, String); 8] {
    [
        (
            PrefsTab::General,
            t!("prefs-general").to_string(),
            IconName::Settings,
            format!(
                "{} {} {}",
                t!("prefs-language"),
                t!("prefs-startup"),
                t!("prefs-close-tray")
            ),
        ),
        (
            PrefsTab::Appearance,
            t!("prefs-appearance").to_string(),
            IconName::Moon,
            format!(
                "{} {} {} {} {} {}",
                t!("prefs-follow-system"),
                t!("prefs-mode-light"),
                t!("prefs-mode-dark"),
                t!("prefs-compact"),
                t!("prefs-terminal-surface"),
                AppearanceMode::all()
                    .iter()
                    .copied()
                    .map(theme_name)
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        ),
        (
            PrefsTab::Terminal,
            t!("prefs-tab-terminal").to_string(),
            IconName::Terminal,
            format!(
                "{} {} {} {} Bash",
                t!("prefs-mono-size"),
                t!("prefs-cursor-shape"),
                t!("history-title"),
                t!("history-clear")
            ),
        ),
        (
            PrefsTab::Connections,
            t!("prefs-connections").to_string(),
            IconName::Shield,
            format!(
                "SSH {} {} {}",
                t!("host-import-config"),
                t!("vault-title"),
                t!("vault-master-password")
            ),
        ),
        (
            PrefsTab::Mcp,
            "MCP".into(),
            IconName::Cpu,
            t!("prefs-mcp-description").to_string(),
        ),
        (
            PrefsTab::Shortcuts,
            t!("prefs-tab-shortcuts").to_string(),
            IconName::Keyboard,
            format!(
                "Ctrl {} {} {}",
                t!("prefs-sc-save"),
                t!("prefs-sc-quick"),
                t!("prefs-sc-files")
            ),
        ),
        (
            PrefsTab::Snippets,
            t!("prefs-command-snippets").to_string(),
            IconName::Zap,
            format!(
                "{} {} {}",
                t!("snippets-add"),
                t!("snippets-edit"),
                t!("snippets-delete")
            ),
        ),
        (
            PrefsTab::About,
            t!("prefs-about").to_string(),
            IconName::Info,
            format!("Shelly GPL {} CPUI Rust", env!("CARGO_PKG_VERSION")),
        ),
    ]
}
#[allow(clippy::too_many_arguments)]
pub fn render(
    ui: &mut Ui<'_>,
    prefs: &mut UserPreferences,
    page: &mut PrefsTab,
    query: &mut String,
    startup: bool,
    busy: bool,
    update_status: &crate::updates::Status,
    snippets: &mut Vec<SnippetItem>,
    snippet_form: &mut SnippetFormState,
    actions: &mut ModalActions,
) {
    let (_, window_h) = ui.window_size();
    let height = (window_h - 80.0).clamp(330.0, 540.0);
    let theme = ui.theme();
    ui.dialog(DIALOG_PREFERENCES)
        .width(820.0)
        .padding(0.0)
        .children(|ui| {
            ui.row()
                .w_fill()
                .h(height)
                .gap(0)
                .rounded_lg()
                .overflow_hidden()
                .children(|ui| {
                    ui.column()
                        .w(184)
                        .h_fill()
                        .p(10)
                        .gap(10)
                        .bg(theme.background)
                        .children(|ui| {
                            ui.text_input(query)
                                .placeholder(t!("prefs-search"))
                                .icon(IconName::Search)
                                .clearable()
                                .w_fill();
                            ui.scroll().fill().gap(4).children(|ui| {
                                for (category, label, icon, _) in categories() {
                                    ui.key(category as u8, |ui| {
                                        if ui
                                            .sidebar_item(page, category, label)
                                            .icon(icon)
                                            .changed()
                                        {
                                            query.clear();
                                        }
                                    });
                                }
                            });
                            ui.text(format!("Shelly {}", env!("CARGO_PKG_VERSION")))
                                .text_sm()
                                .muted();
                        });
                    ui.column().fill().gap(0).children(|ui| {
                        let title = if query.trim().is_empty() {
                            categories().into_iter().find(|c| c.0 == *page).unwrap().1
                        } else {
                            t!("prefs-search-results").to_string()
                        };
                        ui.row()
                            .w_fill()
                            .h(46)
                            .px(20)
                            .gap(8)
                            .items_center()
                            .children(|ui| {
                                ui.text(t!("prefs-title")).muted();
                                ui.text("›").muted();
                                ui.text(title).font_medium();
                                ui.spacer();
                                if ui
                                    .button(t!("prefs-close"))
                                    .icon(IconName::Close)
                                    .icon_only()
                                    .ghost()
                                    .tooltip(t!("prefs-close").to_string())
                                    .clicked()
                                {
                                    ui.close_dialog(DIALOG_PREFERENCES);
                                }
                            });
                        ui.key((*page as u8, query.clone()), |ui| {
                            ui.scroll().fill().px(20).pb(20).gap(20).children(|ui| {
                                let needle = query.trim().to_lowercase();
                                let mut count = 0;
                                for (category, label, _, keywords) in categories() {
                                    if needle.is_empty() {
                                        if category != *page {
                                            continue;
                                        }
                                    } else if !format!("{label} {keywords}")
                                        .to_lowercase()
                                        .contains(&needle)
                                    {
                                        continue;
                                    }
                                    count += 1;
                                    ui.key(category as u8, |ui| {
                                        if !needle.is_empty() {
                                            ui.text(label).font_semibold();
                                        }
                                        content(
                                            ui,
                                            category,
                                            prefs,
                                            startup,
                                            busy,
                                            update_status,
                                            snippets,
                                            snippet_form,
                                            actions,
                                        );
                                    });
                                }
                                if count == 0 {
                                    ui.text(t!("prefs-search-empty")).muted();
                                }
                            });
                        });
                    });
                });
        });
}

fn group(ui: &mut Ui<'_>, title: impl std::fmt::Display, body: impl FnOnce(&mut Ui<'_>)) {
    let theme = ui.theme();
    ui.column().w_fill().gap(8).children(|ui| {
        ui.text(title).text_sm().muted();
        ui.column()
            .w_fill()
            .rounded_lg()
            .p(14)
            .gap(16)
            .bg(theme.background)
            .children(body);
    });
}
fn row(
    ui: &mut Ui<'_>,
    label: impl std::fmt::Display,
    note: Option<String>,
    control: impl FnOnce(&mut Ui<'_>),
) {
    ui.row().w_fill().gap(16).items_center().children(|ui| {
        ui.column().w_fill().gap(4).children(|ui| {
            ui.text(label).w_fill();
            if let Some(note) = note {
                ui.text(note).text_sm().muted().w_fill();
            }
        });
        control(ui);
    });
}
fn render_snippets(
    ui: &mut Ui<'_>,
    snippets: &mut Vec<SnippetItem>,
    form: &mut SnippetFormState,
    actions: &mut ModalActions,
) {
    group(ui, t!("prefs-command-snippets"), |ui| {
        ui.text(t!("snippets-note")).w_fill().text_sm().muted();
        if ui.button(t!("snippets-add")).icon(IconName::Plus).clicked() {
            form.clear();
        }
        ui.scroll().h(190).w_fill().gap(6).children(|ui| {
            for item in snippets.iter() {
                ui.key(&item.id, |ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.column().fill().gap(2).children(|ui| {
                            ui.text(crate::i18n::translate_snippet(&item.id, &item.label))
                                .text_sm()
                                .font_medium()
                                .truncate();
                            ui.text(&item.command).mono().text_sm().muted().truncate();
                        });
                        if ui.button(t!("snippets-edit")).small().clicked() {
                            form.editing_id = Some(item.id.clone());
                            form.label = item.label.clone();
                            form.command = item.command.clone();
                        }
                        if ui.button(t!("snippets-delete")).small().clicked() {
                            actions.request_remove_snippet = Some(item.id.clone());
                        }
                    });
                });
            }
        });
    });
    group(ui, t!("snippets-form-title"), |ui| {
        row(ui, t!("snippets-label"), None, |ui| {
            ui.text_input(&mut form.label)
                .placeholder(t!("snippets-label-placeholder"))
                .w(240);
        });
        row(ui, t!("snippets-command"), None, |ui| {
            ui.text_input(&mut form.command)
                .placeholder(t!("snippets-command-placeholder"))
                .w(360);
        });
        ui.row().w_fill().justify_end().gap(8).children(|ui| {
            if ui.button(t!("snippets-cancel")).clicked() {
                form.clear();
            }
            let can_save = !form.label.trim().is_empty() && !form.command.trim().is_empty();
            if ui
                .button(t!("snippets-save"))
                .primary()
                .disabled(!can_save)
                .clicked()
            {
                let id = form
                    .editing_id
                    .clone()
                    .unwrap_or_else(|| format!("custom-{}", uuid::Uuid::new_v4()));
                let item = SnippetItem {
                    id: id.clone(),
                    label: form.label.trim().to_string(),
                    command: form.command.clone(),
                };
                if let Some(existing) = snippets.iter_mut().find(|existing| existing.id == id) {
                    *existing = item;
                } else {
                    snippets.push(item);
                }
                actions.snippets_changed = true;
                form.clear();
            }
        });
    });
}

fn content(
    ui: &mut Ui<'_>,
    page: PrefsTab,
    prefs: &mut UserPreferences,
    startup: bool,
    busy: bool,
    update_status: &crate::updates::Status,
    snippets: &mut Vec<SnippetItem>,
    snippet_form: &mut SnippetFormState,
    actions: &mut ModalActions,
) {
    match page {
        PrefsTab::General => {
            group(ui, t!("prefs-language"), |ui| {
                row(ui, t!("prefs-language"), None, |ui| {
                    if ui
                        .select(
                            &mut prefs.language,
                            &[
                                (AppLanguage::ZhCn, "简体中文"),
                                (AppLanguage::EnUs, "English"),
                            ],
                        )
                        .w(136)
                        .changed()
                    {
                        actions.prefs_changed = true;
                    }
                })
            });
            group(ui, t!("prefs-startup-group"), |ui| {
                row(
                    ui,
                    t!("prefs-startup"),
                    Some(t!("prefs-startup-note").to_string()),
                    |ui| {
                        let mut enabled = startup;
                        if ui
                            .switch(&mut enabled, "")
                            .disabled(busy || !cfg!(windows))
                            .changed()
                        {
                            actions.startup = Some(enabled);
                        }
                    },
                );
                row(
                    ui,
                    t!("prefs-close-tray"),
                    Some(t!("prefs-close-tray-note").to_string()),
                    |ui| {
                        if ui
                            .switch(&mut prefs.close_to_tray, "")
                            .disabled(!cfg!(windows))
                            .changed()
                        {
                            actions.prefs_changed = true;
                        }
                    },
                );
            });
            group(ui, t!("prefs-exit-group"), |ui| {
                row(
                    ui,
                    t!("tray-quit"),
                    Some(t!("prefs-exit-note").to_string()),
                    |ui| {
                        if ui.button(t!("tray-quit")).clicked() {
                            actions.quit = true;
                        }
                    },
                )
            });
        }
        PrefsTab::Appearance => {
            group(ui, t!("prefs-appearance"), |ui| {
                row(
                    ui,
                    t!("prefs-appearance-mode"),
                    Some(t!("prefs-appearance-mode-note").to_string()),
                    |ui| {
                        let options = [
                            (
                                AppearanceSetting::System,
                                t!("prefs-follow-system").to_string(),
                            ),
                            (AppearanceSetting::Light, t!("prefs-mode-light").to_string()),
                            (AppearanceSetting::Dark, t!("prefs-mode-dark").to_string()),
                        ];
                        if ui
                            .select(&mut prefs.appearance_setting, &options)
                            .w(180)
                            .changed()
                        {
                            actions.prefs_changed = true;
                        }
                    },
                );
            });
            let light: Vec<_> = AppearanceMode::all()
                .iter()
                .copied()
                .filter(|theme| !theme.is_dark())
                .collect();
            let dark: Vec<_> = AppearanceMode::all()
                .iter()
                .copied()
                .filter(|theme| theme.is_dark())
                .collect();
            theme_group(
                ui,
                t!("prefs-light-themes").to_string(),
                &light,
                prefs,
                false,
                actions,
            );
            theme_group(
                ui,
                t!("prefs-dark-themes").to_string(),
                &dark,
                prefs,
                true,
                actions,
            );
            group(ui, t!("prefs-theme-group"), |ui| {
                let is_dark_ui = ui.theme().is_dark();
                row(
                    ui,
                    t!("prefs-terminal-surface"),
                    Some(t!("prefs-terminal-surface-note").to_string()),
                    |ui| {
                        let options = [
                            (TerminalTone::Ink, t!("prefs-ink-shell").to_string()),
                            (TerminalTone::Paper, t!("prefs-paper-shell").to_string()),
                        ];
                        if ui
                            .select(&mut prefs.terminal_tone, &options)
                            .w(136)
                            .disabled(is_dark_ui)
                            .changed()
                        {
                            actions.prefs_changed = true;
                        }
                    },
                );
            });
            group(ui, t!("prefs-layout-group"), |ui| {
                row(
                    ui,
                    t!("prefs-compact"),
                    Some(t!("prefs-compact-note").to_string()),
                    |ui| {
                        if ui.switch(&mut prefs.compact, "").changed() {
                            actions.prefs_changed = true;
                        }
                    },
                )
            });
        }
        PrefsTab::Terminal => {
            group(ui, t!("history-title"), |ui| {
                row(
                    ui,
                    t!("history-enable"),
                    Some(t!("history-note").to_string()),
                    |ui| {
                        if ui.switch(&mut prefs.history_enabled, "").changed() {
                            actions.prefs_changed = true;
                        }
                    },
                );
                row(ui, t!("history-rows"), None, |ui| {
                    if ui
                        .number_input(&mut prefs.history_rows, 1..=12)
                        .w(136)
                        .changed()
                    {
                        actions.prefs_changed = true;
                    }
                });
                row(
                    ui,
                    t!("history-clear-title"),
                    Some(t!("history-clear-note").to_string()),
                    |ui| {
                        if ui
                            .button(t!("history-clear"))
                            .icon(IconName::Trash)
                            .clicked()
                        {
                            ui.open_dialog(super::modals::DIALOG_CLEAR_HISTORY);
                        }
                    },
                );
            });
            group(ui, t!("prefs-terminal-group"), |ui| {
                row(
                    ui,
                    t!("prefs-mono-size"),
                    Some("Cascadia Mono / Consolas".into()),
                    |ui| {
                        if ui
                            .select(
                                &mut prefs.terminal_font_size,
                                &[
                                    (12u32, "12 px"),
                                    (13, "13 px"),
                                    (14, "14 px"),
                                    (15, "15 px"),
                                ],
                            )
                            .w(136)
                            .changed()
                        {
                            actions.prefs_changed = true;
                        }
                    },
                );
                row(ui, t!("prefs-cursor-shape"), None, |ui| {
                    let options = [
                        (CursorStyle::Block, t!("prefs-cursor-block").to_string()),
                        (CursorStyle::Bar, t!("prefs-cursor-bar").to_string()),
                        (
                            CursorStyle::Underline,
                            t!("prefs-cursor-underline").to_string(),
                        ),
                    ];
                    if ui
                        .select(&mut prefs.cursor_style, &options)
                        .w(136)
                        .changed()
                    {
                        actions.prefs_changed = true;
                    }
                });
            });
        }
        PrefsTab::Connections => {
            group(ui, "SSH Config", |ui| {
                ui.text(t!("prefs-import-note")).w_fill().text_sm().muted();
                if ui.button(t!("host-import-config")).clicked() {
                    actions.import_ssh_config = true;
                }
            });
            group(ui, t!("vault-title"), |ui| {
                ui.text(t!("prefs-vault-note")).w_fill().text_sm().muted();
                ui.row().gap(8).children(|ui| {
                    if ui.button(t!("vault-master-password")).clicked() {
                        actions.vault_action = Some(0);
                    }
                    if ui.button(t!("vault-use-dpapi")).clicked() {
                        actions.vault_action = Some(1);
                    }
                });
                ui.row().gap(8).children(|ui| {
                    if ui.button(t!("vault-lock")).clicked() {
                        actions.vault_action = Some(2);
                    }
                    if ui.button(t!("vault-unlock")).clicked() {
                        actions.vault_action = Some(3);
                    }
                });
            });
        }
        PrefsTab::Mcp => {
            group(ui, t!("prefs-mcp-local"), |ui| {
                ui.text(t!("prefs-mcp-description")).w_fill();
                ui.text("shelly.exe --mcp").mono().w_fill();
                ui.text(t!("prefs-mcp-profile")).w_fill().text_sm().muted();
                if ui
                    .button(t!("prefs-mcp-copy"))
                    .icon(IconName::Copy)
                    .clicked()
                {
                    ui.copy_text(t!("prefs-mcp-agent-guide").to_string());
                    ui.toast(t!("toast-copied")).success();
                }
            });
            group(ui, t!("prefs-mcp-tools"), |ui| {
                for tool in [
                    "list_connections",
                    "connect",
                    "execute_command",
                    "get_job_status",
                    "disconnect",
                ] {
                    ui.text(tool).mono().text_sm();
                }
                ui.text(t!("prefs-mcp-permissions"))
                    .w_fill()
                    .text_sm()
                    .muted();
            });
        }
        PrefsTab::Snippets => render_snippets(ui, snippets, snippet_form, actions),
        PrefsTab::Shortcuts => group(ui, t!("prefs-shortcuts-group"), |ui| {
            for (desc, shortcut) in [
                (t!("prefs-sc-quick").to_string(), Shortcut::command('k')),
                (t!("prefs-sc-rail").to_string(), Shortcut::command('\\')),
                (t!("prefs-sc-split").to_string(), Shortcut::command('d')),
                (t!("prefs-sc-files").to_string(), Shortcut::command('e')),
                (t!("prefs-sc-ide").to_string(), Shortcut::command('i')),
                (t!("prefs-sc-save").to_string(), Shortcut::command('s')),
                (t!("prefs-sc-clear").to_string(), Shortcut::command('l')),
                (t!("prefs-title").to_string(), Shortcut::command(',')),
            ] {
                row(ui, desc, None, |ui| {
                    ui.kbd(shortcut);
                });
            }
        }),
        PrefsTab::About => group(ui, "Shelly", |ui| {
            ui.text(format!("Shelly {}", env!("CARGO_PKG_VERSION")))
                .font_semibold();
            ui.text(t!("prefs-about-description")).w_fill();
            ui.text("Rust · CPUI · Winc").muted();
            ui.text("GPL-3.0-only").mono();
            ui.text(t!("prefs-about-source")).w_fill().text_sm().muted();
            row(
                ui,
                t!("updates-auto-check"),
                Some(t!("updates-auto-check-note").to_string()),
                |ui| {
                    if ui.switch(&mut prefs.auto_check_updates, "").changed() {
                        actions.prefs_changed = true;
                        actions.auto_check_updates_changed = Some(prefs.auto_check_updates);
                    }
                },
            );
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                if ui
                    .button(t!("updates-check"))
                    .icon(IconName::Refresh)
                    .disabled(matches!(update_status, crate::updates::Status::Checking))
                    .clicked()
                {
                    actions.check_updates = true;
                }
                match update_status {
                    crate::updates::Status::Idle => {
                        ui.text(t!("updates-idle")).text_sm().muted();
                    }
                    crate::updates::Status::Checking => {
                        ui.text(t!("updates-checking")).text_sm().muted();
                    }
                    crate::updates::Status::Current { version } => {
                        ui.text(t!("updates-current", version = version))
                            .text_sm()
                            .muted();
                    }
                    crate::updates::Status::Available { version, url } => {
                        ui.text(t!("updates-available", version = version))
                            .text_sm()
                            .font_medium();
                        if ui
                            .button(t!("updates-open-release"))
                            .ghost()
                            .small()
                            .clicked()
                        {
                            actions.open_release_url = Some(url.clone());
                        }
                    }
                    crate::updates::Status::Failed => {
                        ui.text(t!("updates-failed")).text_sm().muted();
                    }
                }
            });
            ui.text(t!("updates-download-note"))
                .w_fill()
                .text_sm()
                .muted();
        }),
    }
}
