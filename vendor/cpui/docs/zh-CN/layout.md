# 布局

[English](../layout.md) | 简体中文

界面由嵌套的容器构成。容器把子组件沿一个方向排列，或者叠放在一起，内边距、间距和对齐都可以设置。每个子组件自行决定尺寸：适应内容、占用剩余空间，或者使用固定尺寸。

所有设置都通过链式方法完成。长度以逻辑像素为单位，可以写成整数或浮点数。

## 1. 容器和方向

调用 `ui` 上的方法创建容器，链式写入设置，再在 `children` 中声明子组件：

```rust
use cpui::Ui;

fn header(ui: &mut Ui<'_>) {
    ui.row().w_fill().px(16).py(8).gap(8).children(|ui| {
        ui.heading("文件");
        ui.spacer();
        ui.button("新建").primary();
        ui.button("打开");
    });
}
```

| 容器 | 方向 | 垂直于方向 |
|---|---|---|
| `ui.row()` | 从左到右 | 居中 |
| `ui.column()` | 从上到下 | 靠起点（左侧） |
| `ui.flow()` | 从左到右，一行放满时换行 | 居中 |
| `ui.grid(最小列宽)` | 等宽的列 | 靠起点 |
| `ui.scroll()` | 从上到下，可滚动；加 `.flex_row()` 后横向滚动 | 靠起点 |
| `ui.card()` | 从上到下，带主题的内边距、间距、底色、边框和阴影 | 靠起点 |
| `ui.container(样式)` | 由样式决定 | 由样式决定 |

- 间距默认为 0，用 `.gap(…)` 设置。
- 窗口本身是一个与内容区等大的列，因此在 `App::ui` 中直接声明的组件从上到下排列。
- 未调用 `children` 的容器同样参与布局，只是没有内容，可用于色条。

## 2. 尺寸规则

宽和高各遵循一条规则（`Sizing`）：

| 规则 | 写法 | 含义 |
|---|---|---|
| 适应内容 | 默认 | 刚好容纳内容 |
| 固定 | `.w(240)`、`.h(32)`、`.size(240, 32)` | 固定的逻辑像素数 |
| 占满 | `.w_fill()`、`.h_fill()`、`.fill()` | 先容纳内容，再占用父容器的剩余空间 |
| 按权重 | `.w(Sizing::Grow(2.0))` | 按权重分配剩余空间；`Sizing::FILL` 的权重为 1 |
| 按比例 | `.w(Sizing::Percent(0.5))` | 父容器内容区的一定比例 |

无论采用哪条规则，都可以用 `.min_w(…)`、`.max_w(…)`、`.min_h(…)`、`.max_h(…)` 限定尺寸范围。下限与上限冲突时，以下限为准。占满的子组件达到上限后，剩余空间分给其兄弟组件。容器设有宽度上限时，其中的文字按该宽度折行：

```rust
use cpui::Ui;

fn message(ui: &mut Ui<'_>, text: &str) {
    ui.column().max_w(320).p(12).bg_muted().rounded_lg().children(|ui| {
        ui.text(text);
    });
}
```

占满和按权重只能分配父容器**已有的**空间。适应内容的父容器没有剩余空间，子组件的 `w_fill()` 因此不起作用。此时应为父容器也设置占满或固定尺寸，并对其上直到窗口的每一层容器做同样的处理。

```rust
use cpui::{Sizing, Ui};

fn columns(ui: &mut Ui<'_>) {
    ui.row().w_fill().gap(12).children(|ui| {
        ui.column().w(200).children(|ui| {
            ui.text("固定 200");
        });
        ui.column().w_fill().children(|ui| {
            ui.text("剩余的三分之一");
        });
        ui.column().w(Sizing::Grow(2.0)).children(|ui| {
            ui.text("剩余的三分之二");
        });
    });
}
```

两个 `w_fill()` 的子组件平分剩余空间，但都不会窄于自身内容。输入框、数字框、滑块、进度条和表格默认占满，因此输入框与按钮位于同一行时，按钮之外的空间都归输入框：

```rust
use cpui::Ui;

fn search(ui: &mut Ui<'_>, query: &mut String) {
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text_input(query).placeholder("搜索");
        ui.button("搜索").primary();
    });
}
```

按钮、选择框和文字的宽度适应内容，需要其他宽度时设置 `.w(…)` 或 `.w_fill()`。

## 3. 内边距、间距和对齐

- `.p(16)` 设置四边的内边距，`.px(16)` 设置左右，`.py(8)` 设置上下，`.pt`、`.pr`、`.pb`、`.pl` 各设置一边。四边各不相同时用 `.padding(Edges { … })`，横向、纵向各一个值时用 `Edges::xy(16, 8)`。
- `.gap(8)` 设置相邻子组件之间的距离，换行时也是行与行之间的距离。`.gap_x(…)` 和 `.gap_y(…)` 分别设置横向和纵向的距离。
- `.justify_start()`、`.justify_center()`、`.justify_end()`、`.justify_between()` 决定子组件沿方向的位置。`.justify_around()`、`.justify_evenly()` 把空余空间分布在子组件周围。
- `.items_start()`、`.items_center()`、`.items_end()`、`.items_stretch()` 决定子组件在垂直于方向上的位置。`.center()` 使子组件在两个方向上都居中。
- 行上的 `.items_baseline()` 使各子组件的文字对齐到同一条基线，与字号无关。适用于大号数字配小号标签，或标签配输入框。
- `.self_start()`、`.self_center()`、`.self_end()`、`.self_stretch()` 设置单个子组件在垂直于方向上的对齐，适用于容器和任何组件：`ui.button("保存").self_end()`。
- `ui.spacer()` 占用所在容器的剩余空间，把其后的组件推到另一端。
- `.aspect_ratio(16.0 / 9.0)` 保持宽高比：高度随宽度变化，或宽度随固定的高度变化。
- `.layout_priority(1.0)` 决定一行放不下时哪些子组件先收缩。可折行或可截短的文字按优先级从低到高依次变窄。例如，文件名保持完整，旁边的路径被截短。
- `.offset(x, y)` 使元素偏离容器为其安排的位置，不影响其他元素。适用于伸出角落的徽章。

```rust
use cpui::Ui;

fn dialog_buttons(ui: &mut Ui<'_>) {
    ui.row().w_fill().gap(8).justify_end().children(|ui| {
        ui.button("取消");
        ui.button("确定").primary();
    });
}

fn empty_state(ui: &mut Ui<'_>) {
    ui.column().fill().center().gap(8).children(|ui| {
        ui.heading("这里还没有内容");
        ui.text("点「新建」开始。").muted();
    });
}

fn total(ui: &mut Ui<'_>, files: usize) {
    ui.row().items_baseline().gap(8).children(|ui| {
        ui.title(files);
        ui.text("个文件").muted();
    });
}
```

### 叠放

`ui.stack()` 将子组件叠放在一起。后声明的子组件覆盖先声明的，叠放容器的尺寸取最大的子组件。

每个子组件单独对齐，默认位于左上角。在叠放容器上设置 `justify_*`（横向）和 `items_*`（纵向）对齐全部子组件，在单个子组件上设置 `.justify_self_*()` 和 `.self_*()` 只对齐该子组件。

```rust
use cpui::Ui;

/// 右上角带计数的头像。
fn avatar(ui: &mut Ui<'_>, unread: u32) {
    ui.stack().children(|ui| {
        ui.row().size(40, 40).rounded(20).bg_muted().children(|_| {});
        ui.badge(unread).self_start().justify_self_end();
    });
}
```

叠放容器与其他容器一样在布局中占用空间。浮于窗口内容之上、不占空间的层（例如菜单）应使用[浮层](#7-浮层)。

## 4. 文字

文字按所在容器的宽度折行，断行遵循标准规则：中日韩文字在字与字之间断开，其他文字在空格处断开。`\n` 强制换行。没有固定宽度的容器随文字变窄，但不会窄于最长的词。

泰文、老挝文、高棉文和缅甸文的词与词之间没有空格。`word-break` 功能使这些文字在词的边界处折行。该功能默认关闭，因为所需的词典会使程序增大约 1.1 MB。关闭时，这些文字在任意两个字符之间断开。

```toml
cpui = { version = "0.1.2", features = ["word-break"] }
```

- `ui.text(…).truncate()` 使文字保持单行，放不下时以“…”截短。`ui.list` 和表格行中的文字默认截短。
- `ui.text(…).text_align(Align::Center)` 使每一行在文字组件内居中或右对齐。只有组件宽于文字时才有可见效果。
- 容器上的 `.text_sm()`、`.muted()`、`.text_color(…)`、`.text_size(…)` 作用于其中声明的文字和图标，除非它们另行设置：

```rust
use cpui::Ui;

fn footer(ui: &mut Ui<'_>, seconds: f32) {
    ui.row().w_fill().px(16).py(8).gap(16).text_sm().muted().children(|ui| {
        ui.text(format_args!("扫描用时 {seconds:.1} 秒"));
        ui.spacer();
        ui.text("回车打开");
    });
}
```

## 5. 换行和网格

`ui.flow()` 在一行放满时换到下一行，每个子组件保持自身宽度，适用于标签和按钮组。`.flex_wrap()` 使任意行换行。`.flex_row()` 和 `.flex_col()` 设置容器的方向，例如根据窗口宽度切换。

`ui.grid(最小列宽)` 把子组件依次放入等宽的列，列数取能容纳的最大值。窗口变窄时列数减少，最少为一列。

```rust
use cpui::Ui;

fn overview(ui: &mut Ui<'_>) {
    ui.grid(240).gap(16).children(|ui| {
        for (name, value) in [("处理器", "12%"), ("内存", "4.1 GB"), ("磁盘", "38%")] {
            ui.card().children(|ui| {
                ui.text(name).muted();
                ui.heading(value);
            });
        }
    });
}
```

要根据可用空间选择布局，调用 `ui.available_width()`。它返回正在声明的容器的宽度，而不是窗口的宽度，因此同一段界面放在任何位置都能自行适应：宽时横排，窄时竖排。宽度变化时，界面在同一帧内重新构建。

```rust
use cpui::{Style, Ui};

fn profile(ui: &mut Ui<'_>) {
    ui.column().w_fill().p(12).children(|ui| {
        let wide = ui.available_width() >= 320.0;
        let style = if wide { Style::row() } else { Style::column() };
        ui.container(style.gap(12)).children(|ui| {
            ui.heading("陈小明");
            ui.text("产品设计").muted();
        });
    });
}
```

`ui.grid_cols(n)` 固定为 n 个等宽列，不随宽度变化。设置了 `.col_span(k)` 的子组件占 k 列，当前行剩余的列数不足时移到下一行。

```rust
use cpui::Ui;

fn settings(ui: &mut Ui<'_>, name: &mut String, note: &mut String) {
    ui.grid_cols(2).gap(12).children(|ui| {
        ui.text_input(name).placeholder("名称");
        ui.button("检查").outline();
        ui.text_input(note).placeholder("备注").col_span(2);
    });
}
```

## 6. 滚动

`ui.scroll()` 纵向滚动，加 `.flex_row()` 后横向滚动。它在滚动方向上的尺寸不由内容决定，因此需要设置以下一项：

- `h_fill()`：分得剩余空间。
- `h(240)`：固定尺寸。
- `max_h(240)`：上限。内容未达上限时与内容等高，超过上限时滚动。弹出层借此保持在窗口之内。

三项都未设置时，它在滚动方向上不占空间。

```rust
use cpui::Ui;

fn changelog(ui: &mut Ui<'_>, entries: &[String]) {
    ui.scroll().w_fill().h(240).p(12).gap(8).children(|ui| {
        for entry in entries {
            ui.text(entry);
        }
    });
}
```

```rust
use cpui::Ui;

fn suggestions(ui: &mut Ui<'_>, items: &[&str]) {
    // 与各项等高，最高 200；超出时滚动。
    ui.scroll().w_fill().max_h(200).children(|ui| {
        for item in items {
            ui.text(item);
        }
    });
}
```

行数多且行高相同时，使用 `ui.list(行数).row_height(行高).show(|ui, row| …)`，它只构建可见的行。带表头的数据使用 `ui.table`，其表体同样只构建可见的行。

## 7. 浮层

`ui.overlay(位置)` 声明一个浮于其他内容之上的容器。它不占用父容器的空间，不受父容器裁剪，超出窗口时会被移回窗口内。位置由 `Place` 指定：

| 值 | 位置 |
|---|---|
| `Place::Below(矩形)` | 在矩形下方，与其左对齐；下方空间不足时放在上方 |
| `Place::At(x, y)` | 左上角位于窗口中的指定位置 |
| `Place::Center` | 窗口正中 |
| `Place::Fill` | 铺满窗口 |

矩形通常取自组件的 `Response::rect`。提示文字、弹出框、右键菜单和对话框都基于浮层实现，多数情况下应使用 `.tooltip(…)`、`ui.popover`、`ui.context_menu` 和 `ui.dialog`，而不是 `ui.overlay`。

```rust
use cpui::{Place, Ui};

fn hint(ui: &mut Ui<'_>, visible: bool) {
    let help = ui.button("帮助").response();
    if visible {
        let tip = ui.overlay(Place::Below(help.rect())).p(12).bg_surface();
        tip.bordered().rounded_lg().children(|ui| {
            ui.text("按 F1 查看完整的帮助。");
        });
    }
}
```

## 8. 外观

容器的外观同样通过链式方法设置：

| 方法 | 作用 |
|---|---|
| `.bg(颜色)`、`.bg_muted()`、`.bg_surface()` | 底色；具名方法使用主题的 `muted` 和 `surface` 色 |
| `.rounded(半径)`、`.rounded_sm()`、`.rounded_md()`、`.rounded_lg()`、`.rounded_full()` | 圆角；具名方法使用主题的圆角半径 |
| `.border(宽度, 颜色)`、`.bordered()` | 边框；`.bordered()` 为 1 像素宽、主题边框色 |
| `.shadow(模糊, 偏移, 颜色)`、`.shadow_sm()`、`.shadow_md()`、`.shadow_lg()` | 阴影；具名方法使用主题的阴影色 |
| `.ring(宽度, 颜色)` | 边框外的一圈，用作焦点环 |
| `.opacity(0–1)` | 容器及其全部内容的不透明度 |
| `.overflow_hidden()` | 裁剪子组件超出容器范围的部分 |
| `.disabled(true)` | 停用其中的全部组件 |
| `.when(条件, \|c\| …)`、`.when_some(可选值, \|c, v\| …)` | 满足条件时才应用设置 |
| `.hover(\|s\| …)`、`.active(\|s\| …)`、`.focus_within(\|s\| …)` | 悬停、按下或其中的控件持有焦点时的外观；见下文 |

### 交互状态

指针位于容器上、容器被按下，或其中的控件持有键盘焦点时，容器可以切换外观。闭包中可以修改底色、边框、圆角、阴影、焦点环和不透明度，变化按主题的动效时长过渡。这些方法须写在其他样式方法之后。指针位于容器内的组件上时，也视为位于容器上。

卡片或行需要整体响应点击时，使用 `children_with_response`，它同时返回容器的 `Response`。点击容器内的组件时，点击归该组件。

```rust
use cpui::Ui;

fn option(ui: &mut Ui<'_>, name: &str, selected: bool) -> bool {
    let t = ui.theme();
    let border = if selected { t.accent } else { t.border };
    let card = ui.column().w_fill().p(12).border(1, border).rounded_md();
    let card = card.hover(|s| s.bg(t.muted)).active(|s| s.bg(t.secondary));
    let (_, card) = card.children_with_response(|ui| {
        ui.text(name).font_bold();
    });
    card.clicked()
}
```

其他颜色取自主题。应在开始链式设置之前用 `let t = ui.theme();` 取出主题，因为链式设置会持续借用 `ui`。详见 [`theming.md`](theming.md)。

要定义一次样式并多处复用，可编写返回 `Style` 的函数，再用 `ui.container` 放置。`Style` 的方法与容器相同，但不包括读取主题的方法：

```rust
use cpui::{Style, Theme, Ui};

fn panel(t: &Theme) -> Style {
    Style::column().w(280).h_fill().p(16).gap(12).bg(t.muted)
}

fn sidebar(ui: &mut Ui<'_>) {
    let t = ui.theme();
    ui.container(panel(&t)).children(|ui| {
        ui.heading("规则");
    });
}
```

## 9. 常见的页面结构

侧栏加内容区：最外层的容器占满窗口，侧栏宽度固定，内容区占用剩余空间并可滚动。

```rust
use cpui::Ui;

fn page(ui: &mut Ui<'_>, section: &mut usize) {
    ui.row().fill().items_stretch().children(|ui| {
        ui.column().w(200).p(12).gap(4).bg_muted().children(|ui| {
            for (i, name) in ["通用", "外观", "关于"].into_iter().enumerate() {
                let button = ui.button(name).w_fill().when(*section != i, |b| b.ghost());
                if button.clicked() {
                    *section = i;
                }
            }
        });
        ui.scroll().fill().p(24).gap(12).children(|ui| {
            ui.title("设置");
            ui.text("所选分区的内容放在这里。");
        });
    });
}
```

需要用户可调整侧栏宽度时，使用 `ui.resizable`。它以 `&mut f32` 接收第一个面板的宽度，拖动分隔条时更新该值。两个面板依次声明，因此每个闭包都可以借用应用状态。

```rust
use cpui::Ui;

fn page(ui: &mut Ui<'_>, sidebar: &mut f32, section: &mut usize) {
    ui.resizable(sidebar)
        .min(140)
        .max(360)
        .first(|ui| {
            ui.column().fill().p(12).gap(4).children(|ui| {
                for (i, name) in ["通用", "外观", "关于"].into_iter().enumerate() {
                    let button = ui.button(name).w_fill().when(*section != i, |b| b.ghost());
                    if button.clicked() {
                        *section = i;
                    }
                }
            });
        })
        .second(|ui| {
            ui.scroll().fill().p(24).gap(12).children(|ui| {
                ui.title("设置");
            });
        });
}
```

`.vertical()` 使两个面板上下排列，此时 `size` 为第一个面板的高度。分栏占满分配给它的空间，因此应放在有尺寸的容器中，或放在窗口的最外层。

## 10. 常见问题

| 现象 | 原因和解决办法 |
|---|---|
| `w_fill()` 没有变宽 | 父容器适应内容，没有剩余空间。为父容器也设置 `w_fill()` 或固定宽度 |
| 滚动容器不占空间 | 它在滚动方向上的尺寸不由内容决定。使用 `h_fill()`、固定高度或 `max_h()` |
| 焦点跳到相邻的列表项 | 列表会增删或重新排序，但列表项没有键。用 `ui.key` 包住每一项 |
| 文字不折行 | 所在容器没有宽度限制，或文字位于 `ui.list`、表格行中。为容器设置宽度 |
| 行中的子组件未撑满行高 | 行默认使子组件居中。在行上设置 `.items_stretch()` |
