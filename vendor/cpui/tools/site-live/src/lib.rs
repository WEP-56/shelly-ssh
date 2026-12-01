//! The documentation site's live examples: the catalog rows on the component pages, the gallery
//! on the landing page and the icon browser on the icons page, each a window of one app that runs
//! for the whole visit. Built by `scripts/web.sh site`.
//! Empty outside the browser.
#![cfg(target_arch = "wasm32")]

#[path = "../../../crates/cpui/examples/common/catalog.rs"]
mod catalog;
#[path = "../../../crates/cpui/examples/common/gallery.rs"]
mod gallery;
#[path = "../../../crates/cpui/examples/common/icons.rs"]
mod icons;
#[path = "../../../assets/fonts.rs"]
mod web_fonts;

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::Entry;

use catalog::{Alone, Catalog};
use cpui::{
    App, Appearance, Color, Frame, IconCategory, Locale, Options, Rect, Theme, Ui, Waker, Window,
};
use wasm_bindgen::prelude::wasm_bindgen;

/// What a window shows.
enum Shown {
    /// A catalog row.
    Row(Alone),
    /// A view of a page, with its text in Chinese if `chinese`. `resized`, if any, is called with
    /// the content's height whenever it changes, for the page to make the canvas as tall.
    Tall {
        view: View,
        chinese: bool,
        resized: Option<js_sys::Function>,
    },
}

/// A view that the page sizes to its content.
#[derive(Clone, Copy)]
enum View {
    Gallery,
    /// The icon browser: every category, or only the given one.
    Icons(Option<IconCategory>),
}

/// What the page asked for, read by the app at its next frame.
#[derive(Default)]
struct Page {
    /// What each window shows, and what to call once it has drawn.
    windows: HashMap<Window, (Shown, Option<js_sys::Function>)>,
    /// Windows to open and close; only a frame can do either.
    opening: Vec<(Window, Options)>,
    closing: Vec<Window>,
    dark: bool,
    /// `None` until the first frame.
    waker: Option<Waker>,
    running: bool,
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page::default());
}

/// The site's page background, light and dark: `--background` in its `custom.css`.
const PAPER: (u32, u32) = (0xffffff, 0x0a0a0a);

/// Sets what every window of the page shares: the page's theme, the page's background as the
/// window background, so that an example sits on the page without a frame, and the fonts.
fn on_page(options: Options, dark: bool) -> Options {
    let light = Theme {
        background: Color::hex(PAPER.0),
        ..Theme::light()
    };
    let night = Theme {
        background: Color::hex(PAPER.1),
        ..Theme::dark()
    };
    options
        .themes(light, night)
        .appearance(appearance(dark))
        .fonts(web_fonts::set())
}

fn appearance(dark: bool) -> Appearance {
    if dark {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

/// Starts the app in the page's canvas with id `host`, once for the whole visit: the site moves
/// between pages without loading them, and the app lives on with them. The host canvas stays
/// empty; every example is a window of its own, opened by [`show`] and closed by [`close`].
#[wasm_bindgen]
pub fn start(host: String) {
    let dark = PAGE
        .with_borrow_mut(|page| (!std::mem::replace(&mut page.running, true)).then_some(page.dark));
    let Some(dark) = dark else {
        return;
    };
    let options = on_page(Options::new("").canvas(host.as_str()), dark);
    let app = Live {
        catalog: Catalog::new(),
        tall: HashMap::new(),
        dark: HashMap::new(),
    };
    // Returns at once in a browser; errors go to the console.
    let _ = cpui::run(options, app);
}

/// Opens a window in `canvas` for `shown`, calling `shown_call` after its first frame.
fn open(canvas: &str, shown: Shown, call: js_sys::Function) {
    let window = Window::named(canvas);
    let mut options = Options::new("").canvas(canvas);
    if let Shown::Tall { chinese: true, .. } = shown {
        options = options.locale(Locale::zh_cn());
    }
    PAGE.with_borrow_mut(|page| {
        page.windows.insert(window, (shown, Some(call)));
        page.opening.push((window, on_page(options, page.dark)));
        if let Some(waker) = &page.waker {
            waker.wake();
        }
    });
}

/// Shows catalog row `row` in the page's canvas with id `canvas`, once [`start`] has run.
///
/// `ink` is what the row draws, as x, y, width and height from where its layout starts; it is
/// centered. `top` is its distance from the top of the canvas, centered without. `shown` is
/// called after the first frame.
#[wasm_bindgen]
pub fn show(canvas: String, row: usize, ink: &[f32], top: Option<f32>, shown: js_sys::Function) {
    let &[x, y, w, h] = ink else {
        return;
    };
    let alone = Alone {
        row,
        ink: Rect::new(x, y, w, h),
        top,
    };
    open(&canvas, Shown::Row(alone), shown);
}

/// Shows the gallery in the page's canvas with id `canvas`, with the framework's own text in
/// Chinese if `chinese`. `shown` is called after the first frame, and `resized` with the
/// gallery's height in CSS pixels whenever it changes: the page scrolls, not the gallery.
#[wasm_bindgen]
pub fn show_gallery(
    canvas: String,
    chinese: bool,
    shown: js_sys::Function,
    resized: js_sys::Function,
) {
    let view = View::Gallery;
    open(
        &canvas,
        Shown::Tall {
            view,
            chinese,
            resized: Some(resized),
        },
        shown,
    );
}

/// Shows the icon browser in the page's canvas with id `canvas`, in Chinese if `chinese`.
///
/// With no `category`, it shows every icon at the canvas's height and scrolls inside. With the
/// name of a category (as `IconCategory`'s variant is written), it shows that category alone,
/// and `resized` is called with its height, for the page to make the canvas as tall. `shown` is
/// called after the first frame.
#[wasm_bindgen]
pub fn show_icons(
    canvas: String,
    chinese: bool,
    category: Option<String>,
    shown: js_sys::Function,
    resized: js_sys::Function,
) {
    let category = category
        .and_then(|name| IconCategory::ALL.iter().copied().find(|c| format!("{c:?}") == name));
    let view = View::Icons(category);
    let resized = category.is_some().then_some(resized);
    open(
        &canvas,
        Shown::Tall {
            view,
            chinese,
            resized,
        },
        shown,
    );
}

/// Closes the window in the canvas with id `canvas`, whose page the site has left.
#[wasm_bindgen]
pub fn close(canvas: String) {
    PAGE.with_borrow_mut(|page| {
        let window = Window::named(canvas.as_str());
        if page.windows.contains_key(&window) {
            page.closing.push(window);
            if let Some(waker) = &page.waker {
                waker.wake();
            }
        }
    });
}

/// Follows the page's light or dark theme.
#[wasm_bindgen]
pub fn set_dark(dark: bool) {
    PAGE.with_borrow_mut(|page| {
        page.dark = dark;
        if let Some(waker) = &page.waker {
            waker.wake();
        }
    });
}

/// The content of a window that the page sizes to its height.
enum Content {
    Gallery(Box<gallery::Gallery>),
    Icons(icons::Icons),
}

impl Content {
    fn new(view: View, chinese: bool) -> Content {
        match view {
            View::Gallery => Content::Gallery(Box::new(gallery::Gallery {
                in_page: true,
                ..gallery::Gallery::new()
            })),
            View::Icons(only) => {
                let mut icons = icons::Icons::new();
                icons.in_page = true;
                icons.chinese = chinese;
                icons.only = only;
                Content::Icons(icons)
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        match self {
            Content::Gallery(gallery) => gallery.ui(ui),
            Content::Icons(icons) => icons.ui(ui),
        }
    }

    /// The content's height, when the page sizes the canvas to it; the icon browser has a
    /// fixed height and scrolls inside.
    fn height(&self) -> Option<f32> {
        match self {
            Content::Gallery(gallery) => Some(gallery.height),
            Content::Icons(icons) => icons.only.is_some().then_some(icons.height),
        }
    }

    /// Whether the layout has stopped moving; the gallery's blocks take a few frames to settle.
    fn settled(&self) -> bool {
        match self {
            Content::Gallery(gallery) => gallery.settled(),
            Content::Icons(_) => true,
        }
    }
}

/// A window sized to its content, shown once its layout has settled.
struct Tall {
    content: Content,
    /// The height last given to the page.
    told: f32,
    /// What to call once the content has drawn at that height.
    shown: Option<js_sys::Function>,
}

struct Live {
    catalog: Catalog,
    /// The content of each window that the page sizes to its height.
    tall: HashMap<Window, Tall>,
    /// The appearance each window last set.
    dark: HashMap<Window, bool>,
}

impl App for Live {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let window = ui.window();
        let (shown, opening, closed, dark) = PAGE.with_borrow_mut(|page| {
            page.waker.get_or_insert_with(|| ui.waker());
            let closed = page.closing.contains(&window);
            if closed {
                page.closing.retain(|&w| w != window);
                page.windows.remove(&window);
            }
            let shown = page.windows.get_mut(&window).map(|(shown, call)| {
                let shown = match shown {
                    Shown::Row(alone) => Ok(*alone),
                    Shown::Tall {
                        view,
                        chinese,
                        resized,
                    } => Err((*view, *chinese, resized.clone())),
                };
                (shown, call.take())
            });
            (shown, std::mem::take(&mut page.opening), closed, page.dark)
        });
        for (window, options) in opening {
            ui.open_window(window, options);
        }
        if closed {
            self.tall.remove(&window);
            self.dark.remove(&window);
            ui.close_window();
            return;
        }
        if self.dark.insert(window, dark) != Some(dark) {
            ui.set_appearance(appearance(dark));
        }
        let Some((row, call)) = shown else {
            return;
        };
        let (view, chinese, resized) = match row {
            Ok(alone) => {
                self.catalog.show_alone(ui, alone);
                if let Some(call) = call {
                    let _ = call.call0(&wasm_bindgen::JsValue::NULL);
                }
                return;
            }
            Err(resized) => resized,
        };
        let shown = match self.tall.entry(window) {
            Entry::Occupied(kept) => kept.into_mut(),
            Entry::Vacant(new) => new.insert(Tall {
                content: Content::new(view, chinese),
                told: 0.0,
                shown: None,
            }),
        };
        shown.content.ui(ui);
        shown.shown = call.or(shown.shown.take());
        // The page sizes the canvas once the layout has settled, and shows it a frame later,
        // drawn at that size: a canvas resized while showing flashes.
        if !shown.content.settled() {
            return;
        }
        let Some(height) = shown.content.height().map(f32::ceil) else {
            if let Some(call) = shown.shown.take() {
                let _ = call.call0(&wasm_bindgen::JsValue::NULL);
            }
            return;
        };
        if height != shown.told {
            shown.told = height;
            if let Some(resized) = &resized {
                let _ = resized.call1(&wasm_bindgen::JsValue::NULL, &height.into());
            }
            ui.request_repaint();
        } else if let Some(call) = shown.shown.take() {
            let _ = call.call0(&wasm_bindgen::JsValue::NULL);
        }
    }

    // Only catalog rows draw custom content.
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        self.catalog.paint(tag, frame, rect);
    }
}
