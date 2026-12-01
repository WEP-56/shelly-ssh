//! CPUI benchmarks: `cargo run --release -p cpui-bench`.
//!
//! - Frame times: draws fixed scenes offscreen at 2× and checks p50 and p95 against budgets.
//! - Window (macOS only): a child process opens a real window to measure time to show, peak
//!   startup memory, idle memory, CPU time and frames. `--at x,y` places it and `--size w,h`
//!   sizes it (logical pixels; the budgets assume the default 800×600), `--skip-window` skips it. Metrics disturbed by pointer or key events do not count. A fully
//!   occluded window uses less memory than a visible one and is marked.
//! - Binary size: the hello example in the same build directory, built first with
//!   `cargo build --release -p cpui --example hello`.
//!
//! Exits with status 1 if any budget is exceeded.

use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use cpui::{
    App, Color, Context, CustomOptions, Frame, Offscreen, Options, Rect, Sizing, Theme, Ui,
};

const FRAMES: usize = 240;
/// Warm-up frames that fill the glyph cache and buffers.
const WARMUP: usize = 20;

/// Logical window sizes: ordinary, and full screen on a 6K display at 2×.
const SMALL: (f32, f32) = (800.0, 600.0);
const FULL_6K: (f32, f32) = (2764.0, 1660.0);

/// p95 budgets (ms) of the scenes with large data; see [`frame_timings`].
const TREE_BUDGET: f64 = 2.3;
const SELECT_BUDGET: f64 = 0.12;
const TEXTAREA_BUDGET: f64 = 2.25;

/// Idle memory budget (MB) of an 800×600 window at 2×.
const BUDGET_IDLE_MB: f64 = 30.0;
/// CPU time budget (ms) over 5 idle seconds, with no wakeups or draws expected.
const BUDGET_IDLE_CPU_MS: f64 = 30.0;
/// Peak memory budget (MB) in the first 2 seconds.
const BUDGET_STARTUP_MB: f64 = 30.0;
/// Budget (ms) from `run` to the window showing.
const BUDGET_SHOWN_MS: f64 = 100.0;
/// Size budget (MB) of the hello executable.
const BUDGET_BINARY_MB: f64 = 2.5;
/// Events the window system sends at startup; others come from input and cause extra draws.
const STARTUP_EVENTS: [&str; 5] = [
    "Resized",
    "ScaleFactorChanged",
    "Focused",
    "Occluded",
    "Moved",
];

#[derive(Default)]
struct Hello {
    count: u32,
    agree: bool,
    name: String,
    buttons: [Rect; 2],
    input: Rect,
}

impl App for Hello {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().w_fill().p(24).gap(14).children(|ui| {
            ui.heading("你好，CPUI");
            ui.text("CPU 渲染的立即模式 UI 框架：不创建 GPU 上下文，常驻内存更少。").muted();
            ui.row().gap(8).children(|ui| {
                let r = ui.button(format_args!("点击 {}", self.count)).primary();
                let r = r.response();
                self.buttons[0] = r.rect();
                self.count += u32::from(r.clicked());
                self.buttons[1] = ui.button("另一个按钮").response().rect();
                ui.checkbox(&mut self.agree, "我已了解");
            });
            ui.row().w(420).gap(8).children(|ui| {
                let input = ui.text_input(&mut self.name).placeholder("输入文字");
                self.input = input.response().rect();
                ui.button("发送");
            });
            ui.text(format_args!("内容：{}", self.name)).muted();
        });
    }
}

/// Wrapped right-to-left paragraphs: Arabic, Hebrew, mixed with digits and English.
struct Arabic;

impl App for Arabic {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().w_fill().p(24).gap(14).children(|ui| {
            ui.heading("مرحبا بالعالم");
            for _ in 0..3 {
                ui.text(
                    "النص العربي يتصل حرفًا بحرف، ويُكتب من اليمين إلى اليسار؛ الأرقام مثل 2026 \
                     والكلمات مثل CPUI تبقى من اليسار إلى اليمين. تُعرض الواجهة على المعالج \
                     المركزي، ولا يُعاد رسم إلا ما تغيّر منها.",
                );
                ui.text("שלום עולם, טקסט בעברית עם ניקוד: שָׁלוֹם, ומספרים כמו 123.").muted();
            }
        });
    }
}

/// A virtual list of 100,000 rows.
struct List;

impl App for List {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.row().w_fill().px(16).py(10).children(|ui| {
            ui.heading("100000 行");
        });
        ui.list(100_000).row_height(28).fill().show(|ui, i| {
            let bg = if i % 2 == 1 {
                Color::hex(0xf6f8fa)
            } else {
                t.background
            };
            ui.row().fill().px(16).gap(12).bg(bg).children(|ui| {
                ui.text(i + 1).muted();
                ui.text(format_args!("第 {} 行：CPU 合成，只画看得见的部分", i + 1));
                ui.spacer();
                let options = CustomOptions::new().revision(i as u64);
                ui.custom(0, Sizing::Fixed(60.0), Sizing::Fixed(10.0), options);
            });
        });
    }

    fn paint(&mut self, _key: u32, frame: &mut Frame<'_>, rect: Rect) {
        frame.rounded(rect, 3.0, Color::hex(0x3574f0));
    }
}

/// A tree of 10,000 files in 100 open folders.
#[derive(Default)]
struct Files {
    selected: Option<(usize, usize)>,
}

impl App for Files {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.scroll().fill().children(|ui| {
            ui.tree(&mut self.selected).children(|tree| {
                for f in 0..100 {
                    let folder = tree.item((f, usize::MAX), format_args!("文件夹 {f}"));
                    folder.default_open(true).children(|tree| {
                        for i in 0..100 {
                            tree.item((f, i), format_args!("file-{f}-{i}.rs")).show();
                        }
                    });
                }
            });
        });
    }
}

/// A select of 1,000 options.
struct Choices {
    value: usize,
    options: Vec<(usize, String)>,
    field: Rect,
}

impl Default for Choices {
    fn default() -> Self {
        let options = (0..1000).map(|i| (i, format!("选项 {i}"))).collect();
        Choices {
            value: 0,
            options,
            field: Rect::default(),
        }
    }
}

impl App for Choices {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().p(24).children(|ui| {
            let select = ui.select(&mut self.value, &self.options).w(240);
            self.field = select.response().rect();
        });
    }
}

/// A multiline input of 10,000 lines.
struct Notes {
    text: String,
    input: Rect,
}

impl Default for Notes {
    fn default() -> Self {
        let lines: Vec<String> =
            (0..10_000).map(|i| format!("第 {i} 行：只重排改动的段落")).collect();
        Notes {
            text: lines.join("\n"),
            input: Rect::default(),
        }
    }
}

impl App for Notes {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().p(24).children(|ui| {
            self.input = ui.textarea(&mut self.text).multiline(20).response().rect();
        });
    }
}

/// In milliseconds.
struct Timing {
    p50: f64,
    p95: f64,
}

/// Drives `app` with `step` for [`FRAMES`] frames and returns each frame time. `full` redraws
/// whole frames.
fn measure<A: App>(
    size: (f32, f32),
    mut app: A,
    full: bool,
    mut step: impl FnMut(&mut Context, &A, usize),
) -> Timing {
    let mut renderer = Offscreen::new(size.0, size.1, 2.0).unwrap();
    let mut ctx = Context::new(Theme::light());
    let mut times = Vec::with_capacity(FRAMES);
    for i in 0..WARMUP + FRAMES {
        step(&mut ctx, &app, i);
        if full {
            renderer.invalidate();
        }
        let start = Instant::now();
        ctx.frame(&mut renderer, &mut app);
        if i >= WARMUP {
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    times.sort_by(f64::total_cmp);
    Timing {
        p50: times[times.len() / 2],
        p95: times[times.len() * 95 / 100],
    }
}

fn center(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}

/// Each scene's name, p95 budget (ms) and timing.
///
/// A budget is twice the worst p95 of several runs on the reference machine, rounded up.
/// Recalibrate after changing machines or scenes.
fn frame_timings() -> Vec<(&'static str, f64, Timing)> {
    let scroll = |ctx: &mut Context, _: &List, _| {
        ctx.input.pointer = Some((200.0, 300.0));
        ctx.input.scroll = 7.0;
    };
    vec![
        (
            "idle frame 800×600",
            0.02,
            measure(SMALL, Hello::default(), false, |_, _, _| {}),
        ),
        (
            "hover 800×600",
            0.05,
            measure(SMALL, Hello::default(), false, |ctx, app, i| {
                ctx.input.pointer = Some(center(app.buttons[i % 2]));
            }),
        ),
        (
            "typing 800×600",
            0.2,
            measure(SMALL, Hello::default(), false, |ctx, app, i| match i {
                0..3 => {}
                3 => (ctx.input.pointer, ctx.input.pressed) = (Some(center(app.input)), true),
                4 => ctx.input.released = true,
                // Clear the narrow input now and then to keep the work per frame even.
                _ if i % 24 == 0 => ctx
                    .input
                    .keys
                    .extend([cpui::Key::End; 1].into_iter().chain([cpui::Key::Backspace; 19])),
                _ => ctx.input.text.push('字'),
            }),
        ),
        (
            "full frame 800×600",
            0.25,
            measure(SMALL, Hello::default(), true, |_, _, _| {}),
        ),
        (
            "Arabic full frame 800×600",
            0.55,
            measure(SMALL, Arabic, true, |_, _, _| {}),
        ),
        (
            "list scroll 800×600",
            0.5,
            measure(SMALL, List, false, scroll),
        ),
        (
            "tree scroll 10,000 rows",
            TREE_BUDGET,
            measure(SMALL, Files::default(), false, |ctx, _, _| {
                ctx.input.pointer = Some((200.0, 300.0));
                ctx.input.scroll = 7.0;
            }),
        ),
        (
            "open select 1,000 options",
            SELECT_BUDGET,
            measure(SMALL, Choices::default(), false, |ctx, app, i| match i {
                0..3 => {}
                3 => (ctx.input.pointer, ctx.input.pressed) = (Some(center(app.field)), true),
                4 => ctx.input.released = true,
                // The pointer moves between two options.
                _ => {
                    let y = app.field.bottom() + 24.0 + (i % 2) as f32 * 32.0;
                    ctx.input.pointer = Some((app.field.x + 40.0, y));
                }
            }),
        ),
        (
            "typing 10,000-line input",
            TEXTAREA_BUDGET,
            measure(SMALL, Notes::default(), false, |ctx, app, i| match i {
                0..3 => {}
                3 => (ctx.input.pointer, ctx.input.pressed) = (Some(center(app.input)), true),
                4 => ctx.input.released = true,
                _ if i % 24 == 0 => ctx.input.keys.extend([cpui::Key::Backspace; 19]),
                _ => ctx.input.text.push('字'),
            }),
        ),
        (
            "list scroll 6K",
            1.25,
            measure(FULL_6K, List, false, scroll),
        ),
        (
            "list full frame 6K",
            1.35,
            measure(FULL_6K, List, true, scroll),
        ),
    ]
}

/// Child process: runs a window until the parent kills it.
fn run_window(name: &str, at: Option<(f32, f32)>, size: Option<(f32, f32)>) -> ExitCode {
    let options = Options {
        title: format!("cpui-bench {name}"),
        position: at,
        size: size.unwrap_or(SMALL),
        ..Options::default()
    };
    let result = match name {
        "list" => cpui::run(options, List),
        _ => cpui::run(options, Hello::default()),
    };
    if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Current and peak physical memory (MB) of `pid`.
fn footprint(pid: u32) -> Option<(f64, f64)> {
    let out = Command::new("footprint")
        .args(["-p", &pid.to_string(), "-f", "bytes"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let megabytes = |key: &str| {
        let line = text.lines().find(|l| l.trim_start().starts_with(key))?;
        let bytes: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(bytes / 1_048_576.0)
    };
    Some((
        megabytes("phys_footprint:")?,
        megabytes("phys_footprint_peak:")?,
    ))
}

/// `None` if hello is not built.
fn hello_size() -> Option<f64> {
    let name = format!("hello{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::current_exe().ok()?.parent()?.join("examples").join(name);
    Some(std::fs::metadata(path).ok()?.len() as f64 / 1_048_576.0)
}

/// CPU time used (ms).
fn cpu_ms(pid: u32) -> Option<f64> {
    let out = Command::new("ps").args(["-o", "time=", "-p", &pid.to_string()]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (minutes, seconds) = text.trim().split_once(':')?;
    Some((minutes.parse::<f64>().ok()? * 60.0 + seconds.parse::<f64>().ok()?) * 1000.0)
}

struct WindowStats {
    /// Time from `run` to shown (ms).
    shown: Option<f64>,
    /// Peak memory (MB) in the first 2 seconds.
    startup_peak: f64,
    /// Input arrived during startup, so the peak includes buffers of extra draws.
    startup_disturbed: bool,
    /// Settled idle memory (MB).
    idle: f64,
    /// CPU time over 5 idle seconds (ms).
    cpu: f64,
    /// Frames drawn while idle.
    frames: usize,
    /// Idle window events counted by kind.
    events: Vec<(String, usize)>,
    /// Fully occluded when sampled: present buffers are released, so memory reads low.
    occluded: bool,
}

/// Whether the startup `trace` log has pointer or key events.
fn disturbed_at_startup(trace: &str) -> bool {
    trace
        .lines()
        .filter_map(|l| l.strip_prefix("cpui: event "))
        .filter(|event| !event.starts_with("loop "))
        .any(|event| !STARTUP_EVENTS.iter().any(|known| event.starts_with(known)))
}

fn window_memory(name: &str, at: Option<&str>, size: Option<&str>) -> Option<WindowStats> {
    let log = std::env::temp_dir().join(format!("cpui-bench-{}-{name}.log", std::process::id()));
    let mut command = Command::new(std::env::current_exe().ok()?);
    command.args(["--window", name]).env("CPUI_TRACE", "1").stdout(Stdio::null());
    command.stderr(std::fs::File::create(&log).ok()?);
    if let Some(at) = at {
        command.args(["--at", at]);
    }
    if let Some(size) = size {
        command.args(["--size", size]);
    }
    let mut child = command.spawn().ok()?;
    let pid = child.id();
    std::thread::sleep(Duration::from_secs(2));
    let startup = std::fs::read_to_string(&log).unwrap_or_default();
    let skip = startup.lines().count();
    let shown = startup.lines().find_map(|l| {
        let ms = l.strip_prefix("cpui: window shown at ")?;
        ms.strip_suffix(" ms")?.parse().ok()
    });
    let startup_disturbed = disturbed_at_startup(&startup);
    let startup_peak = footprint(pid).map(|(_, peak)| peak);
    let cpu_start = cpu_ms(pid);
    let mut samples = Vec::new();
    for _ in 0..5 {
        std::thread::sleep(Duration::from_secs(1));
        samples.extend(footprint(pid).map(|(now, _)| now));
    }
    let cpu = cpu_start.zip(cpu_ms(pid)).map(|(a, b)| b - a);
    let trace = std::fs::read_to_string(&log).unwrap_or_default();
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&log);
    let idle_lines: Vec<&str> = trace.lines().skip(skip).collect();
    let frames = idle_lines.iter().filter(|l| l.starts_with("cpui: frame")).count();
    let mut events: Vec<(String, usize)> = Vec::new();
    for l in idle_lines.iter().filter_map(|l| l.strip_prefix("cpui: event ")) {
        match events.iter_mut().find(|(n, _)| n == l) {
            Some((_, c)) => *c += 1,
            None => events.push((l.to_owned(), 1)),
        }
    }
    let occluded = trace
        .lines()
        .filter_map(|l| l.strip_prefix("cpui: event Occluded "))
        .next_back()
        == Some("true");
    let idle = *samples.last()?;
    Some(WindowStats {
        shown,
        startup_peak: startup_peak?,
        startup_disturbed,
        idle,
        cpu: cpu?,
        frames,
        events,
        occluded,
    })
}

#[cfg(test)]
mod tests;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let arg = |key: &str| {
        args.iter()
            .position(|a| a == key)
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
    };
    let pair = |s: &str| -> Option<(f32, f32)> {
        let (a, b) = s.split_once(',')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    };
    let at = arg("--at");
    let size = arg("--size");
    if let Some(name) = arg("--window") {
        return run_window(name, at.and_then(pair), size.and_then(pair));
    }

    let mut ok = true;
    println!(
        "{:<26} {:>9} {:>9} {:>9}  result",
        "frame time (2× scale)", "p50 ms", "p95 ms", "budget"
    );
    for (name, budget, t) in frame_timings() {
        let pass = t.p95 <= budget;
        ok &= pass;
        let verdict = if pass { "pass" } else { "over" };
        println!(
            "{name:<26} {:>9.3} {:>9.3} {budget:>9.2}  {verdict}",
            t.p50, t.p95
        );
    }

    if cfg!(target_os = "macos") && !args.iter().any(|a| a == "--skip-window") {
        println!();
        println!(
            "{:<26} {:>9} {:>15} {:>9} {:>12} {:>11}  result",
            "window (real window)",
            "shown ms",
            "startup peak MB",
            "idle MB",
            "idle CPU ms",
            "idle frames"
        );
        for name in ["hello", "list"] {
            match window_memory(name, at, size) {
                Some(s) => {
                    // Draws caused by outside events (pointer, focus) while idle do not count.
                    let disturbed = !s.events.is_empty();
                    let within =
                        s.idle <= BUDGET_IDLE_MB && s.cpu <= BUDGET_IDLE_CPU_MS && s.frames == 0;
                    let started = s.shown.is_some_and(|ms| ms <= BUDGET_SHOWN_MS)
                        && (s.startup_disturbed || s.startup_peak <= BUDGET_STARTUP_MB);
                    let pass = started && (disturbed || within);
                    ok &= pass;
                    let verdict = if !pass {
                        "over"
                    } else if disturbed || s.startup_disturbed {
                        "disturbed"
                    } else if s.occluded {
                        "pass (occluded)"
                    } else {
                        "pass"
                    };
                    let shown = s.shown.map_or("—".to_owned(), |ms| format!("{ms:.0}"));
                    println!(
                        "{name:<26} {shown:>9} {:>15.1} {:>9.1} {:>12.0} {:>11}  {verdict}",
                        s.startup_peak, s.idle, s.cpu, s.frames
                    );
                    if s.startup_disturbed {
                        println!(
                            "  pointer or keyboard events arrived during startup; the startup peak is not judged"
                        );
                    }
                    if s.occluded {
                        println!(
                            "  the window was occluded, so memory is not that of a visible window; bring it to the front and rerun"
                        );
                    }
                    if disturbed {
                        let events: Vec<String> =
                            s.events.iter().map(|(n, c)| format!("{n}×{c}")).collect();
                        println!("  events while idle: {}", events.join(", "));
                    }
                }
                None => println!("{name:<26} not measurable"),
            }
        }
        println!(
            "budgets: shown ≤ {BUDGET_SHOWN_MS} ms, startup peak ≤ {BUDGET_STARTUP_MB} MB, \
             idle memory ≤ {BUDGET_IDLE_MB} MB, CPU over 5 idle seconds ≤ {BUDGET_IDLE_CPU_MS} ms with no draws"
        );
    }

    println!();
    match hello_size() {
        Some(size) => {
            let pass = size <= BUDGET_BINARY_MB;
            ok &= pass;
            let verdict = if pass { "pass" } else { "over" };
            println!(
                "binary (hello example) {size:.2} MB, budget {BUDGET_BINARY_MB} MB  {verdict}"
            );
        }
        None => println!(
            "binary (hello example) not measured: run cargo build --release -p cpui --example hello first"
        ),
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
