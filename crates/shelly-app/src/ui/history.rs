//! The picker shares the terminal canvas (and its focus/IME), never layout space.
use cpui::{Color, CursorIcon, Font, IconName, Key, KeyCode, Painter, Rect, Shortcut, Ui, t};
use shelly_terminal::{engine::Suggestions, live::LiveTerminal};

const HEAD: f32 = 29.;
const ROW: f32 = 29.;
const PAD: f32 = 5.;

#[derive(Clone, Copy, Default)]
struct Navigation {
    revision: u64,
    selected: usize,
    shelf_version: u64,
    dismissed: bool,
}

struct Layout {
    rect: Rect,
    rows: usize,
}

fn place((w, h): (f32, f32), caret: Rect, count: usize, reveal: f32) -> Option<Layout> {
    let above = caret.y - 10.;
    let below = h - caret.y - caret.h - 10.;
    let space = above.max(below);
    let rows = count.min(((space - HEAD - PAD) / ROW).floor().max(0.) as usize);
    if rows == 0 || w < 160. || caret.y < 0. || caret.y + caret.h > h {
        return None;
    }
    let width = (w - 12.).min(390.);
    let height = HEAD + rows as f32 * ROW + PAD;
    let x = (caret.x - 5.).clamp(6., w - width - 6.);
    let gap = 1. + 4. * reveal;
    let y = if below >= height || below >= above {
        caret.y + caret.h + gap
    } else {
        caret.y - height - gap
    };
    Some(Layout {
        rect: Rect::new(x, y, width, height),
        rows,
    })
}

pub(super) struct Picker {
    nav: Navigation,
    list: Option<Suggestions>,
    max: usize,
    show: f32,
    pointer: Option<(f32, f32)>,
    visible: bool,
    pub over: bool,
    click: Option<usize>,
}

impl Picker {
    pub fn prepare(ui: &mut Ui<'_>, live: &LiveTerminal, allow: bool) -> Self {
        let mut nav = ui.local(("history-nav", live.identity), Navigation::default);
        let revision = live.snapshot.revision;
        if nav.revision != revision {
            nav = Navigation {
                revision,
                ..Default::default()
            };
        }
        if ui.input().focus_lost || ui.input().secondary {
            nav.dismissed = true;
        }
        let max = live.history_rows;
        let list = (allow
            && max > 0
            && !nav.dismissed
            && !live.find_open
            && ui.input().preedit.is_empty()
            && ui.input().text.is_empty())
        .then(|| live.engine.history_suggestions(revision))
        .flatten();
        if let Some(list) = &list
            && nav.shelf_version != list.version
        {
            nav.selected = 0;
            nav.shelf_version = list.version;
        }
        let show = ui.animate(
            ("history-show", live.identity),
            if list.is_some() { 1. } else { 0. },
        );
        Self {
            nav,
            list,
            max,
            show,
            pointer: ui.pointer(),
            visible: false,
            over: false,
            click: None,
        }
    }

    pub fn paint(&mut self, p: &mut Painter<'_>, caret: Rect) {
        let response = p.response();
        let Some(list) = &self.list else { return };
        if !response.focused() {
            return;
        }
        let Some(Layout { rect, rows }) = place(
            p.size(),
            caret,
            self.max.min(list.commands.len()),
            self.show,
        ) else {
            return;
        };
        self.visible = true;
        let theme = *p.theme();
        let origin = response.rect();
        let pointer = self
            .pointer
            .filter(|_| response.hovered())
            .map(|(x, y)| (x - origin.x, y - origin.y));
        self.over = pointer.is_some_and(|(x, y)| rect.contains(x, y));
        let bg = theme.surface;
        let muted = theme.muted_foreground;
        let accent = if theme.is_dark() {
            Color::hex(0x90BCFF)
        } else {
            Color::hex(0x265BAD)
        };
        let x = rect.x;
        let y = rect.y;
        let w = rect.w;
        let h = rect.h;
        for n in [5., 3., 1.] {
            p.rounded(
                Rect::new(x - n, y - n + 2., w + 2. * n, h + 2. * n),
                10. + n,
                theme.shadow.alpha(0.028 * self.show),
            );
        }
        p.rounded(rect, 11., theme.border);
        p.rounded(Rect::new(x + 1., y + 1., w - 2., h - 2.), 10., bg);
        let heading = t!("history-title").to_string();
        let hint = t!("history-keys").to_string();
        let head_font = Font::ui(12.);
        let key_font = Font::ui(11.);
        let title_width = p.measure(head_font, &heading);
        p.text(head_font, (x + 13., y + 7.), heading, muted);
        let key_width = p.measure(key_font, &hint);
        if key_width + title_width + 40. < w {
            p.text(key_font, (x + w - key_width - 13., y + 8.), hint, muted);
        }
        let start = self.nav.selected / rows * rows;
        let font = Font::mono(13.);
        let cell = p.measure(font, "M").max(1.);
        let limit = ((w - 54.) / cell).floor() as usize;
        for (i, cmd) in list.commands.iter().enumerate().skip(start).take(rows) {
            let top = y + HEAD + (i - start) as f32 * ROW;
            let row = Rect::new(x + PAD, top, w - 2. * PAD, ROW - 1.);
            let hovered = pointer.is_some_and(|(x, y)| row.contains(x, y));
            let selected = self.nav.selected == i;
            if selected || hovered {
                p.rounded(
                    row,
                    7.,
                    if selected {
                        bg.mix(accent, 0.13)
                    } else {
                        theme.muted
                    },
                );
            }
            if hovered && response.clicked() {
                self.click = Some(i);
            }
            p.icon(
                IconName::History,
                Rect::new(x + 13., top + 7., 14., 14.),
                if selected { accent } else { muted },
            );
            let text = shorten(cmd, limit);
            p.text(
                font,
                (x + 35., top + 6.),
                text,
                if selected { accent } else { theme.foreground },
            );
        }
        if list.commands.len() > rows {
            let total = list.commands.len() as f32;
            let track = rows as f32 * ROW;
            let thumb = (track * rows as f32 / total).max(6.);
            let travel = (track - thumb) * self.nav.selected as f32 / (total - 1.);
            p.rounded(
                Rect::new(x + w - 5., y + HEAD + travel, 2., thumb),
                1.,
                muted.alpha(0.45),
            );
        }
    }

    fn fill(&mut self, ui: &mut Ui<'_>, live: &LiveTerminal, index: usize) {
        if let Some(list) = &self.list
            && let Some(bytes) = live.engine.history_suffix(self.nav.revision, list, index)
        {
            // A printable suffix only. No Enter, no cursor editing, no command execution.
            if !live.input(bytes) {
                ui.toast(t!("terminal-input-full")).danger();
            }
        }
        self.nav.dismissed = true;
        ui.request_repaint();
    }

    pub fn pointer(&mut self, ui: &mut Ui<'_>, live: &LiveTerminal, canvas: &cpui::Response) {
        if !self.visible {
            return;
        }
        ui.track_pointer(canvas);
        if self.over {
            ui.set_cursor(CursorIcon::Pointer);
            if let Some(i) = self.click {
                self.fill(ui, live, i);
            } else if ui.input().scroll.abs() > 0.1 {
                self.step(ui, ui.input().scroll > 0.);
            }
        } else if ui.input().pressed {
            self.nav.dismissed = true;
        }
    }

    fn step(&mut self, ui: &mut Ui<'_>, down: bool) {
        let Some(list) = &self.list else { return };
        let n = list.commands.len();
        self.nav.selected = (self.nav.selected + if down { 1 } else { n - 1 }) % n;
        ui.request_repaint();
    }

    pub fn key(&mut self, ui: &mut Ui<'_>, live: &LiveTerminal, key: Shortcut) -> bool {
        if !self.visible || self.nav.dismissed || key.mods != Default::default() {
            return false;
        }
        match key.key {
            KeyCode::Named(Key::Up) => self.step(ui, false),
            KeyCode::Named(Key::Down) => self.step(ui, true),
            KeyCode::Named(Key::Escape) => {
                self.nav.dismissed = true;
                ui.request_repaint();
            }
            KeyCode::Named(Key::Tab) => self.fill(ui, live, self.nav.selected),
            _ => return false,
        }
        true
    }

    pub fn finish(self, ui: &mut Ui<'_>, live: &LiveTerminal) {
        ui.local_mut(("history-nav", live.identity), Navigation::default, |v| {
            *v = self.nav
        });
    }
}

// Truncate at UTF-8 boundaries; reserve two cells for wide glyphs.
fn shorten(cmd: &str, limit: usize) -> String {
    let mut cells = 0;
    let mut last = 0;
    for (offset, c) in cmd.char_indices() {
        cells += if c.is_ascii() { 1 } else { 2 };
        if cells > limit {
            return format!("{}…", &cmd[..last]);
        }
        if cells < limit {
            last = offset + c.len_utf8();
        }
    }
    cmd.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn truncate_unicode_on_boundaries() {
        assert_eq!(shorten("测试跨端", 5), "测试…");
        assert_eq!(shorten("中", 2), "中");
    }

    #[test]
    fn picker_respects_edges_and_never_hides_the_active_line() {
        let bounds = (620., 320.);
        let near_top = place(bounds, Rect::new(80., 24., 8., 20.), 4, 1.).unwrap();
        assert!(near_top.rect.y >= 44.);
        assert_eq!(near_top.rows, 4);
        let near_bottom = place(bounds, Rect::new(602., 290., 8., 20.), 4, 1.).unwrap();
        assert!(near_bottom.rect.y + near_bottom.rect.h < 290.);
        assert!(near_bottom.rect.x + near_bottom.rect.w < 620.);
        let small = place((200., 120.), Rect::new(80., 82., 8., 20.), 4, 1.).unwrap();
        assert_eq!(small.rows, 1);
        assert!(place((160., 64.), Rect::new(8., 18., 8., 20.), 4, 1.).is_none());
    }
}
