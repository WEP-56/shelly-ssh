//! 高性能自绘终端舞台 (`TerminalStage`) 与 IDE 模式底部可伸缩终端抽屉 (`ResizableBottomTerminal`)。
//!
//! ### 核心 CPUI 渲染模式示范（供 M2 接入 `alacritty_terminal` 直接沿用）：
//! 1. 使用 `ui.stack()` 叠合两层：
//!    - 底层：`ui.custom(tag, Sizing::FILL, Sizing::FILL, CustomOptions::new().revision(...))`
//!      在 `App::paint` 中直接拿到 `cpui_render::Frame`，调用 `Frame::cell_char` / `Frame::text` 高速绘制等宽字符网格；
//!      当终端 `revision` 未变时，`cpui` 跳过整块重绘（0 CPU 开销）。
//!    - 顶层：`ui.canvas(Sizing::FILL, Sizing::FILL).ime().keys(&[Key::Tab])`
//!      接管焦点、键盘、Tab 补全与中文 IME 输入法，并通过 `Painter::ime_caret` 将系统输入法候选窗精准定位在终端光标处！

use cpui::{
    Color, CursorIcon, CustomOptions, Font, Frame, IconName, Key, Place, Rect, Shortcut, Sizing,
    Ui, t,
};
use shelly_domain::{CursorStyle, HostProfile};
use shelly_terminal::{ConnectionState, EntryKind, PaneSlot, SessionTab, TerminalPane};

use crate::theme::TerminalPalette;

#[cfg(test)]
#[path = "tests/terminal_drawer.rs"]
mod tests;

pub const TAG_TERM_PRIMARY: u32 = 101;
pub const TAG_TERM_SECONDARY: u32 = 102;

#[derive(Debug, Default)]
pub struct TerminalActions {
    pub history_settings: bool,
    pub reconnect: Option<bool>,
    pub open_quick_connect: bool,
    pub toggle_split: bool,
    pub copy_text: Option<String>,
}

/// Classic 模式全尺寸终端舞台（支持单屏与 `Ctrl+D` 左右双窗格分屏）。
pub fn render_terminal_stage(
    ui: &mut Ui<'_>,
    session: Option<&mut SessionTab>,
    host: Option<&HostProfile>,
    palette: TerminalPalette,
    font_size: u32,
    split_primary_width: &mut f32,
) -> TerminalActions {
    let mut actions = TerminalActions::default();
    let (Some(session), Some(host)) = (session, host) else {
        render_empty_terminal(ui, palette, &mut actions);
        return actions;
    };

    let session_key = session.id.clone();
    ui.key(&session_key, |ui| {
        let split_mode = session.split_mode && session.secondary.is_some();
        let active_slot = session.active_pane;
        let mut focus_slot = None;

        if split_mode {
            let minimum = responsive_split_minimum(ui.available_width());
            ui.resizable(split_primary_width)
                .min(minimum)
                .first(|ui| {
                    ui.key("pane-primary", |ui| {
                        if render_terminal_box(
                            ui,
                            TAG_TERM_PRIMARY,
                            &mut session.primary,
                            host,
                            palette,
                            font_size,
                            active_slot == PaneSlot::Primary,
                            true,
                            &mut actions,
                        ) {
                            focus_slot = Some(PaneSlot::Primary);
                        }
                    });
                })
                .second(|ui| {
                    if let Some(sec) = &mut session.secondary {
                        ui.key("pane-secondary", |ui| {
                            if render_terminal_box(
                                ui,
                                TAG_TERM_SECONDARY,
                                sec,
                                host,
                                palette,
                                font_size,
                                active_slot == PaneSlot::Secondary,
                                true,
                                &mut actions,
                            ) {
                                focus_slot = Some(PaneSlot::Secondary);
                            }
                        });
                    }
                });
        } else {
            ui.key("pane-primary", |ui| {
                if render_terminal_box(
                    ui,
                    TAG_TERM_PRIMARY,
                    &mut session.primary,
                    host,
                    palette,
                    font_size,
                    true,
                    false,
                    &mut actions,
                ) {
                    focus_slot = Some(PaneSlot::Primary);
                }
            });
        }

        if let Some(slot) = focus_slot {
            session.active_pane = slot;
        }
    });
    actions
}

fn responsive_split_minimum(width: f32) -> f32 {
    ((width - 5.0).max(0.0) / 2.0).min(180.0)
}

/// Remote IDE 模式右下方的可拖拽高度 + 可一键折叠终端抽屉 (`ResizableBottomTerminal`)。
pub fn render_bottom_terminal_drawer(
    ui: &mut Ui<'_>,
    height: &mut f32,
    collapsed: &mut bool,
    mut session: Option<&mut SessionTab>,
    host: Option<&HostProfile>,
    palette: TerminalPalette,
    font_size: u32,
    split_primary_width: &mut f32,
) -> TerminalActions {
    let mut actions = TerminalActions::default();
    let effective_h = if *collapsed {
        28.0
    } else {
        (*height).clamp(110.0, 420.0)
    };
    let split_on = session.as_ref().is_some_and(|s| s.split_mode);
    let mut clear_clicked = false;
    let modal_open = super::modal_open(ui);

    ui.column()
        .w_fill()
        .h(effective_h)
        .rounded_lg()
        .bg(palette.bg)
        .shadow_md()
        .overflow_hidden()
        .children(|ui| {
            // 1. 28px 抽屉顶栏（中央 36x4 胶囊拖拽手柄，上下拖动实时调整终端高度）
            ui.row()
                .w_fill()
                .h(28)
                .px(8)
                .bg(palette.surface)
                .justify_between()
                .items_center()
                .children(|ui| {
                    // 左侧：终端标题 + user@alias (latency)
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.icon(IconName::Terminal)
                            .size(13)
                            .text_color(palette.muted);
                        ui.text(t!("terminal-title"))
                            .text_sm()
                            .font_medium()
                            .text_color(palette.fg);
                        if let Some(h) = host {
                            ui.text(format!("{}@{} ({}ms)", h.username, h.alias, h.latency_ms))
                                .text_sm()
                                .mono()
                                .text_color(palette.muted);
                        }
                    });

                    // Only this separate handle owns the drag; a parent response also
                    // reports child presses and would capture the toolbar buttons.
                    let handle = ui.canvas(Sizing::FILL, 28).paint(|p| {
                        let active = p.response().hovered() || p.response().pressed();
                        let c = if active {
                            p.theme().accent
                        } else {
                            palette.muted.alpha(0.45)
                        };
                        let (width, _) = p.size();
                        let pill_width = width.min(36.0);
                        p.rounded(
                            Rect::new((width - pill_width) / 2.0, 12.0, pill_width, 4.0),
                            2.0,
                            c,
                        );
                    });
                    ui.grab(&handle);
                    if handle.hovered() || handle.pressed() {
                        ui.set_cursor(CursorIcon::ResizeVertical);
                    }
                    let pointer_y = ui.pointer().map(|(_, y)| y);
                    let drag_allowed = ui.input().down && !ui.input().focus_lost && !modal_open;
                    ui.local_mut(
                        "bottom-term-drag",
                        || None::<(f32, f32)>,
                        |drag_start| {
                            if !handle.pressed() || !drag_allowed {
                                *drag_start = None;
                            } else if let Some(py) = pointer_y {
                                if let Some((start_y, start_h)) = *drag_start {
                                    let delta = start_y - py;
                                    if delta.abs() > 2.0 {
                                        *collapsed = false;
                                        *height = (start_h + delta).clamp(110.0, 420.0);
                                    }
                                } else {
                                    *drag_start = Some((py, *height));
                                }
                            }
                        },
                    );

                    // 右侧：快捷操作（拆分、清屏、展开高度、收起抽屉）
                    ui.row().gap(2).items_center().children(|ui| {
                        if mini_term_icon_btn(
                            ui,
                            IconName::SplitView,
                            palette,
                            split_on,
                            t!("terminal-split"),
                        ) {
                            actions.toggle_split = true;
                        }

                        if mini_term_icon_btn(
                            ui,
                            IconName::Eraser,
                            palette,
                            false,
                            t!("terminal-clear"),
                        ) {
                            clear_clicked = true;
                        }

                        let is_tall = *height >= 340.0 && !*collapsed;
                        let expand_clicked = mini_term_icon_btn(
                            ui,
                            if is_tall {
                                IconName::Shrink
                            } else {
                                IconName::Expand
                            },
                            palette,
                            false,
                            if is_tall {
                                t!("terminal-restore")
                            } else {
                                t!("terminal-expand")
                            },
                        );
                        if expand_clicked {
                            if is_tall {
                                *height = 190.0;
                            } else {
                                *height = 350.0;
                                *collapsed = false;
                            }
                        }

                        let fold_clicked = mini_term_icon_btn(
                            ui,
                            if *collapsed {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            },
                            palette,
                            false,
                            if *collapsed {
                                t!("terminal-show")
                            } else {
                                t!("terminal-collapse")
                            },
                        );
                        if fold_clicked {
                            *collapsed = !*collapsed;
                        }
                    });
                });

            if clear_clicked && let Some(s) = session.as_deref_mut() {
                s.active_pane_mut().clear();
            }

            // 2. 内嵌同一个终端舞台（切换模式零重连、零丢历史！）
            if !*collapsed {
                ui.column().fill().children(|ui| {
                    let sub = render_terminal_stage(
                        ui,
                        session,
                        host,
                        palette,
                        font_size,
                        split_primary_width,
                    );
                    if sub.open_quick_connect {
                        actions.open_quick_connect = true;
                    }
                    if sub.toggle_split {
                        actions.toggle_split = true;
                    }
                    if sub.copy_text.is_some() {
                        actions.copy_text = sub.copy_text;
                    }
                    if sub.reconnect.is_some() {
                        actions.reconnect = sub.reconnect;
                    }
                });
            }
        });

    actions
}

fn mini_term_icon_btn(
    ui: &mut Ui<'_>,
    icon: IconName,
    palette: TerminalPalette,
    active: bool,
    label: impl std::fmt::Display,
) -> bool {
    // A single hit target: an interactive Icon nested inside a responding
    // container receives the click itself, rather than clicking its parent.
    let resp = ui
        .canvas(22, 22)
        .keys(&[Key::Space, Key::Enter])
        .aria_role(cpui::accesskit::Role::Button)
        .aria_label(&label)
        .paint(|p| {
            if p.response().focus_ring() > 0.0 {
                p.rounded(Rect::new(0., 0., 22., 22.), 4., palette.fg);
                p.rounded(Rect::new(1., 1., 20., 20.), 3., palette.surface);
            }
            if p.response().hovered() || p.response().pressed() {
                p.rounded(Rect::new(0., 0., 22., 22.), 4., palette.fg.alpha(0.10));
            }
            let c = if active { palette.fg } else { palette.muted };
            p.icon(icon, Rect::new(4.75, 4.75, 12.5, 12.5), c);
        });
    ui.tooltip(&resp, label);
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.clicked() || ui.key_pressed_on(&resp, Key::Space) || ui.key_pressed_on(&resp, Key::Enter)
}

fn render_empty_terminal(ui: &mut Ui<'_>, palette: TerminalPalette, actions: &mut TerminalActions) {
    ui.column()
        .fill()
        .rounded_lg()
        .bg(palette.bg)
        .shadow_md()
        .center()
        .gap(8)
        .children(|ui| {
            ui.text(t!("terminal-no-session"))
                .font_medium()
                .text_color(palette.fg);
            ui.text(t!("terminal-no-session-desc"))
                .text_sm()
                .text_color(palette.muted);
            let (_, btn) = ui
                .row()
                .px(12)
                .py(6)
                .rounded(6)
                .bg(palette.surface)
                .hover(|s| s.opacity(0.9))
                .children_with_response(|ui| {
                    ui.text(t!("terminal-connect-host"))
                        .text_sm()
                        .font_medium()
                        .text_color(palette.fg);
                });
            if btn.clicked() {
                actions.open_quick_connect = true;
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_terminal_box(
    ui: &mut Ui<'_>,
    custom_tag: u32,
    pane: &mut TerminalPane,
    host: &HostProfile,
    palette: TerminalPalette,
    font_size: u32,
    is_active: bool,
    split_mode: bool,
    actions: &mut TerminalActions,
) -> bool {
    if pane.live.is_some() {
        return super::live_terminal::render(
            ui, custom_tag, pane, palette, font_size, is_active, actions,
        );
    }
    let mut clicked_focus = false;
    let opacity = if split_mode && !is_active { 0.86 } else { 1.0 };

    // 组合版本号：内容变化、字号变化或主题变化时自动触发重绘，静止时 0 重绘
    let rev = pane
        .revision
        .wrapping_mul(31)
        .wrapping_add(u64::from(font_size))
        .wrapping_add(u64::from(is_active))
        .wrapping_add(u64::from(palette.is_dark))
        .wrapping_add((palette.bg.r * 255.0) as u64);

    ui.stack()
        .fill()
        .rounded_lg()
        .bg(palette.bg)
        .shadow_sm()
        .opacity(opacity)
        .overflow_hidden()
        .children(|ui| {
            // Layer 1: `Ui::custom` 等宽字符网格高速渲染层（由 `App::paint` 驱动）
            ui.custom(
                custom_tag,
                Sizing::FILL,
                Sizing::FILL,
                CustomOptions::new().revision(rev),
            );

            // Layer 2: `Canvas::ime()` 焦点、输入法与键鼠捕获层
            let prompt_str = format!("{} ❯ ", pane.prompt_prefix(host));
            let draft_snapshot = pane.draft.clone();
            let line_count = pane.entries.len();
            let fs = font_size as f32;

            let canvas = ui
                .canvas(Sizing::FILL, Sizing::FILL)
                .ime()
                .keys(&[Key::Tab])
                .paint(|p| {
                    if let Some(ime) = p.ime() {
                        let font = Font::mono(fs);
                        let line_h = (fs * 1.55).round();
                        let (_, h) = p.size();
                        let max_rows = ((h - 24.0) / line_h).floor().max(1.0) as usize;
                        let visible_row = line_count.min(max_rows.saturating_sub(1));
                        let caret_x =
                            14.0 + p.measure(font, &prompt_str) + p.measure(font, &draft_snapshot);
                        let caret_y = 12.0 + visible_row as f32 * line_h;
                        if !ime.preedit().is_empty() {
                            p.text(font, (caret_x, caret_y), ime.preedit(), palette.prompt);
                            let pw = p.measure(font, ime.preedit());
                            p.line(
                                (caret_x, caret_y + fs + 2.0),
                                (caret_x + pw, caret_y + fs + 2.0),
                                1.2,
                                palette.prompt,
                            );
                        }
                        p.ime_caret(Rect::new(caret_x, caret_y, 2.0, line_h));
                    }
                });

            clicked_focus |= canvas.focused();
            if canvas.hovered() {
                ui.set_cursor(CursorIcon::Text);
            }
            if canvas.clicked() || canvas.secondary_clicked() {
                clicked_focus = true;
                ui.focus(&canvas);
            }

            // 处理键盘与 IME 上屏输入
            if let Some(ime) = ui.ime_on(&canvas)
                && !ime.text().is_empty()
            {
                let committed = ime.text().to_owned();
                pane.push_input_text(&committed);
            }
            if ui.key_pressed_on(&canvas, Key::Enter) {
                pane.submit_draft(host);
            }
            if ui.key_pressed_on(&canvas, Key::Backspace) {
                pane.backspace();
            }
            if ui.key_pressed_on(&canvas, Key::Up) {
                pane.history_up();
            }
            if ui.key_pressed_on(&canvas, Key::Down) {
                pane.history_down();
            }
            if ui.key_pressed_on(&canvas, Key::Tab) {
                pane.tab_complete();
            }
            if ui.key_pressed_on(&canvas, Key::Copy) {
                pane.interrupt(host);
            }
            if canvas.focused() && ui.shortcut_pressed(Shortcut::command('l')) {
                pane.clear();
            }

            // 终端右键上下文菜单
            ui.context_menu(&canvas).children(|ui| {
                if ui
                    .menu_item(t!("menu-copy-host"))
                    .icon(IconName::Copy)
                    .clicked()
                {
                    actions.copy_text = Some(host.hostname.clone());
                }
                let split_label = if split_mode {
                    t!("menu-close-split")
                } else {
                    t!("menu-split")
                };
                if ui
                    .menu_item(split_label)
                    .icon(IconName::SplitView)
                    .shortcut(Shortcut::command('d'))
                    .clicked()
                {
                    actions.toggle_split = true;
                }
                if ui
                    .menu_item(t!("menu-clear-buffer"))
                    .icon(IconName::Eraser)
                    .shortcut(Shortcut::command('l'))
                    .clicked()
                {
                    pane.clear();
                }
                ui.menu_separator();
                if ui
                    .menu_item(t!("menu-reconnect"))
                    .icon(IconName::Refresh)
                    .clicked()
                {
                    pane.reconnect(host);
                }
            });

            // Layer 3: 右上角轻量延迟/重连胶囊标签 (`● 18ms` / `Reconnect`)
            ui.row()
                .self_start()
                .justify_self_end()
                .offset(-10, 8)
                .children(|ui| match pane.connection_state {
                    ConnectionState::Connected => {
                        ui.row()
                            .px(8)
                            .py(2)
                            .gap(5)
                            .rounded_full()
                            .bg(palette.surface)
                            .opacity(0.78)
                            .hover(|s| s.opacity(1.0))
                            .items_center()
                            .children(|ui| {
                                ui.canvas(5, 5).paint(move |p| {
                                    p.rounded(Rect::new(0.0, 0.0, 5.0, 5.0), 2.5, palette.success);
                                });
                                ui.text(format!("{}ms", host.latency_ms))
                                    .text_sm()
                                    .mono()
                                    .text_color(palette.muted);
                            });
                    }
                    ConnectionState::Connecting => {
                        ui.row()
                            .px(8)
                            .py(2)
                            .gap(5)
                            .rounded_full()
                            .bg(palette.surface)
                            .items_center()
                            .children(|ui| {
                                ui.spinner().size(11);
                                ui.text(t!("terminal-handshake"))
                                    .text_sm()
                                    .mono()
                                    .text_color(palette.muted);
                            });
                    }
                    ConnectionState::Disconnected => {
                        let (_, reconn) = ui
                            .row()
                            .px(9)
                            .py(3)
                            .gap(5)
                            .rounded_full()
                            .bg(palette.surface)
                            .hover(|s| s.opacity(0.88))
                            .items_center()
                            .children_with_response(|ui| {
                                ui.icon(IconName::Refresh).size(11).text_color(palette.fg);
                                ui.text(t!("terminal-reconnect"))
                                    .text_sm()
                                    .text_color(palette.fg);
                            });
                        if reconn.clicked() {
                            pane.reconnect(host);
                        }
                    }
                });
        });

    clicked_focus
}

/// 在 `App::paint` 中使用 `cpui_render::Frame` 直接光栅化终端等宽字符单元格与光标。
pub fn paint_terminal_pane(
    frame: &mut Frame<'_>,
    rect: Rect,
    pane: &TerminalPane,
    host: &HostProfile,
    palette: TerminalPalette,
    font_size: u32,
    cursor_style: CursorStyle,
    is_active: bool,
) {
    if let Some(live) = &pane.live {
        super::live_terminal::paint(
            frame,
            rect,
            &live.snapshot,
            palette,
            font_size,
            cursor_style,
            is_active,
        );
        return;
    }
    let fs = font_size as f32;
    let font = Font::mono(fs);
    let metrics = frame.metrics(font);
    let cell_w = metrics.cell.max(6.0);
    let line_h = (fs * 1.55).round();
    let pad_x = 14.0;
    let pad_y = 12.0;

    let max_visible_rows = ((rect.h - pad_y * 2.0) / line_h).floor().max(1.0) as usize;
    let need_prompt_row = usize::from(pane.connection_state == ConnectionState::Connected);
    let history_budget = max_visible_rows.saturating_sub(need_prompt_row);
    let start_idx = pane.entries.len().saturating_sub(history_budget);

    let mut row_idx = 0usize;
    for entry in &pane.entries[start_idx..] {
        let top_y = rect.y + pad_y + row_idx as f32 * line_h;
        let baseline = top_y + metrics.ascent + (line_h - metrics.ascent - metrics.descent) / 2.0;

        match entry.kind {
            EntryKind::Command => {
                let mut pen_x = rect.x + pad_x;
                if let Some(prompt) = &entry.prompt {
                    pen_x = draw_mono_cells(
                        frame,
                        font,
                        (pen_x, baseline),
                        cell_w,
                        prompt,
                        palette.muted,
                        rect,
                    );
                    pen_x += cell_w;
                }
                pen_x = draw_mono_cells(
                    frame,
                    font,
                    (pen_x, baseline),
                    cell_w,
                    "❯",
                    palette.dim,
                    rect,
                );
                pen_x += cell_w;
                draw_mono_cells(
                    frame,
                    font.bold(),
                    (pen_x, baseline),
                    cell_w,
                    &entry.text,
                    palette.prompt,
                    rect,
                );
            }
            EntryKind::Dim => {
                draw_mono_cells(
                    frame,
                    font,
                    (rect.x + pad_x, baseline),
                    cell_w,
                    &entry.text,
                    palette.muted,
                    rect,
                );
            }
            EntryKind::Error => {
                draw_mono_cells(
                    frame,
                    font,
                    (rect.x + pad_x, baseline),
                    cell_w,
                    &entry.text,
                    palette.error,
                    rect,
                );
            }
            EntryKind::Output => {
                draw_mono_cells(
                    frame,
                    font,
                    (rect.x + pad_x, baseline),
                    cell_w,
                    &entry.text,
                    palette.fg.alpha(0.92),
                    rect,
                );
            }
        }
        row_idx += 1;
    }

    // 绘制底部活动交互命令行与终端光标
    if pane.connection_state == ConnectionState::Connected {
        let top_y = rect.y + pad_y + row_idx as f32 * line_h;
        let baseline = top_y + metrics.ascent + (line_h - metrics.ascent - metrics.descent) / 2.0;
        let mut pen_x = rect.x + pad_x;
        let prefix = pane.prompt_prefix(host);
        pen_x = draw_mono_cells(
            frame,
            font,
            (pen_x, baseline),
            cell_w,
            &prefix,
            palette.muted,
            rect,
        );
        pen_x += cell_w;
        pen_x = draw_mono_cells(
            frame,
            font,
            (pen_x, baseline),
            cell_w,
            "❯",
            palette.dim,
            rect,
        );
        pen_x += cell_w;
        pen_x = draw_mono_cells(
            frame,
            font.bold(),
            (pen_x, baseline),
            cell_w,
            &pane.draft,
            palette.prompt,
            rect,
        );

        draw_terminal_caret(
            frame,
            cursor_style,
            is_active,
            (pen_x + 1.0, top_y + (line_h - fs * 1.2) / 2.0),
            cell_w,
            (fs * 1.2).round(),
            palette.prompt,
        );
    }
}

/// 使用 `Frame::cell_char` 按标准半角 1 格 / 东亚宽字符 2 格对齐绘制字符串。
pub fn draw_mono_cells(
    frame: &mut Frame<'_>,
    font: Font,
    (start_x, baseline): (f32, f32),
    cell_w: f32,
    text: &str,
    color: Color,
    clip: Rect,
) -> f32 {
    let mut x = start_x;
    for ch in text.chars() {
        let cells = if is_wide_cjk(ch) { 2 } else { 1 };
        if ch != ' ' && x < clip.right() {
            frame.cell_char(font, (x, baseline), cell_w, cells, ch, color, clip);
        }
        x += cell_w * cells as f32;
    }
    x
}

fn draw_terminal_caret(
    frame: &mut Frame<'_>,
    style: CursorStyle,
    active: bool,
    (x, y): (f32, f32),
    cell_w: f32,
    caret_h: f32,
    color: Color,
) {
    let c = if active { color } else { color.alpha(0.38) };
    match style {
        CursorStyle::Bar => {
            frame.rounded(Rect::new(x, y, 2.0, caret_h), 1.0, c);
        }
        CursorStyle::Underline => {
            frame.rounded(Rect::new(x, y + caret_h - 2.0, cell_w, 2.0), 1.0, c);
        }
        CursorStyle::Block => {
            if active {
                frame.rounded(Rect::new(x, y, cell_w, caret_h), 1.5, c);
            } else {
                // 失焦空心块光标（与原生终端体验一致）
                let r = Rect::new(x, y, cell_w, caret_h);
                let covered = frame.covered(r.inset(1.0, 1.0), 0.0);
                frame.rect_except(r, 1.5, c, covered);
            }
        }
    }
}

pub fn is_wide_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3041..=0x33FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFF01..=0xFF60
            | 0x20000..=0x3FFFD
    )
}

#[allow(dead_code)]
const _: Place = Place::Center;
