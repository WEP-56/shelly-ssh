//! 无 GUI 耦合的 Alacritty 终端。后台喂字节，UI 每帧按 revision 取一次可见网格。

use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    grid::{Dimensions, Scroll},
    index::{Boundary, Column, Direction, Line, Point, Side},
    selection::{Selection, SelectionRange, SelectionType},
    term::{
        Config, RenderableCursor, Term, TermMode,
        cell::{Cell, Flags},
        color::Colors,
        search::RegexSearch,
    },
    vte::ansi::{ClearMode, Color, Handler, NamedColor, Processor, Rgb},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc,
};

pub use alacritty_terminal::{
    term::{TermMode as Mode, cell::Flags as CellFlags},
    vte::ansi::{Color as CellColor, CursorShape},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}
impl GridSize {
    pub fn new(cols: u16, rows: u16) -> Self {
        Self {
            cols: cols.clamp(1, 1000),
            rows: rows.clamp(1, 500),
            cell_width: 8,
            cell_height: 20,
        }
    }
}
impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

#[derive(Clone)]
struct Events(mpsc::Sender<Event>);
impl EventListener for Events {
    fn send_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

#[path = "history.rs"]
mod history;
pub use history::Suggestions;

struct Engine {
    history: Option<history::History>,
    term: Term<Events>,
    parser: Processor,
    events: mpsc::Receiver<Event>,
    size: GridSize,
    title: String,
}

#[derive(Clone)]
pub struct SharedTerminal {
    inner: Arc<Mutex<Engine>>,
    revision: Arc<AtomicU64>,
}
impl std::fmt::Debug for SharedTerminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedTerminal")
            .field("revision", &self.revision())
            .finish()
    }
}

#[derive(Clone, Debug)]
pub struct GridCell {
    pub row: i32,
    pub column: usize,
    pub cell: Cell,
    pub selected: bool,
}

#[derive(Clone)]
pub struct TerminalSnapshot {
    pub revision: u64,
    pub cells: Vec<GridCell>,
    pub cursor: RenderableCursor,
    pub mode: TermMode,
    pub display_offset: usize,
    pub size: GridSize,
    pub colors: Colors,
    pub title: String,
    pub selection: Option<SelectionRange>,
}

impl std::fmt::Debug for TerminalSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalSnapshot")
            .field("revision", &self.revision)
            .field("cells", &self.cells.len())
            .finish()
    }
}

impl SharedTerminal {
    /// Search scrollback with Alacritty's wrap-aware matcher, then expose the match as a selection.
    pub fn find(&self, query: &str, backwards: bool) -> Result<bool, String> {
        if query.is_empty() {
            return Ok(false);
        }
        if query.len() > 512 {
            return Err("搜索文本过长".into());
        }
        let literal: String = query
            .chars()
            .flat_map(|c| {
                if "\\.+*?()|[]{}^$#&-~".contains(c) {
                    vec!['\\', c]
                } else {
                    vec![c]
                }
            })
            .collect();
        let mut regex = RegexSearch::new(&format!("(?-i:{literal})")).map_err(|e| e.to_string())?;
        let mut engine = self.inner.lock().expect("terminal mutex");
        let term = &mut engine.term;
        let direction = if backwards {
            Direction::Left
        } else {
            Direction::Right
        };
        let range = term.selection.as_ref().and_then(|s| s.to_range(term));
        let origin = range
            .map(|range| {
                if backwards {
                    range.start.sub(term, Boundary::Grid, 1)
                } else {
                    range.end.add(term, Boundary::Grid, 1)
                }
            })
            .unwrap_or_else(|| Point::new(Line(-(term.grid().display_offset() as i32)), Column(0)));
        let Some(found) = term.search_next(
            &mut regex,
            origin,
            direction,
            if backwards { Side::Right } else { Side::Left },
            None,
        ) else {
            return Ok(false);
        };
        let mut selection = Selection::new(SelectionType::Simple, *found.start(), Side::Left);
        selection.update(*found.end(), Side::Right);
        term.selection = Some(selection);
        term.scroll_to_point(*found.start());
        self.bump();
        Ok(true)
    }

    /// Return only the visible URL under the pointer; clicking is handled explicitly by the UI.
    pub fn url_at(&self, row: usize, col: usize) -> Option<String> {
        let engine = self.inner.lock().ok()?;
        let term = &engine.term;
        let point = Point::new(
            Line(
                row.min(engine.size.rows as usize - 1) as i32 - term.grid().display_offset() as i32,
            ),
            Column(col.min(engine.size.cols as usize - 1)),
        );
        if let Some(link) = term.grid()[point].hyperlink() {
            return Some(link.uri().into());
        }
        let mut first = point;
        let mut last = point;
        let delimiter = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>');
        let mut cells = 0;
        while cells < 2048 {
            let previous = first.sub(term, Boundary::Grid, 1);
            if previous > first || delimiter(term.grid()[previous].c) {
                break;
            }
            if previous.line != first.line && !term.grid()[previous].flags.contains(Flags::WRAPLINE)
            {
                break;
            }
            first = previous;
            cells += 1;
        }
        cells = 0;
        while cells < 2048 {
            let next = last.add(term, Boundary::Grid, 1);
            if next < last || delimiter(term.grid()[next].c) {
                break;
            }
            if next.line != last.line && !term.grid()[last].flags.contains(Flags::WRAPLINE) {
                break;
            }
            last = next;
            cells += 1;
        }
        let mut text = String::new();
        let mut p = first;
        loop {
            let cell = &term.grid()[p];
            if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                text.push(cell.c);
            }
            if p == last {
                break;
            }
            p = p.add(term, Boundary::Grid, 1);
        }
        let text = text.trim_end_matches(['.', ',', ';', ':', ')', ']', '}']);
        (text.starts_with("https://") || text.starts_with("http://")).then(|| text.into())
    }
    pub fn new(size: GridSize) -> Self {
        let (tx, events) = mpsc::channel();
        let config = Config {
            scrolling_history: 10_000,
            semantic_escape_chars: format!(
                "{}，。、；：？！“”‘’（）《》【】─",
                alacritty_terminal::term::SEMANTIC_ESCAPE_CHARS
            ),
            ..Default::default()
        };
        Self {
            inner: Arc::new(Mutex::new(Engine {
                term: Term::new(config, &size, Events(tx)),
                parser: Processor::new(),
                history: None,
                events,
                size,
                title: String::new(),
            })),
            revision: Arc::new(AtomicU64::new(1)),
        }
    }
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }
    fn bump(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// 返回终端查询应答（如 DSR）；调用方原样写回同一 PTY。
    pub fn feed(&self, bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut engine = self.inner.lock().expect("terminal mutex");
        let Engine {
            term,
            parser,
            history,
            ..
        } = &mut *engine;
        if let Some(history) = history.as_mut().filter(|h| h.enabled) {
            for part in bytes.split_inclusive(|b| *b == 7) {
                parser.advance(term, part);
                history.feed(term, part);
            }
        } else {
            parser.advance(term, bytes);
        }
        let mut replies = Vec::new();
        while let Ok(event) = engine.events.try_recv() {
            match event {
                Event::PtyWrite(text) => replies.push(text.into_bytes()),
                Event::Title(title) => engine.title = title,
                Event::ResetTitle => engine.title.clear(),
                Event::TextAreaSizeRequest(format) => {
                    let size = engine.size;
                    replies.push(
                        format(WindowSize {
                            num_cols: size.cols,
                            num_lines: size.rows,
                            cell_width: size.cell_width,
                            cell_height: size.cell_height,
                        })
                        .into_bytes(),
                    );
                }
                Event::ColorRequest(index, format) => {
                    let color = engine.term.colors()[index]
                        .unwrap_or_else(|| indexed_color(index, [235, 235, 235], [22, 22, 21]));
                    replies.push(format(color).into_bytes());
                }
                // 远端 OSC52 不自动读取/改写本机剪贴板；本地复制与粘贴由用户动作触发。
                _ => {}
            }
        }
        self.bump();
        replies
    }

    pub fn snapshot(&self) -> TerminalSnapshot {
        let engine = self.inner.lock().expect("terminal mutex");
        let view = engine.term.renderable_content();
        let cells = view
            .display_iter
            .map(|indexed| GridCell {
                row: indexed.point.line.0 + view.display_offset as i32,
                column: indexed.point.column.0,
                selected: view.selection.is_some_and(|selection| {
                    selection.contains_cell(&indexed, view.cursor.point, view.cursor.shape)
                }),
                cell: indexed.cell.clone(),
            })
            .collect();
        TerminalSnapshot {
            revision: self.revision(),
            cells,
            cursor: view.cursor,
            mode: view.mode,
            display_offset: view.display_offset,
            size: engine.size,
            colors: *view.colors,
            title: engine.title.clone(),
            selection: view.selection,
        }
    }

    pub fn resize(&self, mut size: GridSize) -> bool {
        size.cols = size.cols.clamp(1, 1000);
        size.rows = size.rows.clamp(1, 500);
        let mut engine = self.inner.lock().expect("terminal mutex");
        if engine.size == size {
            return false;
        }
        if let Some(h) = &mut engine.history {
            h.invalidate();
        }
        engine.term.resize(size);
        engine.size = size;
        self.bump();
        true
    }
    pub fn scroll(&self, delta: i32) {
        self.inner
            .lock()
            .expect("terminal mutex")
            .term
            .scroll_display(Scroll::Delta(delta));
        self.bump();
    }
    pub fn bottom(&self) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        engine.term.scroll_display(Scroll::Bottom);
        engine.term.selection = None;
        self.bump();
    }
    pub fn clear(&self) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        engine.term.clear_screen(ClearMode::Saved);
        self.bump();
    }
    /// A new shell must not inherit an unfinished escape sequence or mouse/alternate-screen mode.
    pub fn reset_shell(&self) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        engine.parser = Processor::new();
        engine.history = None;
        engine.term.reset_state();
        engine.title.clear();
        while engine.events.try_recv().is_ok() {}
        self.bump();
    }
    pub fn select(&self, row: usize, col: usize, start: bool, semantic: bool, right_half: bool) {
        let mut engine = self.inner.lock().expect("terminal mutex");
        let point = Point::new(
            Line(
                row.min(engine.size.rows as usize - 1) as i32
                    - engine.term.grid().display_offset() as i32,
            ),
            Column(col.min(engine.size.cols as usize - 1)),
        );
        let side = if right_half { Side::Right } else { Side::Left };
        if start {
            engine.term.selection = Some(Selection::new(
                if semantic {
                    SelectionType::Semantic
                } else {
                    SelectionType::Simple
                },
                point,
                side,
            ));
        } else if let Some(selection) = &mut engine.term.selection {
            selection.update(point, side);
        }
        self.bump();
    }
    pub fn selected_text(&self) -> Option<String> {
        self.inner
            .lock()
            .expect("terminal mutex")
            .term
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }
    pub fn mode(&self) -> TermMode {
        *self.inner.lock().expect("terminal mutex").term.mode()
    }
    pub fn paste(&self, text: &str) -> Vec<u8> {
        let clean = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace(['\x1b', '\0'], "");
        if self.mode().contains(TermMode::BRACKETED_PASTE) {
            format!("\x1b[200~{clean}\x1b[201~").into_bytes()
        } else {
            clean.replace('\n', "\r").into_bytes()
        }
    }
}

pub fn resolve_color(
    color: Color,
    colors: &Colors,
    foreground: [u8; 3],
    background: [u8; 3],
    flags: Flags,
) -> [u8; 3] {
    let rgb = match color {
        Color::Spec(rgb) => rgb,
        Color::Indexed(index) => colors[index as usize]
            .unwrap_or_else(|| indexed_color(index as usize, foreground, background)),
        Color::Named(name) => {
            let mut index = name as usize;
            if flags.contains(Flags::BOLD) && index < 8 {
                index += 8;
            }
            colors[index].unwrap_or_else(|| indexed_color(index, foreground, background))
        }
    };
    let result = [rgb.r, rgb.g, rgb.b];
    if flags.contains(Flags::DIM) {
        result.map(|value| (value as f32 * 0.66) as u8)
    } else {
        result
    }
}

fn indexed_color(index: usize, fg: [u8; 3], bg: [u8; 3]) -> Rgb {
    const ANSI: [[u8; 3]; 16] = [
        [24, 24, 24],
        [205, 69, 69],
        [78, 168, 116],
        [219, 180, 83],
        [90, 144, 220],
        [180, 121, 203],
        [83, 177, 183],
        [210, 210, 210],
        [100, 100, 100],
        [242, 112, 112],
        [126, 211, 154],
        [246, 215, 120],
        [140, 180, 248],
        [215, 163, 232],
        [131, 220, 225],
        [255, 255, 255],
    ];
    let [r, g, b] = match index {
        0..=15 => ANSI[index],
        16..=231 => {
            let value = index - 16;
            let intensity = |n| if n == 0 { 0 } else { 55 + 40 * n as u8 };
            [
                intensity(value / 36),
                intensity(value / 6 % 6),
                intensity(value % 6),
            ]
        }
        232..=255 => [8 + 10 * (index - 232) as u8; 3],
        i if i == NamedColor::Background as usize => bg,
        259..=266 => ANSI[index - 259].map(|c| (c as f32 * 0.66) as u8),
        _ => fg,
    };
    Rgb { r, g, b }
}

#[cfg(test)]
#[path = "tests/engine.rs"]
mod tests;
