//! 轻量无 Agent 远程代码编辑区 (`RemoteEditorArea`)：
//! - 顶部胶囊文档标签栏（显示文件图标、未保存圆点 `●`、关闭按钮、右上角 `[▶ 运行]` 与 `[💾 保存]`）；
//! - 面包屑路径栏（`prod-tokyo ❯ /srv/deploy.sh` | `Shell · UTF-8 · LF · Ln 1, Col 1`）；
//! - 基于 `Ui::custom` + `Frame::cell_char` + `Canvas::ime()` 的行号 Gutter 与词法高亮代码编辑视口！

use cpui::{
    Color, CursorIcon, CustomOptions, Font, Frame, IconName, Key, Rect, Shortcut, Sizing, Style,
    Ui, t,
};
use shelly_domain::HostProfile;
use shelly_editor::{EditorDocument, highlight_line};

use crate::theme::syntax_palette;
use crate::ui::terminal_stage::{draw_mono_cells, is_wide_cjk};

pub const TAG_REMOTE_EDITOR: u32 = 201;
const GUTTER_WIDTH: f32 = 46.0;
const EDITOR_PAD_TOP: f32 = 8.0;
const EDITOR_PAD_LEFT: f32 = 8.0;
const LINE_HEIGHT: f32 = 21.0;

#[derive(Debug, Default)]
pub struct EditorActions {
    pub select_doc: Option<String>,
    pub close_doc: Option<String>,
    pub export_doc: Option<String>,
    pub save_doc: Option<String>,
    pub run_in_terminal: Option<String>,
}

pub fn render_remote_editor_area(
    ui: &mut Ui<'_>,
    documents: &mut [EditorDocument],
    active_doc_id: &str,
    host: Option<&HostProfile>,
) -> EditorActions {
    let mut actions = EditorActions::default();
    let theme = ui.theme();
    let modal_open = super::modal_open(ui);

    if documents.is_empty() {
        ui.column()
            .fill()
            .rounded_lg()
            .bg(theme.surface)
            .shadow_sm()
            .center()
            .gap(8)
            .children(|ui| {
                ui.row()
                    .size(38, 38)
                    .rounded_lg()
                    .bg(theme.muted)
                    .center()
                    .children(|ui| {
                        ui.icon(IconName::Code)
                            .size(20)
                            .text_color(theme.muted_foreground);
                    });
                ui.text(t!("editor-no-file")).font_medium();
                ui.text(t!("editor-no-file-desc")).text_sm().muted();
            });
        return actions;
    }

    let active_idx = documents
        .iter()
        .position(|d| d.id == active_doc_id)
        .unwrap_or(0);
    let can_close = true;

    ui.column()
        .fill()
        .rounded_lg()
        .bg(theme.surface)
        .shadow_sm()
        .overflow_hidden()
        .children(|ui| {
            // 1. 顶部无边框胶囊文档标签栏 (34px)
            ui.row()
                .w_fill()
                .h(34)
                .pl(4)
                .pr(6)
                .bg(theme.muted)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(4).items_center().children(|ui| {
                        for (idx, doc) in documents.iter().enumerate() {
                            let active = idx == active_idx;
                            let doc_id = doc.id.clone();
                            let modified = doc.is_modified;

                            ui.key(&doc.id, |ui| {
                                let mut tab_style = Style::row()
                                    .h(26)
                                    .pl(8)
                                    .pr(if can_close { 5 } else { 8 })
                                    .gap(6)
                                    .rounded(theme.radius_sm)
                                    .items_center();
                                if active {
                                    tab_style =
                                        tab_style.bg(theme.surface).shadow(4, 1, theme.shadow);
                                }

                                let (closed, tab_resp) = ui
                                    .container(tab_style)
                                    .hover(|s| {
                                        if active {
                                            s
                                        } else {
                                            s.bg(theme.secondary.alpha(0.65))
                                        }
                                    })
                                    .children_with_response(|ui| {
                                        ui.icon(IconName::FileCode).size(12.5).text_color(
                                            if active {
                                                theme.foreground
                                            } else {
                                                theme.muted_foreground
                                            },
                                        );
                                        let title = ui.text(&doc.name).text_sm().truncate();
                                        if active {
                                            title.font_medium().text_color(theme.foreground);
                                        } else {
                                            title.text_color(theme.muted_foreground);
                                        }

                                        if modified {
                                            ui.canvas(6, 6).paint(|p| {
                                                p.rounded(
                                                    Rect::new(0.0, 0.0, 6.0, 6.0),
                                                    3.0,
                                                    p.theme().warning,
                                                );
                                            });
                                        }

                                        let mut close_hit = false;
                                        if can_close {
                                            let x_btn = ui.canvas(14, 14).paint(|p| {
                                                let hov = p.response().hovered();
                                                if hov {
                                                    p.rounded(
                                                        Rect::new(0.0, 0.0, 14.0, 14.0),
                                                        3.0,
                                                        p.theme().muted,
                                                    );
                                                }
                                                let a = if hov {
                                                    1.0
                                                } else if active {
                                                    0.65
                                                } else {
                                                    0.35
                                                };
                                                let c = p.theme().muted_foreground.alpha(a);
                                                p.line((4.0, 4.0), (10.0, 10.0), 1.3, c);
                                                p.line((10.0, 4.0), (4.0, 10.0), 1.3, c);
                                            });
                                            if x_btn.clicked() {
                                                close_hit = true;
                                            }
                                        }
                                        close_hit
                                    });

                                if closed {
                                    actions.close_doc = Some(doc_id);
                                } else if tab_resp.clicked() {
                                    actions.select_doc = Some(doc_id);
                                }
                            });
                        }
                    });

                    // 标签栏右侧动作按钮：[▶ 在终端运行] + [💾 保存]
                    let active_doc = &documents[active_idx];
                    let active_id = active_doc.id.clone();
                    let is_modified = active_doc.is_modified;

                    ui.row().gap(4).items_center().children(|ui| {
                        if ui
                            .button(t!("files-export"))
                            .icon(IconName::Download)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(t!("files-export"))
                            .clicked()
                        {
                            actions.export_doc = Some(active_id.clone());
                        }
                        if ui
                            .button(t!("editor-run"))
                            .icon(IconName::Play)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(t!("editor-run"))
                            .clicked()
                        {
                            actions.run_in_terminal = Some(active_id.clone());
                        }

                        let save_btn = ui
                            .button(t!("common-save"))
                            .icon(IconName::Save)
                            .small()
                            .tooltip(t!("editor-save"));
                        let save_btn = if is_modified {
                            save_btn.primary()
                        } else {
                            save_btn.ghost().icon_only()
                        };
                        if save_btn.clicked() {
                            actions.save_doc = Some(active_id);
                        }
                    });
                });

            // 2. 面包屑路径与状态栏
            let doc = &mut documents[active_idx];
            ui.row()
                .w_fill()
                .px(12)
                .py(4)
                .bg(theme.surface)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        let host_label = host.map(|h| h.alias.as_str()).unwrap_or("remote");
                        ui.text(host_label).text_sm().font_medium();
                        ui.text("❯").text_sm().muted();
                        ui.text(&doc.remote_path)
                            .text_sm()
                            .mono()
                            .muted()
                            .truncate();
                    });

                    ui.row().gap(10).items_center().children(|ui| {
                        ui.text(doc.language).text_sm().mono().muted();
                        ui.text(doc.encoding.label()).text_sm().mono().muted();
                        if doc.saving {
                            ui.text(t!("files-saving")).text_sm().muted();
                        }
                        ui.text(doc.line_ending.label()).text_sm().mono().muted();
                        ui.text(t!(
                            "editor-ln-col",
                            line = doc.cursor_line + 1,
                            col = doc.cursor_col + 1
                        ))
                        .text_sm()
                        .mono()
                        .muted();
                    });
                });

            // 3. 代码编辑视口（`Ui::custom` 绘制行号与词法高亮 + `Canvas::ime()` 处理编辑）
            use std::hash::{Hash, Hasher};
            let mut identity = std::collections::hash_map::DefaultHasher::new();
            doc.id.hash(&mut identity);
            let rev = doc
                .revision
                .wrapping_mul(31)
                .wrapping_add(identity.finish())
                .wrapping_add(doc.scroll_line as u64)
                .wrapping_add(u64::from(theme.is_dark()));

            ui.stack().fill().overflow_hidden().children(|ui| {
                ui.custom(
                    TAG_REMOTE_EDITOR,
                    Sizing::FILL,
                    Sizing::FILL,
                    CustomOptions::new().revision(rev),
                );

                let cur_line = doc.cursor_line;
                let scroll_line = doc.scroll_line;
                let cur_prefix: String = doc
                    .lines
                    .get(cur_line)
                    .map(|s| s.chars().take(doc.cursor_col).collect())
                    .unwrap_or_default();
                let font_size = theme.font_size;

                let canvas = ui
                    .canvas(Sizing::FILL, Sizing::FILL)
                    .ime()
                    .keys(&[Key::Tab])
                    .paint(|p| {
                        let (_, h) = p.size();
                        let font = Font::mono(font_size);
                        let vis_row = cur_line.saturating_sub(scroll_line);
                        let caret_x = GUTTER_WIDTH + EDITOR_PAD_LEFT + p.measure(font, &cur_prefix);
                        let caret_y = EDITOR_PAD_TOP + vis_row as f32 * LINE_HEIGHT;

                        if caret_y + LINE_HEIGHT <= h
                            && let Some(ime) = p.ime()
                        {
                            if !ime.preedit().is_empty() {
                                p.text(
                                    font,
                                    (caret_x, caret_y + 2.0),
                                    ime.preedit(),
                                    p.theme().foreground,
                                );
                            }
                            p.ime_caret(Rect::new(caret_x, caret_y, 2.0, LINE_HEIGHT));
                        }
                    });

                if canvas.hovered() {
                    ui.set_cursor(CursorIcon::Text);
                }

                let box_rect = canvas.rect();
                let visible_rows = ((box_rect.h - EDITOR_PAD_TOP * 2.0) / LINE_HEIGHT)
                    .floor()
                    .max(1.0) as usize;

                // 鼠标滚轮滚动代码视图
                if canvas.hovered() && ui.input().scroll.abs() > 0.1 {
                    let delta_lines = (ui.input().scroll / 28.0).round() as isize;
                    if delta_lines != 0 {
                        let max_scroll = doc
                            .lines
                            .len()
                            .saturating_sub(visible_rows.min(doc.lines.len()));
                        let next =
                            (doc.scroll_line as isize + delta_lines).clamp(0, max_scroll as isize);
                        doc.scroll_line = next as usize;
                    }
                }

                // 鼠标点击精准定位光标行列
                if canvas.clicked() {
                    ui.focus(&canvas);
                    if let Some((px, py)) = ui.pointer() {
                        let approx_cell = (font_size * 0.6).max(7.0);
                        let rel_y = (py - box_rect.y - EDITOR_PAD_TOP).max(0.0);
                        let rel_x = (px - box_rect.x - GUTTER_WIDTH - EDITOR_PAD_LEFT).max(0.0);
                        let clicked_line = doc.scroll_line + (rel_y / LINE_HEIGHT).floor() as usize;
                        let clicked_col = (rel_x / approx_cell).round() as usize;
                        doc.set_cursor(clicked_line, clicked_col);
                    }
                }

                // 键盘编辑与快捷键
                if modal_open {
                    return;
                }
                let mut edited = false;
                if let Some(ime) = ui.ime_on(&canvas)
                    && !ime.text().is_empty()
                {
                    let text = ime.text().to_owned();
                    doc.insert_text(&text);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Enter) {
                    doc.insert_newline();
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Backspace) {
                    doc.backspace();
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Delete) {
                    doc.delete_forward();
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Tab) {
                    doc.insert_text("  ");
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Left) {
                    doc.move_left();
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Right) {
                    doc.move_right();
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Up) {
                    doc.move_up();
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Down) {
                    doc.move_down();
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Home) {
                    doc.move_home();
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::End) {
                    doc.move_end();
                    edited = true;
                }
                if canvas.focused() && ui.shortcut_pressed(Shortcut::command('z')) {
                    edited |= doc.undo();
                }
                if canvas.focused() && ui.shortcut_pressed(Shortcut::command('y')) {
                    edited |= doc.redo();
                }
                if canvas.focused() && ui.shortcut_pressed(Shortcut::command('s')) {
                    actions.save_doc = Some(doc.id.clone());
                }
                if edited {
                    doc.ensure_cursor_visible(visible_rows);
                }
            });
        });

    actions
}

/// 在 `App::paint` 中绘制代码编辑器的行号栏（Gutter）、当前行柔和底色、词法高亮代码与竖线光标。
pub fn paint_remote_editor(
    frame: &mut Frame<'_>,
    rect: Rect,
    doc: &EditorDocument,
    is_dark: bool,
    font_size: f32,
    muted_fg: Color,
    accent: Color,
) {
    let font = Font::mono(font_size);
    let small_font = Font::mono((font_size - 1.5).max(11.0));
    let metrics = frame.metrics(font);
    let cell_w = metrics.cell.max(6.5);
    let palette = syntax_palette(is_dark);

    let max_rows = ((rect.h - EDITOR_PAD_TOP) / LINE_HEIGHT).ceil().max(1.0) as usize;
    let end_line = (doc.scroll_line + max_rows).min(doc.lines.len());

    for (vis_idx, line_idx) in (doc.scroll_line..end_line).enumerate() {
        let top_y = rect.y + EDITOR_PAD_TOP + vis_idx as f32 * LINE_HEIGHT;
        let baseline =
            top_y + metrics.ascent + (LINE_HEIGHT - metrics.ascent - metrics.descent) / 2.0;

        // 当前光标所在行轻柔高亮条（无突兀边框）
        if line_idx == doc.cursor_line {
            let band_color = if is_dark {
                Color::hex(0xFFFFFF).alpha(0.035)
            } else {
                Color::hex(0x000000).alpha(0.03)
            };
            frame.rect(Rect::new(rect.x, top_y, rect.w, LINE_HEIGHT), band_color);
        }

        // 1. 右对齐行号 Gutter
        let ln_str = (line_idx + 1).to_string();
        let ln_w = frame.measure(small_font, &ln_str);
        let ln_x = (rect.x + GUTTER_WIDTH - 10.0 - ln_w).max(rect.x + 4.0);
        let ln_color = if line_idx == doc.cursor_line {
            muted_fg.alpha(0.95)
        } else {
            muted_fg.alpha(0.48)
        };
        frame.text(small_font, (ln_x, baseline), &ln_str, ln_color, rect);

        // 2. 词法高亮代码内容
        let line_text = &doc.lines[line_idx];
        let spans = highlight_line(doc.language, line_text);
        let mut pen_x = rect.x + GUTTER_WIDTH + EDITOR_PAD_LEFT;
        for span in spans {
            let slice = &line_text[span.start..span.end];
            let color = palette.color_for(span.kind);
            pen_x = draw_mono_cells(frame, font, (pen_x, baseline), cell_w, slice, color, rect);
        }

        // 3. 光标竖线绘制
        if line_idx == doc.cursor_line {
            let prefix_cols: usize = line_text
                .chars()
                .take(doc.cursor_col)
                .map(|c| if is_wide_cjk(c) { 2 } else { 1 })
                .sum();
            let cx = rect.x + GUTTER_WIDTH + EDITOR_PAD_LEFT + prefix_cols as f32 * cell_w;
            frame.rounded(
                Rect::new(cx, top_y + 2.0, 2.0, LINE_HEIGHT - 4.0),
                1.0,
                accent,
            );
        }
    }
}
