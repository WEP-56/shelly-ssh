//! 左侧设备/主机栏 (`HostRail`)：
//! 在 Classic 终端模式与 Remote IDE 模式下始终保持在最左列不变（“原左侧设备栏不变”）。

use cpui::{IconName, Rect, Style, Ui, t};
use shelly_domain::{HostProfile, HostStatus};

use crate::i18n::translate_group;

#[derive(Debug, Default)]
pub struct HostRailActions {
    /// `(host_id, force_new_tab)`
    pub connect_host: Option<(String, bool)>,
    pub new_host: bool,
    pub edit_host: Option<String>,
    pub duplicate_host: Option<String>,
    pub remove_host: Option<String>,
}

pub fn render_host_rail(
    ui: &mut Ui<'_>,
    hosts: &[HostProfile],
    filter_query: &mut String,
    selected_host_id: &str,
    active_session_host_ids: &[String],
) -> HostRailActions {
    let mut actions = HostRailActions::default();
    let theme = ui.theme();

    ui.column()
        .w_fill()
        .h_fill()
        .p(8)
        .gap(8)
        .rounded_lg()
        .bg(theme.muted)
        .children(|ui| {
            // 1. 顶部筛选输入框（带搜索图标与一键清空按钮）
            ui.row()
                .w_fill()
                .rounded(theme.radius)
                .bg(theme.surface)
                .shadow_sm()
                .children(|ui| {
                    ui.text_input(filter_query)
                        .placeholder(t!("rail-filter"))
                        .icon(IconName::Search)
                        .clearable()
                        .small();
                });

            // 2. 按分组聚合主机列表
            let q = filter_query.trim().to_lowercase();
            let mut groups: Vec<(String, Vec<&HostProfile>)> = Vec::new();
            for host in hosts {
                let matched = q.is_empty()
                    || host.alias.to_lowercase().contains(&q)
                    || host.hostname.to_lowercase().contains(&q)
                    || host.group.to_lowercase().contains(&q);
                if !matched {
                    continue;
                }
                if let Some((_, list)) = groups.iter_mut().find(|(g, _)| g == &host.group) {
                    list.push(host);
                } else {
                    groups.push((host.group.clone(), vec![host]));
                }
            }

            ui.scroll().fill().gap(2).children(|ui| {
                if groups.is_empty() {
                    ui.column().w_fill().py(20).items_center().children(|ui| {
                        ui.text(t!("rail-empty")).text_sm().muted();
                    });
                }

                for (group_name, items) in groups {
                    ui.key(&group_name, |ui| {
                        ui.sidebar_label(translate_group(&group_name));
                        for host in items {
                            let is_selected = host.id == selected_host_id;
                            let is_live = active_session_host_ids.iter().any(|id| id == &host.id);
                            let host_id = host.id.clone();

                            ui.key(&host.id, |ui| {
                                let dot_color = if is_live {
                                    theme.success
                                } else if host.status == HostStatus::Online {
                                    theme.foreground.alpha(0.55)
                                } else {
                                    theme.muted_foreground.alpha(0.30)
                                };

                                let mut row_style = Style::row()
                                    .w_fill()
                                    .h(theme.row_height)
                                    .px(8)
                                    .gap(8)
                                    .rounded(theme.radius_sm + 1.0)
                                    .items_center();
                                if is_selected {
                                    row_style =
                                        row_style.bg(theme.surface).shadow(4, 1, theme.shadow);
                                }

                                let (_, row_resp) = ui
                                    .container(row_style)
                                    .hover(|s| {
                                        if is_selected {
                                            s
                                        } else {
                                            s.bg(theme.secondary)
                                        }
                                    })
                                    .children_with_response(|ui| {
                                        ui.canvas(6, 6).paint(move |p| {
                                            p.rounded(
                                                Rect::new(0.0, 0.0, 6.0, 6.0),
                                                3.0,
                                                dot_color,
                                            );
                                        });
                                        let name = ui.text(&host.alias).w_fill().truncate();
                                        if is_selected {
                                            name.font_medium().text_color(theme.foreground);
                                        } else {
                                            name.text_color(theme.foreground);
                                        }
                                        if is_live {
                                            ui.canvas(5, 5).paint(|p| {
                                                p.rounded(
                                                    Rect::new(0.0, 0.0, 5.0, 5.0),
                                                    2.5,
                                                    p.theme().muted_foreground.alpha(0.65),
                                                );
                                            });
                                        }
                                    });

                                if row_resp.double_clicked() {
                                    actions.connect_host = Some((host_id.clone(), true));
                                } else if row_resp.clicked() {
                                    actions.connect_host = Some((host_id.clone(), false));
                                }

                                // 主机右键菜单
                                ui.context_menu(&row_resp).children(|ui| {
                                    if ui
                                        .menu_item(t!("menu-new-tab"))
                                        .icon(IconName::Terminal)
                                        .clicked()
                                    {
                                        actions.connect_host = Some((host_id.clone(), true));
                                    }
                                    if ui
                                        .menu_item(t!("menu-edit-host"))
                                        .icon(IconName::Edit)
                                        .clicked()
                                    {
                                        actions.edit_host = Some(host_id.clone());
                                    }
                                    if ui
                                        .menu_item(t!("menu-duplicate"))
                                        .icon(IconName::Copy)
                                        .clicked()
                                    {
                                        actions.duplicate_host = Some(host_id.clone());
                                    }
                                    ui.menu_separator();
                                    if ui
                                        .menu_item(t!("menu-remove"))
                                        .icon(IconName::Trash)
                                        .danger()
                                        .clicked()
                                    {
                                        actions.remove_host = Some(host_id.clone());
                                    }
                                });
                            });
                        }
                    });
                }
            });

            // 3. 底部新建主机按钮
            let (_, new_btn) = ui
                .row()
                .w_fill()
                .h(theme.control_height_sm + 2.0)
                .rounded(theme.radius)
                .bg(theme.surface)
                .shadow_sm()
                .hover(|s| s.bg(theme.secondary))
                .center()
                .gap(5)
                .children_with_response(|ui| {
                    ui.icon(IconName::Plus)
                        .size(13)
                        .text_color(theme.foreground);
                    ui.text(t!("rail-new-host")).text_sm().font_medium();
                });
            if new_btn.clicked() {
                actions.new_host = true;
            }
        });

    actions
}
