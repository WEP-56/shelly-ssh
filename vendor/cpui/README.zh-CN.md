<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/logo-dark.svg">
    <img src="docs/images/logo.svg" width="72" alt="CPUI">
  </picture>
  <h1>CPUI</h1>
  <p>原生 Rust 桌面应用框架，完全在 CPU 上渲染。</p>
  <p>
    <a href="https://cpui.io/zh-cn/">官网</a> ·
    <a href="https://cpui.io/zh-cn/guides/guide/">文档</a> ·
    <a href="https://cpui.io/zh-cn/components/">组件</a> ·
    <a href="README.md">English</a>
  </p>
  <p>
    <a href="https://github.com/DEEIX-AI/cpui/actions/workflows/ci.yml"><img src="https://github.com/DEEIX-AI/cpui/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
    <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue.svg" alt="License"></a>
    <a href="Cargo.toml"><img src="https://img.shields.io/badge/rust-1.89%2B-orange.svg" alt="Rust 1.89+"></a>
  </p>
</div>

CPUI 是用于 Rust 桌面应用的原生界面框架。它完全在 CPU 上渲染，不依赖 GPU，一个 800×600 的窗口仅占用 27 MB 内存。

<p>
  <img src="docs/images/gallery-light.png" width="49%" alt="浅色主题下的组件一览">
  <img src="docs/images/gallery-dark.png" width="49%" alt="深色主题下的组件一览">
</p>

> **CPUI 0.1 是第一个正式版本系列**。各平台的支持情况见[平台](#平台)。

## 特点

- **原生。** 应用编译为本机程序，不依赖浏览器或脚本运行时。窗口、输入法、剪贴板、文件对话框和无障碍均使用操作系统自身的接口。
- **轻量。** 空闲的 800×600 窗口占用 27 MB 内存。`hello` 示例的可执行文件为 2 MB，在 macOS 上调用 `run` 后 100 ms 内显示窗口。
- **高效。** 窗口空闲时不绘制，内容变化时只重绘受影响的区域。完整绘制一帧 800×600 画面约需 0.1 ms，滚动十万行列表每帧约需 0.2 ms。见[性能](https://cpui.io/zh-cn/guides/performance/)。
- **即时模式。** 界面是应用状态的函数。组件在调用处返回结果，`if ui.button("保存").clicked()` 即构成完整的点击处理，应用数据无需与界面同步。
- **链式样式。** 布局和外观通过 `.p(24).gap(12)` 这样的链式方法设置。主题是一组具名的颜色和尺寸，提供浅色、深色两种外观和五种灰阶。
- **40+ UI 组件**，包括支持排序与多选的表格、树、虚拟列表、可搜索的选择框、日期与颜色选择器、对话框、侧边面板、菜单和提示消息。

## 快速开始

```toml
[dependencies]
cpui = "0.1.2"
```

```rust
use cpui::{App, Options, Ui};

#[derive(Default)]
struct Counter {
    count: u32,
    name: String,
}

impl App for Counter {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column().p(24).gap(12).children(|ui| {
            ui.heading(format_args!("点击了 {} 次", self.count));
            if ui.button("点击").primary().clicked() {
                self.count += 1;
            }
            ui.text_input(&mut self.name).placeholder("名字");
            ui.progress((f64::from(self.count) / 10.0).min(1.0)).w(200);
        });
    }
}

fn main() -> Result<(), cpui::Error> {
    cpui::run(Options::default(), Counter::default())
}
```

[入门指南](https://cpui.io/zh-cn/guides/guide/)逐步构建第一个应用。

## 组件

| 分类 | 组件 |
|---|---|
| 文字与展示 | 文字、图标、图片、头像、徽章、提示条、按键、骨架屏、加载指示器、进度条、空状态 |
| 输入与控件 | 按钮、切换按钮、切换按钮组、复选框、单选框、开关、滑块、范围滑块、颜色选择器、数字输入框、文本输入框、多行文本框、选择框、组合框、日期选择器、日历、标签页、侧栏项、折叠面板、手风琴 |
| 表单 | 字段、表单 |
| 数据 | 列表、表格、树 |
| 弹出层与菜单 | 弹出框、对话框、侧边面板、抽屉、警告对话框、下拉菜单、右键菜单、菜单栏、提示消息、提示文字 |
| 布局 | 横排、竖排、换行排列、网格、叠放、可用宽度、容器、卡片、分栏、滚动区域、浮层、分隔线、空白 |
| 自绘 | 画布、自定义绘制 |

每个组件的实时效果、代码和选项见 [cpui.io/zh-cn/components](https://cpui.io/zh-cn/components/)。在桌面上可运行 `catalog` 示例查看。

内置图标可在 [cpui.io/zh-cn/icons](https://cpui.io/zh-cn/icons/) 浏览。图标也作为独立的 [`cpui-icons`](crates/cpui-icons) 发布：该 crate 没有任何依赖，以几何数据或 SVG 提供每个图标，可用于任何渲染器。

## 文档

完整文档发布在 [cpui.io](https://cpui.io/zh-cn/)。

指南：

- [入门指南](https://cpui.io/zh-cn/guides/guide/)
- [布局](https://cpui.io/zh-cn/guides/layout/)
- [主题](https://cpui.io/zh-cn/guides/theming/)
- [国际化](https://cpui.io/zh-cn/guides/i18n/)
- [自定义组件](https://cpui.io/zh-cn/guides/widgets/)
- [打包与分发](https://cpui.io/zh-cn/guides/distribution/)

项目：

- [设计](https://cpui.io/zh-cn/guides/design/)：目标、帧模型和接口原则
- [性能](https://cpui.io/zh-cn/guides/performance/)：性能预算与对比
- [路线图](https://cpui.io/zh-cn/guides/roadmap/)：平台支持情况和后续计划
- [版本策略](https://cpui.io/zh-cn/guides/versioning/)：兼容性承诺
- [版本日志](CHANGELOG.md)

## 示例

```bash
cargo run --release -p cpui --example hello    # 文字、按钮、复选框和输入框
cargo run --release -p cpui --example gallery  # 全部组件，随宽度调整布局
cargo run --release -p cpui --example catalog  # 组件目录，每个组件一行
cargo run --release -p cpui --example list     # 十万行的虚拟列表
cargo run --release -p cpui --example canvas   # 画布动画
cargo run --release -p cpui --example icons    # 全部内置图标，可搜索
cargo run --release -p cpui --example theme    # 外观、强调色、字号、圆角和密度
cargo run --release -p cpui --example windows  # 多个窗口共用一个应用
```

## 平台

| 平台 | 最低版本 | 状态 |
|---|---|---|
| macOS | 13 | 已验证 |
| Windows | 10 | 已验证 |
| Linux | glibc 2.28 | 已验证 |
| iOS | 16 | 实验性；已在模拟器中验证 |
| Android | 8（API 26） | 实验性；已在模拟器中验证 |

详见[路线图](https://cpui.io/zh-cn/guides/roadmap/)。

## 参与

欢迎贡献。[`CONTRIBUTING.zh-CN.md`](.github/CONTRIBUTING.zh-CN.md) 介绍开发环境、必需的检查和各项约定。所有参与者须遵守[行为准则](.github/CODE_OF_CONDUCT.md)。安全问题请按 [`SECURITY.md`](.github/SECURITY.md) 报告。

## 鸣谢

CPUI 的诞生离不开以下项目：

- [GPUI](https://www.gpui.rs)
- [shadcn/ui](https://ui.shadcn.com)
- [SwiftUI](https://developer.apple.com/swiftui/)
- [Tailwind CSS](https://tailwindcss.com)
- [swash](https://github.com/dfrg/swash)、[winit](https://github.com/rust-windowing/winit)、[softbuffer](https://github.com/rust-windowing/softbuffer) 和 [AccessKit](https://accesskit.dev)。

## 友链

- [Winc](https://winc.si)
- [DEEIX AI](https://deeix.com)
- [LINUX DO](https://linux.do)

## 许可

采用 [Apache License 2.0](LICENSE) 许可。渲染层拆分自 [Winc](https://github.com/DEEIX-AI/Winc)，见 [`NOTICE`](NOTICE)。
