//! The picker shares the terminal canvas (and its focus/IME), never layout space.
use cpui::{Color, CursorIcon, Font, IconName, Key, KeyCode, Painter, Rect, Shortcut, Ui, t};
use shelly_terminal::{engine::Suggestions, live::LiveTerminal};

const HEAD: f32 = 29.;
const ROW: f32 = 29.;
const PAD: f32 = 5.;

#[derive(Clone, Default)]
struct Navigation {
    revision: u64,
    selected: usize,
    shelf_version: u64,
    dismissed: bool,
    search: Option<Query>,
}

/// A canvas-local single-line editor. The canvas keeps OS focus so IME text,
/// committed characters and clipboard paste all use the same route.
#[derive(Clone, Default)]
struct Query {
    text: String,
    cursor: usize,
}

impl Query {
    fn insert(&mut self, text: &str) {
        let value: String = text
            .chars()
            .take(1024)
            .filter(|ch| !ch.is_control())
            .take(256usize.saturating_sub(self.text.chars().count()))
            .collect();
        self.text.insert_str(self.cursor, &value);
        self.cursor += value.len();
    }

    fn edit(&mut self, key: Key) {
        let prev = self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i);
        let next = self.cursor
            + self.text[self.cursor..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
        match key {
            Key::Left => self.cursor = prev,
            Key::Right => self.cursor = next,
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.text.len(),
            Key::Backspace => {
                self.text.drain(prev..self.cursor);
                self.cursor = prev;
            }
            Key::Delete => {
                self.text.drain(self.cursor..next);
            }
            _ => {}
        }
    }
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
    over_search: bool,
    // Keep swallowing the entire frame if a pending search closes or goes stale.
    capture: bool,
}

impl Picker {
    pub fn prepare(ui: &mut Ui<'_>, live: &LiveTerminal, allow: bool) -> Self {
        let mut nav = ui.local(("history-nav", live.identity), Navigation::default);
        let revision = live.snapshot.revision;
        let capture = nav.search.is_some();
        if nav.revision != revision {
            nav = Navigation {
                revision,
                dismissed: capture,
                ..Default::default()
            };
        }
        if ui.input().focus_lost || ui.input().secondary {
            nav.dismissed = true;
        }
        let max = live.history_rows;
        // A fast Tab followed by typing may arrive in a single CPUI frame.
        let opening = ui
            .input()
            .shortcuts
            .first()
            .is_some_and(|s| s.key == KeyCode::Named(Key::Tab) && s.mods == Default::default());
        let list = (allow
            && max > 0
            && !nav.dismissed
            && !live.find_open
            && (capture
                || opening
                || (ui.input().preedit.is_empty() && ui.input().text.is_empty())))
        .then(|| {
            live.engine
                .history_lookup(revision, nav.search.as_ref().map(|q| q.text.as_str()))
        })
        .flatten();
        if list.is_none() && capture {
            nav.dismissed = true;
        }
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
            over_search: false,
            capture,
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
            self.max.min(list.commands.len().max(1)),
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
        let field = Rect::new(x + PAD, y + 4., w - PAD * 2., HEAD - 7.);
        self.over_search = pointer.is_some_and(|(x, y)| field.contains(x, y));
        let editing = self.nav.search.is_some();
        if editing || self.over_search {
            p.rounded(
                field,
                6.,
                if editing {
                    bg.mix(accent, 0.085)
                } else {
                    theme.muted
                },
            );
        }
        p.icon(
            IconName::Search,
            Rect::new(x + 12., y + 8., 13., 13.),
            if editing { accent } else { muted },
        );
        let head_font = Font::ui(12.);
        let key_font = Font::ui(11.);
        let left = x + 33.;
        let hint = if editing {
            t!("history-confirm")
        } else {
            t!("history-keys")
        }
        .to_string();
        let key_width = p.measure(key_font, &hint);
        let mut text_width = w - 46.;
        if key_width + 108. < text_width {
            p.text(key_font, (x + w - key_width - 13., y + 8.), hint, muted);
            text_width -= key_width + 9.;
        }
        let preedit = p.ime().map_or("", |ime| ime.preedit());
        if let Some(query) = &self.nav.search {
            let mut before = query.text[..query.cursor].to_owned();
            before.extend(preedit.chars().take(256));
            // Keep the caret visible for wide glyphs and long clipboard text.
            let cursor = before.len();
            before.push_str(&query.text[query.cursor..]);
            let bounds: Vec<_> = before
                .char_indices()
                .map(|(i, _)| i)
                .chain([before.len()])
                .collect();
            let start = bounds[bounds.partition_point(|&offset| {
                offset < cursor && p.measure(head_font, &before[offset..cursor]) > text_width - 3.
            })];
            let cx = left + p.measure(head_font, &before[start..cursor]);
            let end = bounds[bounds.partition_point(|&offset| {
                offset <= cursor || p.measure(head_font, &before[start..offset]) <= text_width
            }) - 1];
            p.text(
                head_font,
                (left, y + 7.),
                &before[start..end],
                theme.foreground,
            );
            p.line((cx, y + 8.), (cx, y + 22.), 1.2, accent);
            p.ime_caret(Rect::new(cx, y + 7., 1., 16.));
        }
        if self
            .nav
            .search
            .as_ref()
            .is_none_or(|q| q.text.is_empty() && preedit.is_empty())
        {
            p.text(head_font, (left + 2., y + 7.), t!("history-search"), muted);
        }
        if list.commands.is_empty() {
            p.text(
                head_font,
                (x + 14., y + HEAD + 6.),
                t!("history-empty"),
                muted,
            );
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
            && let Some(bytes) = live.engine.history_fill(self.nav.revision, list, index)
        {
            if !live.input(bytes) {
                ui.toast(t!("terminal-input-full")).danger();
            }
        }
        self.nav.dismissed = true;
        ui.request_repaint();
    }

    pub fn pointer(&mut self, ui: &mut Ui<'_>, live: &LiveTerminal, canvas: &cpui::Response) {
        if !self.visible {
            if self.capture {
                self.nav.dismissed = true;
            }
            return;
        }
        ui.track_pointer(canvas);
        if self.over {
            ui.set_cursor(if self.over_search {
                CursorIcon::Text
            } else {
                CursorIcon::Pointer
            });
            if self.over_search && canvas.clicked() {
                self.focus_search(ui);
            } else if let Some(i) = self.click {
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
        if n == 0 {
            return;
        }
        self.nav.selected = (self.nav.selected + if down { 1 } else { n - 1 }) % n;
        ui.request_repaint();
    }

    pub fn captures_text(&self) -> bool {
        self.capture
    }

    pub fn focus_search(&mut self, ui: &mut Ui<'_>) {
        self.nav.dismissed = false;
        self.nav.search.get_or_insert_with(Query::default);
        self.capture = true;
        ui.request_repaint();
    }

    pub fn text(&mut self, ui: &mut Ui<'_>, value: &str) {
        if !self.nav.dismissed
            && let Some(query) = self.nav.search.as_mut()
        {
            query.insert(value);
            self.nav.selected = 0;
            ui.request_repaint();
        }
    }

    pub fn key(&mut self, ui: &mut Ui<'_>, live: &LiveTerminal, key: Shortcut) -> bool {
        if !self.visible || self.nav.dismissed {
            return self.capture;
        }
        if self.capture && (!ui.input().preedit.is_empty() || !ui.input().text.is_empty()) {
            // IME confirmation is not confirmation of the selected command.
            return true;
        }
        if key.mods != Default::default() {
            if self.capture && (key.mods.ctrl || key.mods.cmd) && key.key == KeyCode::Char('u') {
                self.nav.search = Some(Query::default());
                self.nav.selected = 0;
                ui.request_repaint();
            }
            return self.capture;
        }
        match key.key {
            KeyCode::Named(Key::Up) => self.step(ui, false),
            KeyCode::Named(Key::Down) => self.step(ui, true),
            KeyCode::Named(Key::Escape) => {
                self.nav.dismissed = true;
                ui.request_repaint();
            }
            KeyCode::Named(Key::Tab) if !self.capture => self.focus_search(ui),
            KeyCode::Named(Key::Tab | Key::Enter) if self.capture => {
                if self
                    .list
                    .as_ref()
                    .is_some_and(|list| !list.commands.is_empty())
                {
                    self.fill(ui, live, self.nav.selected)
                }
            }
            KeyCode::Named(k) if self.capture => {
                if let Some(query) = self.nav.search.as_mut() {
                    query.edit(k);
                    if matches!(k, Key::Backspace | Key::Delete) {
                        self.nav.selected = 0;
                    }
                    ui.request_repaint();
                }
            }
            _ => return self.capture,
        }
        true
    }

    pub fn finish(mut self, ui: &mut Ui<'_>, live: &LiveTerminal) {
        if self.nav.dismissed {
            self.nav.search = None;
        }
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
    fn local_query_edits_unicode_and_ignores_controls() {
        let mut q = Query::default();
        q.insert("a数据\r\n\t");
        q.edit(Key::Left);
        q.edit(Key::Backspace);
        q.insert("工具");
        assert_eq!(q.text, "a工具据");
        q.edit(Key::Delete);
        assert_eq!(q.text, "a工具");
        q.edit(Key::Home);
        q.edit(Key::Right);
        q.insert("b");
        assert_eq!(q.text, "ab工具");
    }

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
