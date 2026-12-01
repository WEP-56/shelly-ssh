# 版本策略

本文规定 CPUI 版本号的变化规则、哪些改动属于不兼容改动，以及接口的弃用方式。每项改动都记录在[改动记录](../../CHANGELOG.md)中。

本策略从第一个版本 0.1.0 起生效。

## 版本号

版本号写作 `0.次版本.修订版本`，遵循 Cargo 对 0.x 版本的约定：

| 升级 | 例子 | 含义 |
|---|---|---|
| 修订版本 | 0.3.1 → 0.3.2 | 兼容：代码无需修改即可编译，行为不变 |
| 次版本 | 0.3.2 → 0.4.0 | 可能不兼容：升级前请先阅读改动记录中标有 **Breaking** 的条目 |

依赖声明为 `cpui = "0.3"` 时，Cargo 只在 0.3.x 范围内升级。

`cpui` 和 `cpui-render` 使用同一个版本号，并同时发布。

## 承诺的范围

兼容承诺涵盖 `cpui` 根模块导出的所有条目：

- 应用层：`App`、`Ui`、各组件、`Style`、`Theme`；
- 宿主层：`Context`、`Input`、`FrameOutput`、`Offscreen`；
- 经 `cpui` 导出的渲染层类型：`Color`、`Rect`、`Frame` 等。

支持的最低系统版本：macOS 13、Windows 10、Linux（glibc 2.28）、iOS 16、Android 8（API 26）。

以下内容不在承诺范围内，任何版本都可能改动：

- 文档中隐藏的条目：`cpui::doctest`、`Offscreen::with_threads`、`Offscreen::with_buffers`。
- 只有直接依赖 `cpui-render` 才能访问的其他条目。
- `tools/` 下的开发工具。
- `CPUI_TRACE` 日志的内容，以及各类型的 `Debug` 输出。

## 哪些改动算不兼容

### 不兼容，只能随次版本发布

- 删除或重命名公开条目。
- 改变函数的参数、返回值或泛型约束。
- 为 `App`、`Widget`、`Length` 增加没有默认实现的方法。
- 为未标注 `#[non_exhaustive]` 的枚举增加取值。为可以写出全部字段来构造的结构体增加字段，第 3.3 节列出的类型除外。
- 改变文档中写明的行为，使原本正确的代码得到不同的结果。例如：组件标识的推导方式、交互结果各字段的含义、尺寸规则分配空间的方式。
- 提高最低 Rust 版本（现为 1.89）或最低系统版本。
- 将出现在公开接口中的依赖升级到不兼容的版本。这样的依赖有两个：`accesskit`（`Context::accessibility` 的返回值）和 `winit`（Android 上 `run` 的参数）。

### 兼容，可以随修订版本发布

- 新增函数、方法、类型和组件；为 trait 增加带默认实现的方法。
- 为标注了 `#[non_exhaustive]` 的类型增加字段或取值，为第 3.3 节列出的类型增加字段。
- 修复错误，即使已有代码依赖原来的错误行为。这类修复会在改动记录中说明。
- 外观调整：内置主题的令牌取值、组件的默认尺寸和间距、绘制出的像素。逐像素比较截图的测试可能需要更新。这类调整记在 Changed 一节。
- 速度和内存占用的变化。超出[预算](performance.md)按错误处理。
- 新增弃用标注。

### 会继续增长的类型

以下类型已多次增加字段或取值，今后还会继续增加：

| 类型 | 做法 |
|---|---|
| `Key`、`CursorIcon`、`FontError`、`FontKind`、`FontSpec`、`GenericFamily`、`Stroke`、`FileDialogKind`、`IconName` | 标注 `#[non_exhaustive]`：`match` 时要写 `_ =>` 分支 |
| `Response`、`TableResponse`、`FrameOutput`、`Input`、`FileDialog`、`FileFilter`、`Font`、`FontSet`、`FontStack`、`FontWeights`、`Metrics` | 标注 `#[non_exhaustive]`：可以读写字段，但不能写出全部字段来构造；`Input` 用 `Input::default()` 创建，`FileDialog` 用 `FileDialog::open_file()` 等创建，`Font` 用 `Font::new`，`FontSet` 用 `FontSet::default()`，`FontStack` 用 `FontStack::proportional` 或 `monospaced` |
| `Theme`、`Style`、`Options` | 不标注，以便 `Theme { accent, ..Theme::light() }` 的写法继续可用；构造时须以 `..Theme::light()`、`..Style::default()`、`..Options::default()` 结尾，或用链式方法 |

写出 `Theme`、`Style` 或 `Options` 的全部字段而未以 `..` 结尾的代码，在这些类型增加字段后将无法编译。这种情况不视为不兼容改动。

## 弃用

接口改名或被替代时，尽可能先弃用、后删除，以便分两步升级：

1. 加入新接口。旧接口保留并标注 `#[deprecated]`，注明弃用的版本和替代接口。旧接口尽可能改为调用新接口。
2. 弃用标注随某个版本发布后，旧接口最早在下一个次版本删除。例如在 0.3.0 或 0.3.2 中弃用的接口，最早在 0.4.0 删除。

```rust
pub struct Offscreen;

impl Offscreen {
    /// 最近绘制完成的一帧的像素数。
    pub fn snapshot(&self) -> usize {
        0
    }

    /// 最近绘制完成的一帧的像素数。
    #[deprecated(since = "0.3.0", note = "改用 `snapshot`")]
    pub fn image(&self) -> usize {
        self.snapshot()
    }
}
```

- `since` 是首次带有该弃用标注的版本，`note` 注明替代接口。
- 已弃用的条目保留文档，文档第一行注明替代接口。
- 框架自身、示例和文档不再使用已弃用的条目。
- 有些改动无法与旧接口并存，例如改变参数、为 trait 增加必须实现的方法。这类改动不经弃用，随次版本发布，改动记录中会说明迁移方法。

## 阅读改动记录

[改动记录](../../CHANGELOG.md)每个版本一节，节内分为 Added、Changed、Deprecated、Removed 和 Fixed。

- 以 **Breaking** 开头的条目说明迁移方法：旧写法和新写法各占一行。
- 弃用条目注明替代接口，以及最早删除旧接口的版本。
