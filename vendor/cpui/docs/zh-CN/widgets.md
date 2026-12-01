# 自定义组件

[English](../widgets.md) | 简体中文

在 CPUI 中，组件是显示一部分界面的代码，没有需要继承的基类。组件有三种写法，可控程度依次递增。

## 1. 函数

最简单的写法是把一部分界面提取为函数，所需数据通过参数传入：

```rust
use cpui::Ui;

/// 带说明的数值，如仪表盘上的一项。
fn stat(ui: &mut Ui<'_>, caption: &str, value: impl std::fmt::Display) {
    ui.card().gap(4).children(|ui| {
        ui.text(caption).text_sm().muted();
        ui.title(value);
    });
}

fn overview(ui: &mut Ui<'_>, files: usize, size: &str) {
    ui.grid(160).gap(16).children(|ui| {
        stat(ui, "文件数", files);
        stat(ui, "大小", size);
    });
}
```

## 2. 组合成 `Widget`

组件有多个可选设置时，将其写成构建器：一个结构体，每个设置对应一个方法。为它实现 `Widget`，再用 `ui.add` 放入界面，用法与内置组件相同：

```rust
use cpui::{Response, Ui, Widget};

/// 标签：可标记为选中的小号边框按钮。
struct Chip<'t> {
    text: &'t str,
    selected: bool,
}

impl<'t> Chip<'t> {
    fn new(text: &'t str) -> Chip<'t> {
        let selected = false;
        Chip { text, selected }
    }

    fn selected(mut self, selected: bool) -> Chip<'t> {
        self.selected = selected;
        self
    }
}

impl Widget for Chip<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let chip = ui.button(self.text).small();
        chip.when(!self.selected, |b| b.outline()).response()
    }
}

fn filters(ui: &mut Ui<'_>, selected: &mut usize) {
    ui.flow().gap(8).children(|ui| {
        for (i, name) in ["全部", "未读", "已归档"].into_iter().enumerate() {
            if ui.add(Chip::new(name).selected(*selected == i)).clicked() {
                *selected = i;
            }
        }
    });
}
```

由内置组件组合而成的组件保留内置组件的全部行为：键盘焦点、过渡动画，以及屏幕阅读器所需的信息。`ui.add` 返回 `Element`，因此该组件同样支持 `.tooltip(…)`、`.disabled(…)`，并可读取 `.clicked()` 等结果。

组件库还可以为组件提供接在 `ui.add` 之后的设置，例如 `ui.add(Rating::new(&mut stars)).max(10)`：为 `Element<'_, '_, Rating>` 实现一个 trait，在其方法中通过 `Element::with` 修改组件。

需要整个组件作为一个整体响应指针时，同样不必自绘。在其容器上用 `.hover(…)`、`.active(…)` 设置悬停和按下时的样式，再用 `children_with_response` 读取结果（见[交互状态](layout.md#交互状态)）。

## 3. 自绘

所需外观无法由内置组件组合实现时，用 `ui.canvas` 绘制：

- **输入**：画布返回的 `Response` 包含点击、悬停和按下状态。绘制期间，`Painter::response` 提供相同的状态。
- **颜色**：颜色和圆角从 `Painter::theme` 获取，深浅色和自定义主题因此无需额外处理。
- **值**：组件修改的值以 `&mut` 传入。值发生变化时，对返回的 `Response` 调用 `mark_changed`。
- **指针**：悬停时用 `ui.set_cursor` 设置指针形状。组件可拖动时，用 `ui.grab` 声明，避免在其上的触摸拖动被识别为滚动。
- **过渡**：在画布之前调用 `ui.animate(键, 目标)`，获得一个平滑变化的值。

下面的评分组件绘制五个圆点，点击第 n 个圆点即为 n 分。`main` 演示自绘组件的测试方法：绘制到离屏目标，再点击第三个圆点。

```rust
use cpui::{App, Context, CursorIcon, Offscreen, Rect, Response, Theme, Ui, Widget};

const DOT: f32 = 16.0;
const GAP: f32 = 6.0;

/// 评分：0 到 5 分。
struct Rating<'v> {
    value: &'v mut u32,
}

impl Widget for Rating<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let value = *self.value;
        let mut response = ui.canvas(5.0 * DOT + 4.0 * GAP, DOT).paint(|p| {
            let hovered = p.response().hovered();
            let (on, off) = (p.theme().accent, p.theme().border_strong);
            for i in 0..5 {
                let x = i as f32 * (DOT + GAP);
                let inset = if hovered { 0.0 } else { 1.0 };
                let dot = Rect::new(x, 0.0, DOT, DOT).inset(inset, inset);
                p.rounded(dot, DOT / 2.0, if i < value { on } else { off });
            }
        });
        if response.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if response.clicked()
            && let Some((x, _)) = ui.pointer()
        {
            let picked = ((x - response.rect().x) / (DOT + GAP)) as u32 + 1;
            *self.value = picked.min(5);
            response.mark_changed();
        }
        response
    }
}

struct Review {
    stars: u32,
}

impl App for Review {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.add(Rating {
            value: &mut self.stars,
        });
    }
}

fn main() -> Result<(), cpui::Error> {
    let mut target = Offscreen::new(200.0, 100.0, 1.0)?;
    let mut ctx = Context::new(Theme::light());
    let mut app = Review { stars: 0 };
    ctx.frame(&mut target, &mut app);

    // 第三个圆点的中心。
    ctx.input.pointer = Some((2.0 * (DOT + GAP) + DOT / 2.0, DOT / 2.0));
    ctx.input.pressed = true;
    ctx.frame(&mut target, &mut app);
    ctx.input.released = true;
    ctx.frame(&mut target, &mut app);
    assert_eq!(app.stars, 3);
    Ok(())
}
```

内容较大，或需要位图、多边形、裁剪时，改用 `ui.custom`。其内容在 `App::paint` 中通过 `Frame` 直接绘制。

## 4. 状态放在哪里

| 状态 | 存放位置 |
|---|---|
| 组件的值（文字、选中项、分数） | 应用自身的字段，以 `&mut` 传给组件 |
| 分区是否展开、弹出层是否打开 | 由 CPUI 保存。对话框通过声明时给定的键打开和关闭：`ui.open_dialog(键)` |
| 过渡的进度 | 由 CPUI 保存，用 `ui.animate` 读取 |
| 组件自身的临时状态（拖动起点、是否显示详情） | 由 CPUI 通过 `ui.local`、`ui.local_mut` 保存，每个实例一份。组件不再显示后，该值被丢弃，并执行其 `Drop` |
| 焦点、光标、滚动位置 | 由 CPUI 按组件标识保存。列表项用 `ui.key` 保持标识稳定 |

仅组件自身使用的状态放入 `ui.local`。下面的按钮自行记录点击次数，两个实例分别计数：

```rust
use cpui::{Response, Ui, Widget};

/// 记录自身点击次数的按钮。
struct Clicks;

impl Widget for Clicks {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let n = ui.local("n", || 0u32);
        let response = ui.button(format_args!("点了 {n} 次")).response();
        if response.clicked() {
            ui.local_mut("n", || 0u32, |n| *n += 1);
        }
        response
    }
}

fn two_counters(ui: &mut Ui<'_>) {
    // 用 `ui.add` 放置的每个实例各有一份计数。
    ui.add(Clicks);
    ui.add(Clicks);
}
```

## 5. 键盘和屏幕阅读器

画布与内置组件一样，可以支持键盘操作，并向屏幕阅读器描述自身：

- `.focusable()` 使其成为 Tab 停靠点。按下时获得焦点；由键盘获得焦点时显示主题的焦点环，圆角由 `.rounded(半径)` 设置。`response.focused()` 返回它是否拥有焦点。
- `.keys(&[…])` 列出它在聚焦时处理的按键，用 `ui.key_pressed_on(&response, 按键)` 读取。它拥有焦点期间，窗口其他位置的 `ui.key_pressed` 不会收到这些按键。`ui.input().shift` 返回 Shift 是否按下。
- `.aria_role(Role::Slider)`、`.aria_label(…)`、`.aria_value(…)` 和 `.aria_range(值, 最小, 最大)` 向辅助技术描述它的角色和当前值。屏幕阅读器通过方向键调节滑块，因此需用 `.keys` 处理方向键。
- `ui.tooltip(&response, 文字)` 显示内容可随指针位置变化的提示，例如图表中指针所在处的数值。
- `Style::focus_ring`、`Style::item` 和 `Style::dimmed` 为盒子应用内置组件的焦点环、行样式和停用样式。

```rust
use cpui::accesskit::Role;
use cpui::{IconName, Key, Rect, Response, Ui, Widget};

/// 0 到 5 颗星，点击或用方向键设置。
struct Stars<'v>(&'v mut u32);

impl Widget for Stars<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        const STAR: f32 = 20.0;
        let value = *self.0;
        let mut response = ui
            .canvas(STAR * 5.0, STAR)
            .keys(&[Key::Left, Key::Right])
            .rounded(4)
            .aria_role(Role::Slider)
            .aria_range(f64::from(value), 0.0, 5.0)
            .paint(|p| {
                let (on, off) = (p.theme().accent, p.theme().border_strong);
                for i in 0..5 {
                    let star = Rect::new(i as f32 * STAR, 0.0, STAR, STAR);
                    p.icon(IconName::Star, star, if i < value { on } else { off });
                }
            });
        if ui.key_pressed_on(&response, Key::Right) {
            *self.0 = (value + 1).min(5);
        }
        if ui.key_pressed_on(&response, Key::Left) {
            *self.0 = value.saturating_sub(1);
        }
        if *self.0 != value {
            response.mark_changed();
        }
        response
    }
}

fn review(ui: &mut Ui<'_>, stars: &mut u32) {
    ui.add(Stars(stars)).aria_label("评分");
}
```

## 6. 文字和输入法

画布也可以接收文字，适合自己排版、自己绘制文字的编辑器：

- `.ime()` 使它在聚焦时接收文字：键入、粘贴，以及用拼音等输入法组字。它同时接收文本框的编辑按键，例如 Backspace、Enter 和方向键，用 `ui.key_pressed_on` 读取。
- `ui.ime_on(&response)` 返回这一帧的文字，把 `ime.text()` 插入到光标处。
- 绘制时，`p.ime()` 返回输入法正在组字的内容 `ime.preedit()`。把它画在光标处，通常带下划线；提交之前它不属于文字。
- `p.ime_caret(矩形)` 告诉输入法光标的位置，候选窗口会在它旁边打开。

只有拥有焦点的组件会收到文字和组字内容。焦点移走后，`ui.ime_on` 返回 `None`，组字内容被丢弃。

```rust
use cpui::{Font, Key, Rect, Response, Sizing, Ui};

/// 自己绘制的一行文字，接收键入和输入法。
fn note(ui: &mut Ui<'_>, text: &mut String) -> Response {
    let font = Font::ui(14.0);
    let editor = ui.canvas(Sizing::FILL, 24).ime().rounded(4).paint(|p| {
        let color = p.theme().foreground;
        let x = 4.0 + p.measure(font, text.as_str());
        p.text(font, (4.0, 4.0), text.as_str(), color);
        if let Some(ime) = p.ime() {
            let width = p.measure(font, ime.preedit());
            p.text(font, (x, 4.0), ime.preedit(), color);
            p.line((x, 21.0), (x + width, 21.0), 1.0, color);
            p.ime_caret(Rect::new(x + width, 4.0, 1.0, 16.0));
        }
    });
    if let Some(ime) = ui.ime_on(&editor) {
        text.push_str(ime.text());
    }
    if ui.key_pressed_on(&editor, Key::Backspace) {
        text.pop();
    }
    editor
}
```
