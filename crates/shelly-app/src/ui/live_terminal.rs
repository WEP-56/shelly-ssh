//! 真实终端仍使用既有 custom + canvas 双层范式，只把数据源换成 VT 网格。
use super::terminal_stage::TerminalActions;
use crate::theme::TerminalPalette;
use cpui::{
    Color, CursorIcon, CustomOptions, Font, Frame, IconName, Key, KeyCode, Rect, Sizing, Ui, t,
};
use shelly_domain::CursorStyle;
use shelly_terminal::{
    ConnectionState, TerminalPane,
    engine::{CellFlags, CursorShape, GridSize, Mode, TerminalSnapshot, resolve_color},
    keys::{Modifiers, TerminalKey, encode},
};

pub fn render(
    ui: &mut Ui<'_>,
    tag: u32,
    pane: &mut TerminalPane,
    palette: TerminalPalette,
    font_size: u32,
    active: bool,
    actions: &mut TerminalActions,
) -> bool {
    let modal_open = super::modal_open(ui);
    let state = pane.connection_state;
    let live = pane.live.as_mut().expect("live terminal");
    live.refresh();
    let view = live.snapshot.clone();
    if let Some(result) = live.engine.take_history_import() {
        match result {
            Ok(count) => {
                ui.toast(t!("history-imported", count = count.to_string()))
                    .success();
            }
            Err(()) => {
                ui.toast(t!("history-failed")).danger();
            }
        }
    }
    let mut focus = false;
    let mut resized = None;
    let mut cell_width = font_size as f32 * 0.6;
    let line_h = (font_size as f32 * 1.55).round();
    let rev = view
        .revision
        .wrapping_mul(997)
        .wrapping_add(live.identity.wrapping_mul(1_000_003))
        .wrapping_add(font_size as u64 * 7)
        .wrapping_add(u64::from(active))
        .wrapping_add((palette.bg.r * 255.) as u64 * 31);
    ui.stack()
        .fill()
        .rounded_lg()
        .bg(palette.bg)
        .overflow_hidden()
        .children(|ui| {
            ui.custom(
                tag,
                Sizing::FILL,
                Sizing::FILL,
                CustomOptions::new().revision(rev),
            );
            let mut picker = super::history::Picker::prepare(
                ui,
                live,
                active && !modal_open && state == ConnectionState::Connected,
            );
            let canvas = ui
                .canvas(Sizing::FILL, Sizing::FILL)
                .ime()
                .keys(&[
                    Key::Tab,
                    Key::Escape,
                    Key::PageUp,
                    Key::PageDown,
                    Key::F1,
                    Key::F2,
                    Key::F3,
                    Key::F4,
                    Key::F5,
                    Key::F6,
                    Key::F7,
                    Key::F8,
                    Key::F9,
                    Key::F10,
                    Key::F11,
                    Key::F12,
                ])
                .paint(|p| {
                    let font = Font::mono(font_size as f32);
                    cell_width = p.measure(font, "M").max(1.0);
                    let (w, h) = p.size();
                    resized = Some(GridSize {
                        cols: ((w - 28.0) / cell_width).floor().clamp(1., 1000.) as u16,
                        rows: ((h - 24.0) / line_h).floor().clamp(1., 500.) as u16,
                        cell_width: cell_width.round() as u16,
                        cell_height: line_h as u16,
                    });
                    if let Some(ime) = p.ime() {
                        let row = view.cursor.point.line.0 + view.display_offset as i32;
                        if row >= 0 && row < view.size.rows as i32 {
                            let x = 14.0 + view.cursor.point.column.0 as f32 * cell_width;
                            let y = 12.0 + row as f32 * line_h;
                            if !picker.captures_text() && !ime.preedit().is_empty() {
                                p.text(font, (x, y), ime.preedit(), palette.fg);
                            }
                            let caret = Rect::new(x, y, cell_width, line_h);
                            p.ime_caret(caret);
                            picker.paint(p, caret);
                        }
                    }
                });
            if let Some(size) = resized {
                if canvas.rect().w > 30.0 && canvas.rect().h > 24.0 {
                    live.resize(size);
                }
            }
            if canvas.hovered() {
                ui.set_cursor(CursorIcon::Text);
            }
            picker.pointer(ui, live, &canvas);
            let coords = ui
                .pointer()
                .map(|(x, y)| {
                    let rect = canvas.rect();
                    (
                        ((x - rect.x - 14.) / cell_width).floor().max(0.) as usize,
                        ((y - rect.y - 12.) / line_h).floor().max(0.) as usize,
                    )
                })
                .map(|(col, row)| {
                    (
                        col.min(view.size.cols as usize - 1),
                        row.min(view.size.rows as usize - 1),
                    )
                });
            let link = if !picker.over && canvas.hovered() && ui.input().command {
                coords
                    .and_then(|(col, row)| live.engine.url_at(row, col))
                    .filter(|url| shelly_win32::clipboard::web_url(url))
            } else {
                None
            };
            if link.is_some() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            focus |= canvas.focused();
            if !modal_open
                && (canvas.clicked()
                    || canvas.secondary_clicked()
                    || canvas.pressed()
                    || canvas.hovered() && ui.input().middle_pressed)
            {
                ui.focus(&canvas);
                focus = true;
            }
            if !modal_open
                && canvas.clicked()
                && let Some(link) = &link
            {
                shelly_win32::clipboard::open_url(link);
            }
            let reporting = !modal_open
                && link.is_none()
                && !ui.input().shift
                && state == ConnectionState::Connected
                && view.mode.intersects(Mode::MOUSE_MODE);
            if !modal_open
                && (reporting && view.mode.contains(Mode::MOUSE_MOTION) || ui.input().command)
            {
                ui.track_pointer(&canvas);
            }
            super::terminal_mouse::update(
                live,
                ui.input(),
                coords,
                canvas.hovered(),
                reporting,
                view.mode,
            );
            if !picker.over && !modal_open && link.is_none() {
                if let Some((col, row)) = coords {
                    if !reporting && (canvas.pressed() || canvas.double_clicked()) {
                        let x = ui.pointer().unwrap().0;
                        live.engine.select(
                            row,
                            col,
                            ui.input().pressed || canvas.double_clicked(),
                            canvas.double_clicked(),
                            ((x - canvas.rect().x - 14.) / cell_width).fract() >= 0.5,
                        );
                    }
                }
                if canvas.hovered() && ui.input().scroll.abs() > 0.1 {
                    let delta = -(ui.input().scroll / 28.).round() as i32;
                    if reporting {
                        if let Some((col, row)) = coords {
                            for _ in 0..delta.unsigned_abs().min(20) {
                                if let Some(bytes) = shelly_terminal::mouse::encode(
                                    shelly_terminal::mouse::MouseEvent::Wheel(delta > 0),
                                    col,
                                    row,
                                    Modifiers {
                                        ctrl: ui.input().modifiers.ctrl,
                                        alt: ui.input().modifiers.alt,
                                        shift: false,
                                    },
                                    view.mode,
                                ) {
                                    live.mouse_input(bytes);
                                }
                            }
                        }
                    } else {
                        live.engine.scroll(delta);
                    }
                }
            }
            if canvas.focused() && !modal_open && state == ConnectionState::Connected {
                let shortcuts = ui.input().shortcuts.clone();
                let mut encoded_text = false;
                let pasted = shortcuts.iter().any(|sc| {
                    matches!(sc.key, KeyCode::Char('v')) && (sc.mods.ctrl || sc.mods.cmd)
                });
                for shortcut in shortcuts {
                    if picker.key(ui, live, shortcut) {
                        continue;
                    }
                    let m = shortcut.mods;
                    if let KeyCode::Char(ch) = shortcut.key {
                        if (m.ctrl || m.cmd)
                            && matches!(ch, 'd' | 'e' | 'i' | 'k' | ',' | '\\')
                            && !m.shift
                        {
                            continue;
                        }
                        if (m.ctrl || m.cmd) && ch == 'f' {
                            live.find_open = true;
                            continue;
                        }
                        if (m.ctrl || m.cmd) && ch == 'v' {
                            continue;
                        }
                        if (m.ctrl || m.cmd) && ch == 'c' {
                            if let Some(text) = live.engine.selected_text() {
                                actions.copy_text = Some(text);
                                continue;
                            }
                            if m.shift {
                                continue;
                            }
                        }
                    }
                    if let Some(key) = map_key(shortcut.key) {
                        if let Some(bytes) = encode(
                            key,
                            Modifiers {
                                ctrl: m.ctrl,
                                alt: m.alt,
                                shift: m.shift,
                            },
                            view.mode,
                        ) {
                            if live.history_rows > 0 {
                                if shortcut.key == KeyCode::Named(Key::Enter)
                                    && m == Default::default()
                                    && !pasted
                                {
                                    live.engine.history_submit();
                                } else if ((m.ctrl || m.cmd)
                                    && matches!(shortcut.key, KeyCode::Char('c' | 'd' | 'z')))
                                    || matches!(shortcut.key, KeyCode::Named(Key::Enter))
                                {
                                    live.engine.history_cancel_line();
                                }
                            }
                            encoded_text |= matches!(shortcut.key, KeyCode::Char(_));
                            if !live.input(bytes) {
                                ui.toast(t!("terminal-input-full")).danger();
                            }
                        }
                    }
                }
                if picker.captures_text() {
                    if let Some(ime) = ui.ime_on(&canvas)
                        && !ime.text().is_empty()
                    {
                        let value = ime.text().to_owned();
                        picker.text(ui, &value);
                    }
                } else if !encoded_text
                    && let Some(ime) = ui.ime_on(&canvas)
                    && !ime.text().is_empty()
                {
                    let text = ime.text().to_owned();
                    if live.history_rows > 0 && !text.contains(['\r', '\n']) {
                        live.engine.history_begin_edit();
                    }
                    let bytes = if pasted || text.contains(['\r', '\n']) {
                        if text.contains(['\r', '\n']) {
                            live.engine.history_cancel_line();
                        }
                        live.engine.paste(&text)
                    } else {
                        text.into_bytes()
                    };
                    if !live.input(bytes) {
                        ui.toast(t!("terminal-input-full")).danger();
                    }
                }
            }
            if !view.mode.intersects(Mode::MOUSE_MODE) || ui.input().shift {
                ui.context_menu(&canvas).children(|ui| {
                    if ui
                        .menu_item(t!("terminal-paste"))
                        .icon(IconName::Clipboard)
                        .clicked()
                    {
                        if let Some(text) = shelly_win32::clipboard::text() {
                            ui.focus(&canvas);
                            if text.contains(['\r', '\n']) {
                                live.engine.history_cancel_line();
                            }
                            if !live.input(live.engine.paste(&text)) {
                                ui.toast(t!("terminal-input-full")).danger();
                            }
                        } else {
                            ui.toast(t!("terminal-clipboard-empty")).danger();
                        }
                    }
                    if live.history_rows > 0
                        && state == ConnectionState::Connected
                        && !live.find_open
                        && live.engine.history_at_prompt()
                        && ui
                            .menu_item(t!("history-search"))
                            .icon(IconName::Search)
                            .clicked()
                    {
                        live.engine.history_begin_edit();
                        if live
                            .engine
                            .history_lookup(live.snapshot.revision, Some(""))
                            .is_some()
                        {
                            picker.focus_search(ui);
                            ui.focus(&canvas);
                        } else {
                            ui.toast(t!("history-locked")).danger();
                        }
                    }
                    if live.history_rows == 0
                        && state == ConnectionState::Connected
                        && ui
                            .menu_item(t!("history-settings"))
                            .icon(IconName::History)
                            .clicked()
                    {
                        actions.history_settings = true;
                    }
                    if live.history_rows > 0
                        && state == ConnectionState::Connected
                        && ui
                            .menu_item(t!("history-hook"))
                            .icon(IconName::History)
                            .clicked()
                    {
                        if let Some(hook) = live
                            .engine
                            .history_hook(&uuid::Uuid::new_v4().simple().to_string())
                        {
                            if live.engine.history_at_prompt() {
                                // Fill, never execute. The user can inspect, cancel or press Enter.
                                if live.input(live.engine.paste(&hook)) {
                                    ui.toast(t!("history-review"));
                                } else {
                                    ui.toast(t!("terminal-input-full")).danger();
                                }
                            } else {
                                ui.copy_text(hook);
                                ui.toast(t!("history-copied"));
                            }
                            ui.focus(&canvas);
                        } else {
                            ui.toast(t!("history-locked")).danger();
                        }
                    }
                    if ui.menu_item(t!("terminal-find")).clicked() {
                        live.find_open = true;
                    }

                    if ui
                        .menu_item(t!("terminal-copy-selection"))
                        .icon(IconName::Copy)
                        .clicked()
                    {
                        actions.copy_text = live.engine.selected_text();
                    }
                    if ui.menu_item(t!("menu-clear-buffer")).clicked() {
                        live.engine.clear();
                    }
                    if ui.menu_item(t!("menu-reconnect")).clicked() {
                        actions.reconnect = Some(tag == super::terminal_stage::TAG_TERM_SECONDARY);
                    }
                });
            }
            picker.finish(ui, live);
            if live.find_open {
                let surface = ui.theme().surface;
                ui.row()
                    .self_start()
                    .justify_self_end()
                    .offset(-12, 36)
                    .w(320)
                    .gap(4)
                    .p(5)
                    .rounded_md()
                    .bg(surface)
                    .children(|ui| {
                        let submit = ui
                            .text_input(&mut live.find_query)
                            .placeholder(t!("terminal-find"))
                            .autofocus()
                            .submitted();
                        let previous = ui.button("↑").small().clicked();
                        let next = ui.button("↓").small().clicked();
                        if submit || previous || next {
                            match live.engine.find(&live.find_query, previous) {
                                Ok(true) => {}
                                Ok(false) => {
                                    ui.toast(t!("terminal-no-match"));
                                }
                                Err(error) => {
                                    ui.toast(error).danger();
                                }
                            }
                        }
                        if ui.button("×").ghost().small().clicked() {
                            live.find_open = false;
                            ui.focus(&canvas);
                        }
                    });
            }
            ui.row()
                .self_start()
                .justify_self_end()
                .offset(-10, 8)
                .children(|ui| match state {
                    ConnectionState::Connecting => {
                        ui.spinner().size(12);
                    }
                    ConnectionState::Disconnected => {
                        if ui.button(t!("terminal-reconnect")).small().clicked() {
                            actions.reconnect =
                                Some(tag == super::terminal_stage::TAG_TERM_SECONDARY);
                        }
                    }
                    ConnectionState::Connected => {}
                });
        });
    live.refresh();
    focus
}

pub fn paint(
    frame: &mut Frame<'_>,
    rect: Rect,
    view: &TerminalSnapshot,
    palette: TerminalPalette,
    font_size: u32,
    style: CursorStyle,
    active: bool,
) {
    let font = Font::mono(font_size as f32);
    let metrics = frame.metrics(font);
    let cell_w = metrics.cell.max(1.0);
    let line_h = (font_size as f32 * 1.55).round();
    let rgb = |c: Color| [(c.r * 255.) as u8, (c.g * 255.) as u8, (c.b * 255.) as u8];
    let color = |[r, g, b]: [u8; 3]| Color::hex((r as u32) << 16 | (g as u32) << 8 | b as u32);
    frame.rect(rect, palette.bg);
    for item in &view.cells {
        if item.row < 0 || item.row >= view.size.rows as i32 {
            continue;
        }
        let cell = &item.cell;
        let flags = cell.flags;
        // 宽字符已占两格；再绘制尾随占位格背景会擦掉汉字右半边。
        if flags.contains(CellFlags::WIDE_CHAR_SPACER) {
            continue;
        }
        let x = rect.x + 14. + item.column as f32 * cell_w;
        let y = rect.y + 12. + item.row as f32 * line_h;
        let width = if flags.contains(CellFlags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let mut fg = color(resolve_color(
            cell.fg,
            &view.colors,
            rgb(palette.fg),
            rgb(palette.bg),
            flags,
        ));
        let mut bg = color(resolve_color(
            cell.bg,
            &view.colors,
            rgb(palette.fg),
            rgb(palette.bg),
            CellFlags::empty(),
        ));
        if flags.contains(CellFlags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if item.selected {
            bg = palette.fg;
            fg = palette.bg;
        }
        let box_rect = Rect::new(x, y, cell_w * width as f32, line_h);
        frame.rect(box_rect.intersect(rect), bg);
        if flags.intersects(
            CellFlags::WIDE_CHAR_SPACER | CellFlags::LEADING_WIDE_CHAR_SPACER | CellFlags::HIDDEN,
        ) {
            continue;
        }
        let mut face = font;
        if flags.contains(CellFlags::BOLD) {
            face = face.bold();
        }
        if flags.contains(CellFlags::ITALIC) {
            face = face.italic();
        }
        let baseline = y + metrics.ascent + (line_h - metrics.ascent - metrics.descent) / 2.;
        if let Some(zero) = cell.zerowidth() {
            let text: String = std::iter::once(cell.c)
                .chain(zero.iter().copied())
                .collect();
            frame.cell_text(face, (x, baseline), cell_w, width, &text, fg, rect);
        } else if cell.c != ' ' {
            frame.cell_char(face, (x, baseline), cell_w, width, cell.c, fg, rect);
        }
        if flags.intersects(CellFlags::ALL_UNDERLINES) {
            frame.rect(
                Rect::new(x, y + line_h - 2., cell_w * width as f32, 1.).intersect(rect),
                fg,
            );
        }
        if flags.contains(CellFlags::STRIKEOUT) {
            frame.rect(
                Rect::new(x, y + line_h * 0.5, cell_w * width as f32, 1.).intersect(rect),
                fg,
            );
        }
    }
    let row = view.cursor.point.line.0 + view.display_offset as i32;
    if view.cursor.shape != CursorShape::Hidden && row >= 0 && row < view.size.rows as i32 {
        let x = rect.x + 14. + view.cursor.point.column.0 as f32 * cell_w;
        let y = rect.y + 12. + row as f32 * line_h;
        let caret = Rect::new(x, y, cell_w, line_h).intersect(rect);
        let shape = match view.cursor.shape {
            CursorShape::Beam => CursorStyle::Bar,
            CursorShape::Underline => CursorStyle::Underline,
            _ => style,
        };
        if !active {
            let hole = frame.covered(caret.inset(1., 1.), 0.);
            frame.rect_except(caret, 0., palette.fg, hole);
        } else {
            match shape {
                CursorStyle::Bar => {
                    frame.rect(Rect::new(x, y, 2., line_h).intersect(rect), palette.fg)
                }
                CursorStyle::Underline => frame.rect(
                    Rect::new(x, y + line_h - 2., cell_w, 2.).intersect(rect),
                    palette.fg,
                ),
                CursorStyle::Block => frame.rect(caret, palette.fg.alpha(0.5)),
            }
        }
    }
}

fn map_key(key: KeyCode) -> Option<TerminalKey> {
    Some(match key {
        KeyCode::Char(ch) => TerminalKey::Char(ch),
        KeyCode::Named(key) => match key {
            Key::Enter => TerminalKey::Enter,
            Key::Backspace => TerminalKey::Backspace,
            Key::Delete => TerminalKey::Delete,
            Key::Tab => TerminalKey::Tab,
            Key::Escape => TerminalKey::Escape,
            Key::Left => TerminalKey::Left,
            Key::Right => TerminalKey::Right,
            Key::Up => TerminalKey::Up,
            Key::Down => TerminalKey::Down,
            Key::Home => TerminalKey::Home,
            Key::End => TerminalKey::End,
            Key::PageUp => TerminalKey::PageUp,
            Key::PageDown => TerminalKey::PageDown,
            Key::F1 => TerminalKey::Function(1),
            Key::F2 => TerminalKey::Function(2),
            Key::F3 => TerminalKey::Function(3),
            Key::F4 => TerminalKey::Function(4),
            Key::F5 => TerminalKey::Function(5),
            Key::F6 => TerminalKey::Function(6),
            Key::F7 => TerminalKey::Function(7),
            Key::F8 => TerminalKey::Function(8),
            Key::F9 => TerminalKey::Function(9),
            Key::F10 => TerminalKey::Function(10),
            Key::F11 => TerminalKey::Function(11),
            Key::F12 => TerminalKey::Function(12),
            _ => return None,
        },
    })
}
