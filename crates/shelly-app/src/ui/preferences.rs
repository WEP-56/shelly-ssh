//! Winc-inspired category rail and grouped cards, built with CPUI controls.
use super::modals::{DIALOG_PREFERENCES, ModalActions, PrefsTab};
use cpui::{IconName, Shortcut, Ui, t};
use shelly_domain::{AppLanguage, AppearanceMode, CursorStyle, TerminalTone, UserPreferences};

fn categories() -> [(PrefsTab, String, IconName, String); 7] {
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
                "{} {} {} {}",
                t!("prefs-paper"),
                t!("prefs-obsidian"),
                t!("prefs-compact"),
                t!("prefs-terminal-surface")
            ),
        ),
        (
            PrefsTab::Terminal,
            t!("prefs-tab-terminal").to_string(),
            IconName::Terminal,
            format!("{} {}", t!("prefs-mono-size"), t!("prefs-cursor-shape")),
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
            PrefsTab::About,
            t!("prefs-about").to_string(),
            IconName::Info,
            "Shelly GPL 0.1.0 CPUI Rust".into(),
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
                                        content(ui, category, prefs, startup, busy, actions);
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
fn content(
    ui: &mut Ui<'_>,
    page: PrefsTab,
    prefs: &mut UserPreferences,
    startup: bool,
    busy: bool,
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
            group(ui, t!("prefs-theme-group"), |ui| {
                row(
                    ui,
                    t!("prefs-appearance"),
                    Some(t!("prefs-appearance-note").to_string()),
                    |ui| {
                        let options = [
                            (AppearanceMode::Paper, t!("prefs-paper").to_string()),
                            (AppearanceMode::Obsidian, t!("prefs-obsidian").to_string()),
                        ];
                        if ui.select(&mut prefs.appearance, &options).w(136).changed() {
                            actions.prefs_changed = true;
                        }
                    },
                );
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
                            .disabled(prefs.appearance == AppearanceMode::Obsidian)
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
        PrefsTab::Terminal => group(ui, t!("prefs-terminal-group"), |ui| {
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
        }),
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
        }),
    }
}
