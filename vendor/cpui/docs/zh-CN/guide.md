# CPUI 入门指南

[English](../guide.md) | 简体中文

本文介绍如何从空项目开始构建 CPUI 应用，以及编写界面时需要遵循的规则。各组件的说明和示例见接口文档（`cargo doc -p cpui --open`）。布局见 [`layout.md`](layout.md)，主题见 [`theming.md`](theming.md)，自定义组件见 [`widgets.md`](widgets.md)。

## 1. 准备

CPUI 需要 Rust 1.89 或更高版本。在项目的依赖中加入 CPUI：

```toml
[dependencies]
cpui = "0.1.2"
```

可选功能提供并非每个应用都需要的能力：

| 功能 | 提供 | 体积 |
|---|---|---|
| `png` | `Bitmap::from_png`，解码 PNG 图片 | 较小 |
| `jpeg` | `Bitmap::from_jpeg`，解码 JPEG 图片 | 较小 |
| `i18n` | 用 `t!` 使用 Fluent 译文，见[国际化](i18n.md) | 约 0.1 MB |
| `word-break` | 泰文、老挝文、高棉文和缅甸文按词断行 | 约 1.1 MB |

```toml
[dependencies]
cpui = { version = "0.1.2", features = ["png", "i18n"] }
```

## 2. 第一个窗口

应用是一个实现了 `App` 的类型。字段保存应用的数据，`ui` 方法描述界面。

```rust,no_run
use cpui::{App, Options, Ui};

#[derive(Default)]
struct Counter {
    count: u32,
}

impl App for Counter {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().p(24).gap(12).children(|ui| {
            ui.heading(format_args!("已点击 {} 次", self.count));
            if ui.button("加一").primary().clicked() {
                self.count += 1;
            }
        });
    }
}

fn main() -> Result<(), cpui::Error> {
    cpui::run(Options::new("计数器").size(360, 200), Counter::default())
}
```

`cpui::run` 打开窗口，并持续运行直到窗口关闭。`Options` 设置窗口的标题、大小、最小尺寸、图标、深浅色和字体。

## 3. 界面怎样更新

CPUI 没有需要创建、保存和销毁的组件对象。每次调用 `ui` 都描述完整的界面。框架负责布局，并只重绘与上一帧不同的部分。这种模型称为立即模式。

界面更新遵循以下三条规则：

1. **状态归应用所有。** 输入框的文字、开关的状态都是应用结构体的字段，以 `&mut` 传给组件。字段改变后，下一帧即显示新值。
2. **只在需要时绘制。** 仅在以下情况调用 `ui`：收到输入、窗口大小改变、过渡动画进行中、延时显示的提示文字到期。应用空闲时不绘制。如需从后台线程请求新的一帧，使用 `Waker`（见第 8 节）；如需持续动画，调用 `ui.request_repaint()`。
3. **一帧内 `ui` 可能运行两次。** 如果一帧处理了输入或布局发生变化，框架会在呈现之前再运行一次 `ui`，使画面与最新状态一致。交互结果只在第一次运行时返回，因此 `if ui.button(…).clicked() { … }` 中的代码只执行一次。`ui` 中的其他代码可能执行两次，因此不要在其中进行与交互无关的计数或累加。

## 4. 声明组件

每个组件由 `ui` 上的一个方法创建，后接链式设置。读取组件的结果或语句结束时，组件被放入界面：

```rust
use cpui::{IconName, Ui};

fn toolbar(ui: &mut Ui<'_>, name: &mut String, saved: &mut bool) {
    ui.text("名称").muted();
    ui.text_input(name).placeholder("未命名");
    let save = ui.button("保存").icon(IconName::Check).primary();
    if save.disabled(name.is_empty()).clicked() {
        *saved = true;
    }
    ui.button("帮助").ghost().tooltip("打开使用手册");
}
```

以下结果可以在组件及其 `Response` 上读取：

| 方法 | 含义 |
|---|---|
| `clicked()` | 本帧完成了一次点击，或在组件有焦点时按下了空格或回车 |
| `double_clicked()` | 本帧完成的点击是双击 |
| `secondary_clicked()` | 本帧在组件上按下了次键（右键）；触屏上是长按 |
| `hovered()`、`pressed()` | 指针位于组件上方；主键在组件上保持按下（`pressed` 只在 `Response` 上） |
| `changed()` | 组件的值在本帧发生变化（输入框、复选框、滑块等） |
| `submitted()` | 在单行输入框中按下了回车 |
| `response()` | 放入组件并返回其 `Response`，用于读取多项结果或 `rect()`（组件在上一帧布局后的位置） |

这种放置方式带来三点影响：

- 组件在放入界面之前一直借用 `ui`，因此应在一条语句中完成声明。如需在之后使用，将 `.response()` 存入变量。
- 只声明组件的闭包必须写成语句块：`|ui| { ui.text("…"); }`。闭包不能返回借用自身参数的组件。`match` 各分支声明不同类型的组件时同理。
- 所有接受文字的位置都可以使用 `format_args!`。文字在创建组件时复制。

## 5. 值和组件

表单组件以 `&mut` 接收所编辑的值。用户修改后，组件在返回之前写入新值。需要响应变化时使用 `changed()`：

```rust
use cpui::{Appearance, Ui};

fn settings(ui: &mut Ui<'_>, volume: &mut f32, muted: &mut bool, look: &mut Appearance) {
    ui.checkbox(muted, "静音");
    if ui.slider(volume, 0.0..=1.0).disabled(*muted).changed() {
        // 把新的音量交给播放器。
    }
    let looks = [
        (Appearance::System, "跟随系统"),
        (Appearance::Light, "浅色"),
        (Appearance::Dark, "深色"),
    ];
    if ui.select(look, &looks).changed() {
        ui.set_appearance(*look);
    }
}
```

| 组件 | 方法 |
|---|---|
| 文字 | `text`、`heading`、`title` |
| 按钮 | `button`，可设置 `primary`、`outline`、`ghost`、`danger`、`link`、`small`、`large`、`icon`、`loading` |
| 复选框、单选框、开关、切换按钮 | `checkbox(&mut bool, …)`、`radio(&mut V, 值, …)`、`switch(&mut bool, …)`、`toggle(&mut bool, …)`、`toggle_group(&mut Option<V>)` |
| 输入框 | `text_input(&mut String)`，可设置 `placeholder`、`multiline`、`autofocus` |
| 数字框、滑块 | `number_input(&mut N, 范围)`、`slider(&mut N, 范围)`、`range_slider(&mut N, &mut N, 范围)`，`N` 可以是任意整数类型、`f32` 或 `f64` |
| 选择框、标签页 | `select(&mut V, &[(值, 文字)])`、输入时筛选的 `combobox(&mut V, &[(值, 文字)])`、支持多选的 `multi_combobox(&mut Vec<V>, &[(值, 文字)])`、`tabs(&mut V, &[(值, 文字)])` |
| 日期 | `calendar(&mut Option<Date>)`、`date_picker(&mut Option<Date>)`；选择日期范围用 `calendar_range(&mut Option<(Date, Date)>)`、`date_range_picker(&mut Option<(Date, Date)>)` |
| 导航 | `sidebar_item(&mut V, 值, …)`、`sidebar_label` |
| 表格 | `table(&columns, 行数)`，在 `show` 中逐行声明 |
| 状态 | `progress`、`badge`、`alert`、`spinner`、`kbd`、`empty`、`toast` |
| 表单 | `field`，可设置 `description`、`error`、`required`；`form` |
| 弹出层 | `popover`、`dropdown_menu`、`context_menu`、`menu_item`、`dialog`、`drawer`、`alert_dialog` |
| 菜单栏 | `menu_bar`、`menu`，其中使用 `menu_item`、`menu_separator`、`menu_label` |
| 分组 | `card`、`collapsible`、`accordion`、`separator` |
| 图片、图标 | `image`、`icon` |
| 自定义绘制 | `canvas`、`custom` |
| 容器 | `row`、`column`、`flow`、`grid`、`scroll`、`container`、`overlay`、`list` |

`disabled(true)` 停用组件。用于容器时，停用容器内的全部组件。

如果要绑定的值同时被其他代码借用，可先绑定一个局部副本，之后再写回：

```rust
use cpui::{TableColumn, Ui};

struct Folder {
    names: Vec<String>,
    selected: Option<usize>,
}

impl Folder {
    fn first(&self) -> Option<&String> {
        self.names.first()
    }

    fn listing(&mut self, ui: &mut Ui<'_>) {
        let mut selected = self.selected;
        let first = self.first();
        ui.text(format_args!("第一项：{}", first.map_or("无", String::as_str)));
        let columns = [TableColumn::new("名称")];
        ui.table(&columns, self.names.len()).selected(&mut selected).show(|row, i| {
            row.text(&self.names[i]);
        });
        self.selected = selected;
    }
}
```

编写自定义组件时，实现 `Widget`，再用 `ui.add` 放入界面。它与内置组件一样支持提示文字和停用状态，并提供相同的结果。详见 [`widgets.md`](widgets.md)：

```rust
use cpui::{Response, Ui, Widget};

struct Tag(&'static str);

impl Widget for Tag {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.button(self.0).outline().small().response()
    }
}

fn tags(ui: &mut Ui<'_>) {
    ui.flow().gap(8).children(|ui| {
        ui.add(Tag("草稿")).tooltip("尚未发布");
        ui.add(Tag("已归档"));
    });
}
```

## 6. 列表和标识

每个组件都有一个标识。框架据此将组件与上一帧中的同一组件对应起来，并按标识保存焦点、光标和滚动位置。标识由组件的种类及其在同级同类组件中的位置决定，因此按条件显示一段文字不会影响其后的输入框。

如果列表项会增加、删除或重新排序，应使用 `ui.key` 为每一项指定稳定的键。否则删除一项后，其后各项的焦点和光标会落到相邻的项上：

```rust
use cpui::Ui;

struct Todo {
    id: u64,
    text: String,
}

fn todos(ui: &mut Ui<'_>, todos: &mut Vec<Todo>) {
    let mut removed = None;
    for todo in todos.iter_mut() {
        ui.key(todo.id, |ui| {
            ui.row().gap(8).children(|ui| {
                ui.text_input(&mut todo.text).placeholder("待办");
                if ui.button("删除").clicked() {
                    removed = Some(todo.id);
                }
            });
        });
    }
    if let Some(id) = removed {
        todos.retain(|todo| todo.id != id);
    }
}
```

行数很多且行高相同时，使用 `ui.list`。它只构建、布局和绘制可见的行，因此十万行与一百行的开销相同。

```rust
use cpui::Ui;

fn log(ui: &mut Ui<'_>, lines: &[String]) {
    ui.list(lines.len()).row_height(24).fill().show(|ui, row| {
        ui.text(&lines[row]).mono();
    });
}
```

## 7. 弹出层

弹出层是否打开由框架而非应用记录，因此声明弹出层内容的闭包可以自由使用 `self`。弹出框和右键菜单从其所属的组件打开。对话框通过应用指定的键打开：

```rust
use cpui::Ui;

fn clear(ui: &mut Ui<'_>, items: &mut Vec<String>) {
    if ui.button("清空").danger().clicked() {
        ui.open_dialog("clear");
    }
    let confirmed = ui
        .alert_dialog("clear", "清空列表？")
        .description("清空后无法恢复。")
        .confirm("清空")
        .danger()
        .confirmed();
    if confirmed {
        items.clear();
    }
}
```

| 弹出层 | 打开 | 关闭 |
|---|---|---|
| `popover(&trigger)`，用 `.side(Side::Top)` 和 `.align(Align::Center)` 设置位置 | 点击触发组件 | 在外部按下、Esc、选中菜单项、`close_popover()` |
| `dropdown_menu(&trigger)` | 点击触发组件 | 选中一项、再次点击触发组件、在外部按下、Esc |
| `context_menu(&target)` | 在目标上按次键 | 选中一项、在外部按下、Esc |
| `dialog(key)` | `open_dialog(key)` | `close_dialog(key)`、Esc、点击遮罩 |
| `alert_dialog(key, 标题)` | `open_dialog(key)` | 按下任一按钮、Esc |

弹出层绘制在浮层中，位于界面其他内容之上，因此不会被所在容器裁剪。`ui.is_dialog_open(key)` 返回对话框是否打开。提示文字是每个组件都有的设置：`.tooltip("…")`。

提示消息显示在窗口边缘。事件发生时调用一次 `ui.toast`，框架会使消息保持显示数秒。提示消息可以带一个触发动作的按钮（见第 10 节）：

```rust
use cpui::Ui;

cpui::actions! {
    enum Command {
        Undo = "undo",
    }
}

fn delete(ui: &mut Ui<'_>, items: &mut Vec<String>, trash: &mut Vec<String>) {
    if ui.button("删除").danger().clicked() {
        trash.extend(items.drain(..));
        ui.toast("已删除").action("撤销", Command::Undo);
    }
    if ui.action(Command::Undo) {
        items.extend(trash.drain(..));
    }
}
```

如需提示消息持续显示到某项工作结束，添加 `.persistent()` 并指定 `.key(…)`，工作结束时调用 `ui.close_toast(key)` 关闭。

提示消息显示在右下角，最新一条在最前，其后露出前两条。指针悬停在堆叠上时，堆叠展开并完整显示每一条。`ui.set_toast_position(ToastPosition::TopCenter)` 将提示消息移到六个位置中的另一个。

## 8. 后台任务

耗时的工作应在其他线程执行，结果通过通道传回。工作完成后调用 `Waker::wake`，框架随即运行 `ui` 绘制新的一帧。

```rust
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use cpui::{App, Ui};

#[derive(Default)]
struct Loader {
    pending: Option<Receiver<String>>,
    text: Option<String>,
}

impl App for Loader {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if let Some(text) = self.pending.as_ref().and_then(|r| r.try_recv().ok()) {
            self.text = Some(text);
            self.pending = None;
        }
        let loading = self.pending.is_some();
        if ui.button("加载").loading(loading).clicked() {
            let (sender, receiver) = channel();
            let waker = ui.waker();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(1));
                let _ = sender.send(String::from("加载完成"));
                waker.wake();
            });
            self.pending = Some(receiver);
        }
        match &self.text {
            Some(text) => ui.text(text),
            None => ui.text(if loading { "正在加载…" } else { "尚未加载" }),
        };
    }
}
```

## 9. 自定义绘制

`ui.canvas` 提供一个 `Painter`，用于绘制矩形、线、圆、图标和文字。闭包立即执行并记录绘制命令。如果命令与上一帧相同，画布不会重绘。

```rust
use cpui::{Sizing, Ui};

fn sparkline(ui: &mut Ui<'_>, values: &[f32]) {
    ui.canvas(Sizing::FILL, 48).paint(|p| {
        let (w, h) = p.size();
        let accent = p.theme().accent;
        let step = w / (values.len().max(2) - 1) as f32;
        for (i, pair) in values.windows(2).enumerate() {
            let from = (i as f32 * step, h * (1.0 - pair[0]));
            let to = ((i + 1) as f32 * step, h * (1.0 - pair[1]));
            p.line(from, to, 2.0, accent);
        }
    });
}
```

如需完整的绘制接口（位图、多边形、裁剪），或内容规模较大，使用 `ui.custom`。其内容由 `App::paint` 通过 `Frame` 直接绘制。示例见 `Ui::custom`。

## 10. 窗口

- `ui.set_title(…)` 设置标题，`ui.set_fullscreen(true)` 进入全屏，`ui.quit()` 关闭所有窗口并退出。
- `ui.window_size()` 返回内容区的大小，可用于在窄窗口中切换布局。
- `ui.dropped_files()` 返回本帧拖放到窗口上的文件。`ui.files_hovering()` 返回是否有文件正被拖过窗口上方，可用于显示拖放提示。
- 文件对话框不阻塞界面。`ui.show_file_dialog(键, 对话框)` 在本帧结束后打开对话框。用户选择后，`ui.file_dialog_result(键)` 在之后的某一帧返回路径。用户取消时不返回结果。

```rust
use std::path::PathBuf;

use cpui::{FileDialog, Ui};

fn open_button(ui: &mut Ui<'_>, files: &mut Vec<PathBuf>) {
    if ui.button("打开…").clicked() {
        let dialog = FileDialog::open_files().filter("图片", &["png", "jpg"]);
        ui.show_file_dialog("open", dialog);
    }
    if let Some(paths) = ui.file_dialog_result("open") {
        files.extend_from_slice(paths);
    }
}
```

- `ui.key_pressed(Key::Escape)` 和 `ui.shortcut_pressed(Shortcut::command('s'))` 用于检测按键。已由有焦点的组件或打开的弹出层处理的键不会再报告。例如，在输入框中按退格键只删除一个字符，不会同时触发应用自身的退格处理。实现命令时优先使用动作（见下文）。
- `ui.focus(&response)` 将键盘焦点移到指定组件，例如按 ⌘F 时移到搜索框。`ui.copy_text(文字)` 将文字写入系统剪贴板。
- 如需在用户关闭窗口时保持窗口打开（例如先询问是否保存），在 `App::close_requested(窗口)` 中返回 false。示例见 `App`。在 macOS 上，通过“退出”菜单项、⌘Q 或程序坞退出时，也会这样逐个询问每个窗口，全部同意才退出。

### 动作和键位

同时对应快捷键、按钮和菜单项的命令，只需作为一个动作声明一次。键位表将按键绑定到动作。用 `.action(…)` 绑定的按钮和菜单项会触发该动作并显示其快捷键，动作停用时随之停用。动作每触发一次，`ui.action(…)` 返回一次 true，因此命令只需在一处处理。

```rust,no_run
use cpui::{App, Keymap, Options, Ui};

cpui::actions! {
    /// 编辑器的命令；名字用于键位文本。
    enum Command {
        Save = "save",
        Rescan = "rescan",
    }
}

struct Editor {
    busy: bool,
}

impl App for Editor {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.set_action_enabled(Command::Rescan, !self.busy);
        if ui.action(Command::Save) {
            // 保存。
        }
        if ui.action(Command::Rescan) {
            self.busy = true;
        }
        ui.row().gap(8).children(|ui| {
            ui.button("保存").primary().action(Command::Save);
            ui.button("重新扫描").outline().action(Command::Rescan);
        });
    }
}

fn main() -> Result<(), cpui::Error> {
    let keymap = Keymap::new()
        .bind("mod-s", Command::Save)
        .bind("f5", Command::Rescan)
        .bind("mod-r", Command::Rescan);
    cpui::run(Options::new("编辑器").keymap(keymap), Editor { busy: false })
}
```

- 按键写作修饰键加按键，以 `-` 连接。`mod` 在 macOS 和 iOS 上表示 Command，在其他平台上表示 Ctrl。`cmd` 只存在于 Apple 平台，因此同一张键位表可以包含各平台各自的键。`ctrl`、`alt`、`shift` 在所有平台上含义相同。键名见 `Shortcut::parse`。
- 由有焦点的组件处理的键不会触发动作，例如输入框中的 ⌘A 和字符键、焦点在按钮上时的回车。模态对话框打开时，按键只触发在对话框内部查询的动作。
- `ui.trigger(a)` 触发动作，例如从命令面板触发。`ui.key_for(a)` 返回动作的第一个快捷键，用于显示提示。`Command::all()` 列出全部动作。
- 用户可以重新配置快捷键。`defaults.with_overrides::<Command>(&text)` 解析形如 `rescan = f5, mod-r` 的文本（每行一个动作，`#` 表示注释），并报告无法使用的行。`keymap.to_text::<Command>()` 将键位表写成相同格式的文本。文件的存放位置由应用决定。`ui.set_keymap(keymap)` 使修改后的键位表立即生效。
- 框架提供的文字（例如警告对话框的按钮和编辑菜单）来自 `Locale`，用 `Options::locale` 或 `ui.set_locale` 设置。内置语言以及如何翻译应用，见[国际化](i18n.md)。

菜单栏列出相同的动作。每个菜单项显示动作的快捷键，动作停用时随之停用：

```rust
use cpui::Ui;

cpui::actions! {
    enum Command {
        Save = "save",
        Quit = "quit",
    }
}

fn menus(ui: &mut Ui<'_>) {
    ui.menu_bar().children(|ui| {
        ui.menu("文件").children(|ui| {
            ui.menu_label("文档");
            ui.menu_item("保存").action(Command::Save);
            ui.menu_separator();
            ui.menu_item("退出").action(Command::Quit);
        });
    });
}
```

### 多窗口

一个应用可以打开多个窗口，它们共用同一个 `App`。每个窗口绘制一帧时调用 `ui`，`ui.window()` 返回当前正在构建的窗口。每个窗口有各自的焦点、滚动位置和过渡动画。一个窗口处理输入后，其他窗口随之重新构建，使共用的状态在各窗口中保持一致。主题和深浅色对所有窗口生效。

```rust
use cpui::{App, Options, Ui, Window};

#[derive(Default)]
struct Viewer {
    zoom: f64,
}

impl App for Viewer {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let inspector = Window::named("inspector");
        if ui.window() == inspector {
            ui.slider(&mut self.zoom, 0.5..=4.0);
            if ui.button("关闭").clicked() {
                ui.close_window();
            }
            return;
        }
        ui.text(format_args!("缩放 {:.0}%", self.zoom * 100.0));
        if !ui.is_window_open(inspector) && ui.button("检查器…").clicked() {
            ui.open_window(inspector, Options::new("检查器").size(280, 160));
        }
    }
}
```

- `ui.open_window(窗口, 选项)` 在本帧结束后打开窗口；窗口已打开时将其移到最前。`Window::named(键)` 按名字区分窗口。同一种窗口打开多个时，使用 `Window::named(("文档", 编号))`。
- `ui.close_window()` 关闭正在构建的窗口。最后一个窗口关闭后程序退出。主窗口可以先于其他窗口关闭。
- 字体和字形缓存由所有窗口共用，因此每个新增窗口的开销主要是其自身的呈现缓冲区。
- iOS 和 Android 只支持一个窗口，打开更多窗口的请求会被忽略。完整程序见 `windows` 示例。

## 11. 测试

界面可以在不打开窗口的情况下逐帧驱动。`Offscreen` 是绘制目标，`Context` 保存界面状态并接收输入。

```rust
use cpui::{App, Context, Offscreen, Theme, Ui};

struct Counter(u32);

impl App for Counter {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.button("加一").clicked() {
            self.0 += 1;
        }
    }
}

fn main() -> Result<(), cpui::Error> {
    let mut target = Offscreen::new(200.0, 100.0, 1.0)?;
    let mut ctx = Context::new(Theme::light());
    let mut app = Counter(0);
    ctx.frame(&mut target, &mut app);

    ctx.input.pointer = Some((10.0, 10.0));
    ctx.input.pressed = true;
    ctx.frame(&mut target, &mut app);
    ctx.input.released = true;
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.0, 1);
    Ok(())
}
```

`target.snapshot()` 返回最近一帧的像素，用于截图对比。`ctx.accessibility()` 返回无障碍树，可在其中按角色和名称查找组件。

## 12. 接下来

- [`layout.md`](layout.md)：尺寸规则、对齐、换行、滚动和浮层。
- [`theming.md`](theming.md)：设计令牌（主题里有名字的各项取值）、深浅色和自定义主题。
- [`widgets.md`](widgets.md)：自定义组件的三种写法。
- [`distribution.md`](distribution.md)：安装包、代码签名和公证。
- 示例程序：`cargo run --release -p cpui --example gallery` 展示全部组件。其他示例有 `hello`、`list`、`canvas`、`theme` 和 `windows`。
- 接口文档：`cargo doc -p cpui --open`。每个组件和类型都附有可运行的示例。
