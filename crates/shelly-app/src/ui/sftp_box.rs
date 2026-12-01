//! SFTP / Remote Explorer 文件树面板 (`SftpBox`)：
//! - Classic 模式下位于最右侧（`width: 224`，纯白浮起卡片 + 阴影，顶栏带核心 `[IDE]` 变幻入口按钮）；
//! - Remote IDE 模式下移入左侧第二列（`width: 212`，静音暖灰底色，充当远程代码资源管理器）。
//! 两种形态共享同一份 `selected_file_id` 与 CPUI 虚拟化 `ui.tree()` 展开状态，切换瞬间零延迟！

use cpui::{IconName, TreeUi, Ui, t};
use shelly_domain::{HostProfile, RemoteFile};

#[derive(Debug, Default)]
pub struct SftpActions {
    pub list_directories: Vec<String>,
    pub refresh: bool,
    pub parent: bool,
    pub new_directory: bool,
    pub rename: Option<String>,
    pub remove: Option<String>,
    pub copy_path: Option<String>,
    pub enter_ide_mode: bool,
    pub exit_ide_mode: bool,
    pub close_panel: bool,
    pub open_file_in_ide: Option<String>,
    pub cat_in_terminal: Option<String>,
    pub new_file: bool,
    pub upload_file: bool,
    pub download_file: Option<String>,
}

pub fn render_sftp_box(
    ui: &mut Ui<'_>,
    host: Option<&HostProfile>,
    files: &[RemoteFile],
    selected_file_id: &mut Option<String>,
    is_ide_mode: bool,
    session_id: &str,
    root: &str,
    busy: bool,
    error: Option<&str>,
    transfers: &[crate::files::Transfer],
    expanded: &std::collections::HashSet<String>,
    tree_epoch: u64,
) -> SftpActions {
    let mut actions = SftpActions::default();
    let Some(host) = host else {
        return actions;
    };
    let theme = ui.theme();
    let width = if is_ide_mode { 220.0 } else { 228.0 };
    let bg = if is_ide_mode {
        theme.muted
    } else {
        theme.surface
    };

    let panel = ui
        .column()
        .w(width)
        .h_fill()
        .p(8)
        .gap(8)
        .rounded_lg()
        .bg(bg)
        .when(!is_ide_mode, |c| c.shadow_md());

    panel.children(|ui| {
        // 1. 面板顶栏（含 IDE 模式变幻入口！）
        ui.row()
            .w_fill()
            .pl(6)
            .pr(2)
            .justify_between()
            .items_center()
            .children(|ui| {
                ui.row().gap(6).items_center().children(|ui| {
                    let heading = if is_ide_mode {
                        t!("files-explorer")
                    } else {
                        t!("files-title")
                    };
                    ui.text(heading).text_sm().font_semibold().truncate();
                    if is_ide_mode {
                        ui.row()
                            .px(5)
                            .py(1)
                            .rounded_sm()
                            .bg(theme.surface)
                            .children(|ui| {
                                ui.text(t!("common-remote")).text_sm().mono().muted();
                            });
                    }
                });

                ui.row().gap(3).items_center().children(|ui| {
                    if !is_ide_mode {
                        // 核心亮点：一键变幻为类 VS Code Remote IDE 模式！
                        if ui
                            .button("IDE")
                            .icon(IconName::Code)
                            .outline()
                            .small()
                            .tooltip(t!("title-remote-ide"))
                            .clicked()
                        {
                            actions.enter_ide_mode = true;
                        }
                    } else {
                        if ui
                            .button(t!("title-exit-ide"))
                            .icon(IconName::ArrowLeftRight)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(t!("title-exit-ide"))
                            .clicked()
                        {
                            actions.exit_ide_mode = true;
                        }
                        if ui
                            .button(t!("files-new-file"))
                            .icon(IconName::FilePlus)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(t!("files-new-file"))
                            .clicked()
                        {
                            actions.new_file = true;
                        }
                    }

                    if ui
                        .button(t!("common-upload"))
                        .icon(IconName::Upload)
                        .ghost()
                        .small()
                        .icon_only()
                        .tooltip(t!("common-upload"))
                        .clicked()
                    {
                        actions.upload_file = true;
                    }

                    if !is_ide_mode
                        && ui
                            .button(t!("files-close"))
                            .icon(IconName::Close)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(t!("files-close"))
                            .clicked()
                    {
                        actions.close_panel = true;
                    }
                });
            });

        ui.row().w_fill().gap(4).items_center().children(|ui| {
            if busy {
                ui.text(t!("files-loading")).text_sm().muted();
            } else {
                ui.text(root).text_sm().mono().muted().truncate();
            }
            if ui.button(t!("files-refresh")).ghost().small().clicked() {
                actions.refresh = true;
            }
            if ui.button("..").ghost().small().clicked() {
                actions.parent = true;
            }
        });
        ui.row().gap(4).children(|ui| {
            if ui.button(t!("files-new-file")).ghost().small().clicked() {
                actions.new_file = true;
            }
            if ui
                .button(t!("files-new-directory"))
                .ghost()
                .small()
                .clicked()
            {
                actions.new_directory = true;
            }
        });
        if let Some(error) = error {
            ui.text(error).text_sm().muted();
        }
        // 2. CPUI 原生虚拟化文件树 (`ui.tree`)
        ui.scroll().fill().children(|ui| {
            ui.key((session_id, tree_epoch), |ui| {
                ui.tree(selected_file_id).children(|tree| {
                    for node in files {
                        render_tree_node(tree, node, is_ide_mode, expanded, &mut actions);
                    }
                });
            });
        });

        if let Some(id) = selected_file_id.as_deref()
            && let Some((node, _)) = shelly_domain::find_remote_file(files, id, "")
        {
            ui.text(&node.permissions).text_sm().mono().muted();
            ui.text(&node.modified).text_sm().muted();
        }

        if !transfers.is_empty() {
            ui.scroll().h(88).children(|ui| {
                for transfer in transfers.iter().rev() {
                    ui.key(transfer.id, |ui| {
                        if transfer.result.is_none() && transfer.total > 0 {
                            ui.progress(transfer.done as f64 / transfer.total as f64);
                        }
                        ui.row().gap(3).items_center().children(|ui| {
                            ui.text(&transfer.name).text_sm().truncate();
                            match &transfer.result {
                                Some(Ok(())) => {
                                    ui.text("✓").text_sm();
                                }
                                Some(Err(_)) => {
                                    ui.text(t!("files-transfer-failed")).text_sm();
                                }
                                None => {
                                    if ui.button("×").ghost().small().clicked() {
                                        transfer.cancel.cancel();
                                    }
                                }
                            }
                        });
                        ui.text(format!(
                            "{} / {}",
                            shelly_domain::format_size(transfer.done),
                            shelly_domain::format_size(transfer.total)
                        ))
                        .text_sm()
                        .mono()
                        .muted();
                    });
                }
            });
        }
        // 3. 底部主机与协议胶囊状态条
        let pill_bg = if is_ide_mode {
            theme.surface
        } else {
            theme.muted
        };
        ui.row()
            .w_fill()
            .px(8)
            .py(5)
            .rounded(theme.radius)
            .bg(pill_bg)
            .justify_between()
            .items_center()
            .children(|ui| {
                ui.text(&host.alias).text_sm().muted().truncate();
                let proto = if host.sftp_sudo {
                    "SFTP · sudo".into()
                } else if is_ide_mode {
                    format!("SSH {}", t!("common-remote"))
                } else {
                    "SFTP".to_string()
                };
                ui.text(proto).text_sm().mono().muted();
            });
    });

    actions
}

fn render_tree_node<'a>(
    tree: &mut TreeUi<'_, 'a, String>,
    node: &RemoteFile,
    is_ide_mode: bool,
    expanded: &std::collections::HashSet<String>,
    actions: &mut SftpActions,
) {
    let icon = file_icon(node);
    let default_open =
        expanded.contains(&node.id) || matches!(node.id.as_str(), "f-srv" | "m-proj");

    if node.is_dir() {
        let response = tree
            .item(node.id.clone(), &node.name)
            .icon(icon)
            .default_open(default_open)
            .children(|sub| {
                actions.list_directories.push(node.id.clone());
                for child in &node.children {
                    render_tree_node(sub, child, is_ide_mode, expanded, actions);
                }
            });
        tree.ui().context_menu(&response).children(|ui| {
            if ui.menu_item(t!("files-cd")).clicked() {
                actions.cat_in_terminal =
                    Some(format!("cd -- {}", shelly_domain::shell_quote(&node.id)));
            }
            mutation_menu(ui, &node.id, actions);
        });
    } else {
        let label = match &node.size {
            Some(sz) if !is_ide_mode => format!("{}  ({sz})", node.name),
            _ => node.name.clone(),
        };
        let resp = tree.item(node.id.clone(), label).icon(icon).show();

        // IDE 模式下单击即切换编辑文件；Classic 模式下双击文件直接变幻进入 IDE 打开该文件！
        if is_ide_mode && (resp.changed() || resp.clicked()) {
            actions.open_file_in_ide = Some(node.id.clone());
        } else if !is_ide_mode && resp.submitted() {
            actions.open_file_in_ide = Some(node.id.clone());
            actions.enter_ide_mode = true;
        }

        let file_id = node.id.clone();
        tree.ui().context_menu(&resp).children(|ui| {
            if ui
                .menu_item(t!("menu-open-editor"))
                .icon(IconName::Code)
                .clicked()
            {
                actions.open_file_in_ide = Some(file_id.clone());
                actions.enter_ide_mode = true;
            }
            if ui
                .menu_item(t!("menu-open-terminal"))
                .icon(IconName::Terminal)
                .clicked()
            {
                actions.cat_in_terminal =
                    Some(format!("cat -- {}", shelly_domain::shell_quote(&file_id)));
            }
            ui.menu_separator();
            if ui
                .menu_item(t!("common-download"))
                .icon(IconName::Download)
                .clicked()
            {
                actions.download_file = Some(file_id.clone());
            }
            mutation_menu(ui, &file_id, actions);
        });
    }
}

fn mutation_menu(ui: &mut Ui<'_>, path: &str, actions: &mut SftpActions) {
    if ui.menu_item(t!("files-copy-path")).clicked() {
        actions.copy_path = Some(path.into());
    }
    ui.menu_separator();
    if ui.menu_item(t!("files-rename")).clicked() {
        actions.rename = Some(path.into());
    }
    if ui.menu_item(t!("files-delete")).clicked() {
        actions.remove = Some(path.into());
    }
}

fn file_icon(node: &RemoteFile) -> IconName {
    if node.is_dir() {
        return IconName::Folder;
    }
    let lower = node.name.to_ascii_lowercase();
    if lower.contains("compose") || lower.contains("dockerfile") {
        IconName::FileDocker
    } else if lower.ends_with(".sh") || lower.ends_with(".bash") {
        IconName::FileShell
    } else if lower.starts_with(".env") || lower.ends_with(".key") {
        IconName::FileKey
    } else if lower.ends_with(".json") {
        IconName::FileJson
    } else if lower.ends_with(".md") {
        IconName::FileMarkdown
    } else if lower.ends_with(".conf") || lower.ends_with(".toml") || lower.ends_with(".yaml") {
        IconName::FileConfig
    } else if lower.ends_with(".rs") || lower.ends_with(".py") || lower.ends_with(".ts") {
        IconName::FileCode
    } else if lower.ends_with(".log") || lower.ends_with(".txt") {
        IconName::FileText
    } else {
        IconName::FileBinary
    }
}
