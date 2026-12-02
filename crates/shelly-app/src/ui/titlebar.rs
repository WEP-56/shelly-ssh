//! Windows 一体化自绘顶栏 (`NativeTitlebar`)：
//! - 左侧：应用图标、侧栏开关、滑动胶囊式会话标签栏（带连接指示点与关闭 `×`）、快速连接 `+`
//! - 右侧：搜索、终端分屏、SFTP 文件栏、Remote IDE 变幻按钮、Snippets 命令浮层、偏好设置、以及 Windows 最小化/最大化/关闭三键
//! - 每帧自动收集所有交互元素的 `Rect` 交给 `shelly_win32::WindowHitTest`，其余空白区域自动成为系统原生 `HTCAPTION` 拖拽与吸附区！

use cpui::{Align, Bitmap, Color, IconName, Rect, Style, Ui, t};
use shelly_domain::SnippetItem;
use shelly_terminal::{ConnectionState, SessionTab};

use crate::i18n::translate_snippet;

pub const TITLEBAR_HEIGHT: f32 = 38.0;

#[derive(Debug, Default)]
pub struct TitlebarActions {
    pub toggle_sidebar: bool,
    pub select_session: Option<String>,
    pub close_session: Option<String>,
    pub open_palette: bool,
    pub toggle_split: bool,
    pub toggle_sftp: bool,
    pub toggle_ide_mode: bool,
    pub run_snippet: Option<String>,
    pub open_preferences: bool,
    pub minimize: bool,
    pub toggle_maximize: bool,
    pub close_window: bool,
}

pub struct TitlebarProps<'a> {
    pub app_icon: Option<&'a Bitmap>,
    pub sessions: &'a [SessionTab],
    pub active_session_id: &'a str,
    pub sidebar_open: bool,
    pub sftp_open: bool,
    pub split_active: bool,
    pub ide_mode: bool,
    pub snippets: &'a [SnippetItem],
}

pub fn render_titlebar(
    ui: &mut Ui<'_>,
    props: TitlebarProps<'_>,
    client_rects: &mut Vec<Rect>,
) -> TitlebarActions {
    let mut actions = TitlebarActions::default();
    let theme = ui.theme();
    let is_maximized = ui.is_maximized();

    ui.row()
        .w_fill()
        .h(TITLEBAR_HEIGHT)
        .pl(10)
        .pr(0)
        .justify_between()
        .items_center()
        .bg(theme.background)
        .children(|ui| {
            // ================= 左侧：图标 + 侧栏切换 + 会话胶囊标签栏 + 新建按钮 =================
            ui.row().gap(6).items_center().children(|ui| {
                // 1. 应用图标徽标
                if let Some(icon) = props.app_icon {
                    let (_, icon_box) = ui
                        .row()
                        .size(20, 20)
                        .rounded(5)
                        .overflow_hidden()
                        .center()
                        .children_with_response(|ui| {
                            ui.image(icon).w(20).h(20);
                        });
                    let _ = icon_box; // 图标留给系统标题栏区域，方便左上角拖动
                } else {
                    ui.row()
                        .size(18, 18)
                        .rounded(5)
                        .bg(theme.accent)
                        .center()
                        .children(|ui| {
                            ui.icon(IconName::Terminal)
                                .size(11)
                                .text_color(theme.accent_foreground);
                        });
                }

                // 2. 左侧设备栏折叠/展开按钮
                let sidebar_tip = if props.sidebar_open {
                    t!("rail-hide")
                } else {
                    t!("rail-show")
                };
                let sidebar_btn = ui
                    .button(sidebar_tip.to_string())
                    .icon(if props.sidebar_open {
                        IconName::Sidebar
                    } else {
                        IconName::SidebarCollapsed
                    })
                    .when(!props.sidebar_open, |b| b.ghost())
                    .small()
                    .icon_only()
                    .tooltip(sidebar_tip)
                    .response();
                client_rects.push(sidebar_btn.rect());
                if sidebar_btn.clicked() {
                    actions.toggle_sidebar = true;
                }

                // 3. 会话胶囊标签条 (SessionTabStrip)
                if !props.sessions.is_empty() {
                    let can_close = true;
                    let (_, strip_resp) = ui
                        .row()
                        .h(28)
                        .p(3)
                        .gap(3)
                        .rounded(theme.radius)
                        .bg(theme.muted)
                        .items_center()
                        .children_with_response(|ui| {
                            for sess in props.sessions {
                                let active = sess.id == props.active_session_id;
                                let sess_id = sess.id.clone();
                                ui.key(&sess.id, |ui| {
                                    let dot_color = match sess.primary.connection_state {
                                        ConnectionState::Connecting => theme.warning,
                                        ConnectionState::Connected => theme.success,
                                        ConnectionState::Disconnected => {
                                            theme.muted_foreground.alpha(0.45)
                                        }
                                    };
                                    let mut tab_style = Style::row()
                                        .h(22)
                                        .pl(9)
                                        .pr(if can_close { 5 } else { 9 })
                                        .gap(6)
                                        .rounded(theme.radius_sm)
                                        .items_center();
                                    if active {
                                        tab_style =
                                            tab_style.bg(theme.surface).shadow(4, 1, theme.shadow);
                                    }
                                    let (close_clicked, tab_resp) = ui
                                        .container(tab_style)
                                        .hover(|s| {
                                            if active {
                                                s
                                            } else {
                                                s.bg(theme.secondary.alpha(0.65))
                                            }
                                        })
                                        .children_with_response(|ui| {
                                            // 状态圆点
                                            ui.canvas(6, 6).paint(move |p| {
                                                p.rounded(
                                                    Rect::new(0.0, 0.0, 6.0, 6.0),
                                                    3.0,
                                                    dot_color,
                                                );
                                            });
                                            let label = ui.text(&sess.title).text_sm().truncate();
                                            if active {
                                                label.font_medium().text_color(theme.foreground);
                                            } else {
                                                label.text_color(theme.muted_foreground);
                                            }
                                            let mut closed = false;
                                            if can_close {
                                                let close_btn = ui.canvas(14, 14).paint(|p| {
                                                    let hovered = p.response().hovered();
                                                    if hovered {
                                                        p.rounded(
                                                            Rect::new(0.0, 0.0, 14.0, 14.0),
                                                            3.0,
                                                            p.theme().muted,
                                                        );
                                                    }
                                                    let alpha = if hovered {
                                                        1.0
                                                    } else if active {
                                                        0.65
                                                    } else {
                                                        0.35
                                                    };
                                                    let c = p.theme().muted_foreground.alpha(alpha);
                                                    p.line((4.0, 4.0), (10.0, 10.0), 1.3, c);
                                                    p.line((10.0, 4.0), (4.0, 10.0), 1.3, c);
                                                });
                                                if close_btn.clicked() {
                                                    closed = true;
                                                }
                                            }
                                            closed
                                        });

                                    if close_clicked {
                                        actions.close_session = Some(sess_id);
                                    } else if tab_resp.clicked() {
                                        actions.select_session = Some(sess_id);
                                    }
                                });
                            }
                        });
                    client_rects.push(strip_resp.rect());
                }

                // 4. `+` 快速连接按钮
                let plus_btn = ui
                    .button(t!("title-quick-connect"))
                    .icon(IconName::Plus)
                    .ghost()
                    .small()
                    .icon_only()
                    .tooltip(t!("title-quick-connect"))
                    .response();
                client_rects.push(plus_btn.rect());
                if plus_btn.clicked() {
                    actions.open_palette = true;
                }
            });

            // ================= 右侧：工具动作按钮组 + Windows 原生三键 =================
            ui.row().h_fill().gap(2).items_center().children(|ui| {
                // 搜索 / 命令面板
                let search_btn = ui
                    .button(t!("title-quick-jump"))
                    .icon(IconName::Search)
                    .ghost()
                    .small()
                    .icon_only()
                    .tooltip(t!("title-quick-jump"))
                    .response();
                client_rects.push(search_btn.rect());
                if search_btn.clicked() {
                    actions.open_palette = true;
                }

                // 拆分终端窗格
                let split_btn = ui
                    .button(t!("title-split-pane"))
                    .icon(IconName::SplitView)
                    .when(!props.split_active, |b| b.ghost())
                    .small()
                    .icon_only()
                    .tooltip(t!("title-split-pane"))
                    .response();
                client_rects.push(split_btn.rect());
                if split_btn.clicked() {
                    actions.toggle_split = true;
                }

                // SFTP 文件栏开关
                let sftp_active = props.sftp_open && !props.ide_mode;
                let sftp_btn = ui
                    .button(t!("title-files"))
                    .icon(IconName::Folder)
                    .when(!sftp_active, |b| b.ghost())
                    .small()
                    .icon_only()
                    .tooltip(t!("title-files"))
                    .response();
                client_rects.push(sftp_btn.rect());
                if sftp_btn.clicked() {
                    actions.toggle_sftp = true;
                }

                // 类 VS Code Remote IDE 变幻按钮 (`<>`)
                let ide_tip = if props.ide_mode {
                    t!("title-exit-ide")
                } else {
                    t!("title-remote-ide")
                };
                let ide_btn = ui
                    .button(ide_tip.to_string())
                    .icon(IconName::Code)
                    .when(!props.ide_mode, |b| b.ghost())
                    .small()
                    .icon_only()
                    .tooltip(ide_tip)
                    .response();
                client_rects.push(ide_btn.rect());
                if ide_btn.clicked() {
                    actions.toggle_ide_mode = true;
                }

                // Snippets 命令片段浮层
                let snip_btn = ui
                    .button(t!("title-snippets"))
                    .icon(IconName::Zap)
                    .ghost()
                    .small()
                    .icon_only()
                    .tooltip(t!("title-snippets"))
                    .response();
                client_rects.push(snip_btn.rect());
                ui.popover(&snip_btn)
                    .align(Align::End)
                    .w(244)
                    .children(|ui| {
                        ui.text(t!("snippets-title"))
                            .text_sm()
                            .font_semibold()
                            .muted();
                        ui.scroll().h(220).w_fill().gap(2).children(|ui| {
                            for item in props.snippets {
                                ui.key(&item.id, |ui| {
                                    let label = translate_snippet(&item.id, &item.label);
                                    let (_, row_resp) = ui
                                        .column()
                                        .w_fill()
                                        .px(8)
                                        .py(5)
                                        .gap(1)
                                        .rounded_sm()
                                        .hover(|s| s.bg(theme.muted))
                                        .children_with_response(|ui| {
                                            ui.text(label).font_medium();
                                            ui.text(&item.command)
                                                .text_sm()
                                                .mono()
                                                .muted()
                                                .truncate();
                                        });
                                    if row_resp.clicked() {
                                        actions.run_snippet = Some(item.command.clone());
                                        ui.close_popover();
                                    }
                                });
                            }
                        });
                    });

                // 偏好设置按钮
                let prefs_btn = ui
                    .button(t!("title-preferences"))
                    .icon(IconName::Gear)
                    .ghost()
                    .small()
                    .icon_only()
                    .tooltip(t!("title-preferences"))
                    .response();
                client_rects.push(prefs_btn.rect());
                if prefs_btn.clicked() {
                    actions.open_preferences = true;
                }

                // 与 Windows 窗口控制三键之间留一点呼吸间距
                ui.row().w(4).h_fill();

                // Windows 11 原生风格右上角三键（42px × 38px，关闭键悬停亮 #C42B1C 红底白叉）
                let (_, caps_resp) = ui
                    .row()
                    .h_fill()
                    .gap(0)
                    .items_stretch()
                    .children_with_response(|ui| {
                        // Minimize
                        let min_resp = caption_button(ui, 42.0, false, |p, fg| {
                            let (cx, cy) = (21.0, TITLEBAR_HEIGHT / 2.0);
                            p.line((cx - 4.5, cy), (cx + 4.5, cy), 1.0, fg);
                        });
                        ui.tooltip(&min_resp, t!("title-minimize"));
                        if min_resp.clicked() {
                            actions.minimize = true;
                        }

                        // Maximize / Restore
                        let max_resp = caption_button(ui, 42.0, false, move |p, fg| {
                            let (cx, cy) = (21.0, TITLEBAR_HEIGHT / 2.0);
                            if is_maximized {
                                // 双层还原框
                                draw_box_outline(p, Rect::new(cx - 4.5, cy - 2.5, 7.0, 7.0), fg);
                                p.line((cx - 2.5, cy - 2.5), (cx - 2.5, cy - 4.5), 1.0, fg);
                                p.line((cx - 2.5, cy - 4.5), (cx + 4.5, cy - 4.5), 1.0, fg);
                                p.line((cx + 4.5, cy - 4.5), (cx + 4.5, cy + 2.5), 1.0, fg);
                                p.line((cx + 4.5, cy + 2.5), (cx + 2.5, cy + 2.5), 1.0, fg);
                            } else {
                                draw_box_outline(p, Rect::new(cx - 4.5, cy - 4.5, 9.0, 9.0), fg);
                            }
                        });
                        ui.tooltip(
                            &max_resp,
                            if is_maximized {
                                t!("title-restore")
                            } else {
                                t!("title-maximize")
                            },
                        );
                        if max_resp.clicked() {
                            actions.toggle_maximize = true;
                        }

                        // Close
                        let close_resp = caption_button(ui, 44.0, true, |p, fg| {
                            let (cx, cy) = (22.0, TITLEBAR_HEIGHT / 2.0);
                            p.line((cx - 4.2, cy - 4.2), (cx + 4.2, cy + 4.2), 1.15, fg);
                            p.line((cx + 4.2, cy - 4.2), (cx - 4.2, cy + 4.2), 1.15, fg);
                        });
                        ui.tooltip(&close_resp, t!("common-close"));
                        if close_resp.clicked() {
                            actions.close_window = true;
                        }
                    });
                client_rects.push(caps_resp.rect());
            });
        });

    actions
}

fn caption_button(
    ui: &mut Ui<'_>,
    width: f32,
    is_close: bool,
    icon: impl FnOnce(&mut cpui::Painter<'_>, Color),
) -> cpui::Response {
    ui.canvas(width, TITLEBAR_HEIGHT).paint(|p| {
        let hovered = p.response().hovered();
        let pressed = p.response().pressed();
        let (w, h) = p.size();
        let fg = if is_close && (hovered || pressed) {
            let bg = if pressed {
                Color::hex(0xB22719)
            } else {
                Color::hex(0xC42B1C)
            };
            p.rect(Rect::new(0.0, 0.0, w, h), bg);
            Color::hex(0xFFFFFF)
        } else {
            if pressed {
                p.rect(Rect::new(0.0, 0.0, w, h), p.theme().secondary);
            } else if hovered {
                p.rect(Rect::new(0.0, 0.0, w, h), p.theme().muted);
            }
            p.theme().foreground
        };
        icon(p, fg);
    })
}

fn draw_box_outline(p: &mut cpui::Painter<'_>, r: Rect, color: Color) {
    p.line((r.x, r.y), (r.right(), r.y), 1.0, color);
    p.line((r.right(), r.y), (r.right(), r.bottom()), 1.0, color);
    p.line((r.right(), r.bottom()), (r.x, r.bottom()), 1.0, color);
    p.line((r.x, r.bottom()), (r.x, r.y), 1.0, color);
}
