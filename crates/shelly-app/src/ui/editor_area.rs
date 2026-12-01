//! 轻量无 Agent 远程代码编辑区 (`RemoteEditorArea`)：
//! - 顶部胶囊文档标签栏（显示文件图标、未保存圆点 `●`、关闭按钮、右上角 `[▶ 运行]` 与 `[💾 保存]`）；
//! - 面包屑路径栏（`prod-tokyo ❯ /srv/deploy.sh` | `Shell · UTF-8 · LF · Ln 1, Col 1`）；
//! - 基于 `Ui::custom` + `Frame::cell_char` + `Canvas::ime()` 的行号 Gutter 与词法高亮代码编辑视口！

use cpui::{
    Color, CursorIcon, CustomOptions, Font, Frame, IconName, Key, Rect, Shortcut, Sizing, Style,
    Ui, t,
};
use shelly_domain::HostProfile;
use shelly_editor::EditorDocument;

use crate::theme::syntax_palette;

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
    pub reload_doc: Option<String>,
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
    if let Some(error) = documents[active_idx].edit_error.take() {
        ui.toast(error).danger();
    }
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
                            .button(t!("files-reload"))
                            .icon(IconName::Refresh)
                            .ghost()
                            .small()
                            .icon_only()
                            .tooltip(t!("files-reload"))
                            .disabled(active_doc.saving || active_doc.reloading)
                            .clicked()
                        {
                            actions.reload_doc = Some(active_id.clone());
                        }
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
            if let Some(error) = &doc.remote_error {
                ui.column()
                    .w_fill()
                    .gap(4)
                    .p(6)
                    .bg(theme.muted)
                    .children(|ui| {
                        ui.text(if doc.save_conflict {
                            t!("files-conflict")
                        } else {
                            t!("files-save-failed")
                        })
                        .font_medium()
                        .text_sm();
                        ui.text(error).text_sm().muted();
                        ui.row().gap(6).children(|ui| {
                            if ui.button(t!("files-export")).small().clicked() {
                                actions.export_doc = Some(doc.id.clone());
                            }
                            if ui
                                .button(t!("files-reload"))
                                .small()
                                .disabled(doc.saving || doc.reloading)
                                .clicked()
                            {
                                actions.reload_doc = Some(doc.id.clone());
                            }
                        });
                    });
            }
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
                        if doc.reloading {
                            ui.text(t!("files-loading")).text_sm().muted();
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

            if doc.find_open {
                ui.column().w_fill().gap(4).p(6).children(|ui| {
                    ui.row().w_fill().gap(4).children(|ui| {
                        let submitted = ui
                            .text_input(&mut doc.find_query)
                            .placeholder(t!("editor-find"))
                            .autofocus()
                            .submitted();
                        if submitted || ui.button(t!("editor-find-next")).small().clicked() {
                            doc.find_next(false);
                            doc.ensure_cursor_visible(12);
                        }
                        if ui.button(t!("editor-find-prev")).small().clicked() {
                            doc.find_next(true);
                            doc.ensure_cursor_visible(12);
                        }
                        if ui.button("×").ghost().small().clicked() {
                            doc.find_open = false;
                        }
                    });
                    ui.row().w_fill().gap(4).children(|ui| {
                        ui.text_input(&mut doc.replacement)
                            .placeholder(t!("editor-replace"));
                        if ui.button(t!("editor-replace")).small().clicked() {
                            doc.replace_current();
                        }
                        if ui.button(t!("editor-replace-all")).small().clicked() {
                            match doc.replace_all() {
                                Ok(count) => {
                                    ui.toast(t!("editor-replaced", count = count));
                                }
                                Err(error) => {
                                    ui.toast(error.to_string()).danger();
                                }
                            }
                        }
                    });
                });
            }

            // 3. 代码编辑视口（`Ui::custom` 绘制行号与词法高亮 + `Canvas::ime()` 处理编辑）
            use std::hash::{Hash, Hasher};
            let mut identity = std::collections::hash_map::DefaultHasher::new();
            doc.id.hash(&mut identity);
            let rev = doc
                .revision
                .wrapping_mul(31)
                .wrapping_add(identity.finish())
                .wrapping_add(doc.scroll_line as u64)
                .wrapping_add((doc.scroll_col as u64).wrapping_mul(137))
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
                let caret_cell =
                    doc.display_column(cur_line, doc.cursor_col) as f32 - doc.scroll_col as f32;
                let font_size = theme.font_size;
                let mut cell_width = (font_size * 0.6).max(7.0);

                let canvas = ui
                    .canvas(Sizing::FILL, Sizing::FILL)
                    .ime()
                    .keys(&[Key::Tab])
                    .paint(|p| {
                        let (_, h) = p.size();
                        let font = Font::mono(font_size);
                        let vis_row = cur_line.saturating_sub(scroll_line);
                        cell_width = p.measure(font, "M");
                        let caret_x = GUTTER_WIDTH + EDITOR_PAD_LEFT + caret_cell * cell_width;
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

                if modal_open {
                    doc.stop_drag();
                    return;
                }

                // 鼠标滚轮滚动代码视图
                if canvas.hovered() && ui.input().scroll.abs() > 0.1 {
                    let delta_lines = (ui.input().scroll / 28.0).round() as isize;
                    if delta_lines != 0 {
                        let max_scroll = doc
                            .line_count()
                            .saturating_sub(visible_rows.min(doc.line_count()));
                        let next =
                            (doc.scroll_line as isize + delta_lines).clamp(0, max_scroll as isize);
                        doc.scroll_line = next as usize;
                    }
                }

                let shift = ui.input().shift;
                let command = ui.input().command;
                let visible_cells =
                    ((box_rect.w - GUTTER_WIDTH - EDITOR_PAD_LEFT) / cell_width).max(1.) as usize;
                if canvas.hovered() && ui.input().scroll_x.abs() > 0.1 {
                    doc.scroll_col = (doc.scroll_col as isize
                        + (ui.input().scroll_x / cell_width) as isize)
                        .max(0) as usize;
                }
                let start_drag = canvas.hovered() && ui.input().pressed;
                if ui.input().released || ui.input().cancel || !ui.input().down {
                    doc.stop_drag();
                }
                if start_drag || (doc.dragging && ui.input().down) {
                    if start_drag {
                        doc.stop_drag();
                        ui.focus(&canvas);
                    }
                    if let Some((px, py)) = ui.pointer() {
                        let row = (py - box_rect.y - EDITOR_PAD_TOP) / LINE_HEIGHT;
                        let column =
                            (px - box_rect.x - GUTTER_WIDTH - EDITOR_PAD_LEFT) / cell_width;
                        let edge_distance = |position: f32, count: usize| {
                            if position < 0. {
                                position
                            } else {
                                (position - count as f32).max(0.)
                            }
                        };
                        let row_at_pointer =
                            row.clamp(0., visible_rows.saturating_sub(1) as f32) as usize;
                        if !start_drag
                            && doc.drag_scroll(
                                ui.elapsed(),
                                [
                                    edge_distance(row, visible_rows),
                                    edge_distance(column, visible_cells),
                                ],
                                [visible_rows, visible_cells],
                                doc.scroll_line + row_at_pointer,
                            )
                        {
                            ui.request_repaint();
                        }
                        let line = (doc.scroll_line + row_at_pointer).min(doc.line_count() - 1);
                        let cell = doc.scroll_col
                            + column.clamp(0., visible_cells as f32).round() as usize;
                        let col = doc.column_at_cell(line, cell);
                        doc.select_to(line, col, if start_drag { shift } else { true });
                        doc.dragging = true;
                    }
                }

                // 键盘编辑与快捷键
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
                    doc.indent(shift);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Left) {
                    doc.move_horizontal(false, shift, command);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Right) {
                    doc.move_horizontal(true, shift, command);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Up) {
                    doc.move_vertical(-1, shift);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Down) {
                    doc.move_vertical(1, shift);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::WordLeft) {
                    doc.move_horizontal(false, shift, true);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::WordRight) {
                    doc.move_horizontal(true, shift, true);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::PageUp) {
                    doc.move_vertical(-(visible_rows as isize), shift);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::PageDown) {
                    doc.move_vertical(visible_rows as isize, shift);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::Home) {
                    doc.select_to(if command { 0 } else { doc.cursor_line }, 0, shift);
                    edited = true;
                }
                if ui.key_pressed_on(&canvas, Key::End) {
                    let line = if command {
                        doc.line_count() - 1
                    } else {
                        doc.cursor_line
                    };
                    doc.select_to(line, doc.line_char_len(line), shift);
                    edited = true;
                }
                if canvas.focused() {
                    if ui.shortcut_pressed(Shortcut::command('a'))
                        || ui.key_pressed_on(&canvas, Key::SelectAll)
                    {
                        doc.select_all();
                        edited = true;
                    }
                    if ui.shortcut_pressed(Shortcut::command('c'))
                        || ui.key_pressed_on(&canvas, Key::Copy)
                    {
                        ui.copy_text(doc.selected_text());
                    }
                    if (ui.shortcut_pressed(Shortcut::command('x'))
                        || ui.key_pressed_on(&canvas, Key::Cut))
                        && !doc.selection.is_empty()
                    {
                        ui.copy_text(doc.selected_text());
                        doc.delete_forward();
                        edited = true;
                    }
                    if ui.shortcut_pressed(Shortcut::command('f')) {
                        doc.find_open = true;
                    }
                    if ui.shortcut_pressed(Shortcut::command('z').shift()) {
                        edited |= doc.redo();
                    }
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
                    doc.stop_drag();
                    doc.ensure_cursor_visible(visible_rows);
                    doc.ensure_column_visible(visible_cells);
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
    let end_line = (doc.scroll_line + max_rows).min(doc.line_count());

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

        let code_x = rect.x + GUTTER_WIDTH + EDITOR_PAD_LEFT;
        let clip = Rect::new(code_x, rect.y, (rect.right() - code_x).max(0.), rect.h);
        let visible_cells = (clip.w / cell_w).ceil() as usize;
        let (line_text, first_char, first_cell) = doc.visible_line(line_idx, visible_cells);
        if let Some((from, to)) = doc.selected_columns(line_idx) {
            let left = code_x
                + (doc.display_column(line_idx, from) as f32 - doc.scroll_col as f32) * cell_w;
            let end = doc.display_column(line_idx, to.min(doc.line_char_len(line_idx)))
                + usize::from(to > doc.line_char_len(line_idx));
            let right = code_x + (end as f32 - doc.scroll_col as f32) * cell_w;
            let left = left.max(code_x);
            let right = right.min(rect.right());
            if right > left {
                frame.rect(
                    Rect::new(left, top_y, right - left, LINE_HEIGHT),
                    accent.alpha(0.20),
                );
            }
        }
        let spans = if first_char == 0 {
            doc.syntax_spans(line_idx, &line_text)
        } else {
            vec![shelly_editor::SyntaxSpan {
                start: 0,
                end: line_text.len(),
                kind: shelly_editor::TokenKind::Plain,
            }]
        };
        let cells = EditorDocument::rendered_cells(&line_text, first_cell);
        let mut span_idx = 0;
        for (byte, grapheme, cell, width) in cells {
            while span_idx + 1 < spans.len() && byte >= spans[span_idx].end {
                span_idx += 1;
            }
            let x = code_x + (cell as f32 - doc.scroll_col as f32) * cell_w;
            if x >= rect.right() {
                break;
            }
            if grapheme != " " && grapheme != "\t" && x + cell_w * width.max(1) as f32 > code_x {
                let color = palette.color_for(
                    spans
                        .get(span_idx)
                        .map_or(shelly_editor::TokenKind::Plain, |s| s.kind),
                );
                if grapheme.chars().count() == 1 {
                    frame.cell_char(
                        font,
                        (x, baseline),
                        cell_w,
                        width.max(1),
                        grapheme.chars().next().unwrap(),
                        color,
                        clip,
                    );
                } else {
                    frame.text(font, (x, baseline), grapheme, color, clip);
                }
            }
        }
        if line_idx == doc.cursor_line {
            let cx = code_x
                + (doc.display_column(line_idx, doc.cursor_col) as f32 - doc.scroll_col as f32)
                    * cell_w;
            if cx >= code_x && cx < rect.right() {
                frame.rounded(
                    Rect::new(cx, top_y + 2.0, 2.0, LINE_HEIGHT - 4.0),
                    1.0,
                    accent,
                );
            }
        }
    }
}
