# 参与 CPUI 的开发

[English](CONTRIBUTING.md) | 简体中文

欢迎报告问题、修复错误、改进文档和贡献新组件。较大的改动（如新组件或公开接口的变更）请先开 issue，就设计达成一致后再动手。

所有参与者须遵守[行为准则](CODE_OF_CONDUCT.md)。安全问题请按 [`SECURITY.md`](SECURITY.md) 私下报告。

## 报告问题

请使用问题报告模板，写明 CPUI 版本、平台，以及能复现问题的最短程序或操作步骤。绘制和布局问题最好附上截图。

## 环境

- Rust 1.89 及以上，以 `Cargo.toml` 中的 `rust-version` 为准。
- iOS 模拟器：需安装 Xcode，并执行 `rustup target add aarch64-apple-ios-sim`。

## 检查

每个 pull request 都须通过 CI 执行的检查：

```bash
scripts/check.sh
```

该脚本执行格式检查、Clippy（警告视为错误），并在开启全部特性的情况下运行所有测试。

根据改动内容，还需运行以下检查：

| 改动 | 命令 |
|---|---|
| 平台相关代码 | `cargo clippy -p cpui --all-targets --target aarch64-apple-ios-sim -- -D warnings`<br>`cargo clippy -p cpui --all-targets --target x86_64-pc-windows-msvc -- -D warnings`<br>`cargo clippy -p cpui --lib --target aarch64-linux-android -- -D warnings` |
| Linux 上的深浅色外观 | `scripts/portal-test.sh`，需要 `dbus`、`python3-dbus` 和 `python3-gi` |
| Linux 上的窗口、输入或剪贴板 | `scripts/x11-test.sh`，需要 Xvfb、openbox、xdotool、xclip 和 ImageMagick |
| iOS 或 Android | `scripts/ios-sim.sh` 或 `scripts/android.sh`，所需工具见各脚本开头的注释 |
| 绘制或布局 | `cargo test -p cpui --test snapshots -- --ignored`，然后检查 `target/tmp/cpui-snapshots/` 中的截图 |
| 每帧执行的代码 | `cargo build --release -p cpui --example hello` 和 `cargo run --release -p cpui-bench` |

基准测试会将结果与[性能预算](../docs/zh-CN/performance.md)对比。其中的窗口测量会打开真实窗口：运行期间请保持窗口在最前，不要操作指针和键盘；标为「受干扰」或「被遮挡」的结果需重新测量。

## Pull request

- pull request 请提交到默认分支 `dev`。`main` 只存放已发布的版本。
- 每个 pull request 只做一件事，新功能和修复的问题须附带测试。
- 用户可见的改动记入 `CHANGELOG.md` 的 `[Unreleased]`：用一句话写清用户能感知到的变化，末尾附 pull request 编号，如 `(#18)`。原因和实现细节写在 pull request 里。
- 改动影响指南中描述的行为时，同步更新指南。
- 签署一次[贡献者许可协议](CLA.md)。首次提交 pull request 时，机器人会请你在 pull request 下留言签署；所有提交作者都签署后，“CLA”检查才会通过。

## 约定

### 代码

- **结构。** 发布的 crate 位于 `crates/`，开发工具位于 `tools/`。每个文件只负责一个主题：每个组件一个文件（`crates/cpui/src/ui/`），平台相关代码按平台放在 `platform/` 下。
- **测试。** 单元测试放在被测模块旁的 `模块名/tests.rs`。行为测试放在 `crates/cpui/tests/`，用 `tests/common` 中的 `Driver` 运行应用、点击、输入，并通过无障碍树查找组件。单个测试文件专用的辅助方法写在 `impl Driver<App>` 中。需要时钟、动画或特定帧序列的测试使用自己的驱动。
- **依赖。** 版本统一在根目录 `Cargo.toml` 的 `[workspace.dependencies]` 中声明。新增依赖须说明理由，因为可执行文件的大小是一项预算。
- **unsafe 代码**一律禁止。平台模块确需使用时，在模块开头显式允许，并为每个 `unsafe` 块写 `// SAFETY:` 注释。
- **注释**使用英文，保持简短。只写代码无法表达的内容：用途、约定、限制，以及非显而易见做法的原因。不复述代码，不记录修改历史、测量数据或方案讨论。

### 文档

- 每个公开条目都有文档注释：首行是一句摘要，末尾是「Examples」一节。函数以第三人称动词开头（`Returns`、`Sets`），字段和常量使用名词短语。
- 界面示例用隐藏行 `# cpui::doctest::show(move |ui| {` 和 `# });` 包裹，状态用隐藏行声明；渲染层示例使用 `# cpui_render::doctest::frame(|frame| {`。所有示例都随 `cargo test --doc` 在离屏环境中运行。
- 指南以英文写在 `docs/` 下，中文版位于 `docs/zh-CN/`，发布在 [cpui.io](https://cpui.io/zh-cn/)。两种语言须同步修改，其中的 Rust 代码会作为测试运行。
- `CHANGELOG.md` 使用英文。
- 代码和注释每行不超过 100 列。

### 接口

- **命名。** 与已有组件和选项的命名保持一致，优先采用界面开发者熟悉的名称，使用蛇形命名。见[设计文档](../docs/zh-CN/design.md)。
- **兼容性。** 每项改动都须对照[版本策略](../docs/zh-CN/versioning.md)检查。不兼容改动在 `CHANGELOG.md` 中的条目以 **Breaking** 开头，并说明迁移方法。改名或替换的接口先用 `#[deprecated]` 弃用，再移除。今后可能增加字段或取值的公开类型标注 `#[non_exhaustive]`。

### 提交信息

提交标题和 pull request 标题使用英文的 `type: subject` 格式，如 `feat: add password inputs`、`fix: keep the caret after a paste`。type 为 `build`、`chore`、`ci`、`docs`、`feat`、`fix`、`perf`、`refactor`、`revert`、`style`、`test` 之一，subject 为简短的祈使短语。改动原因不明显时，在正文中说明。每个 pull request 都会检查这一格式。

## 发布

发布由维护者进行：

1. 在 `dev` 上修改 `Cargo.toml` 中 `[workspace.package]` 的 `version`，把 `CHANGELOG.md` 中的 `[Unreleased]` 改为该版本的章节，写上日期和一句话概述，并更新文末的链接。通过标题为 `chore: release <version>` 的 pull request 合并。
2. 从 `dev` 向 `main` 提交 pull request。检查会确认它来自 `dev`，且该版本尚未发布。
3. 合并后，提交被打上 `v<version>` 标签，并自动创建一个草稿 GitHub Release，说明取自改动记录中的对应章节。
4. 发布草稿后，`cpui-icons`、`cpui-render` 和 `cpui` 会被上传到 crates.io。

## 许可

参与贡献即表示你同意[贡献者许可协议](CLA.md)，贡献的内容按 [Apache License 2.0](../LICENSE) 许可，版权仍归你所有。提交即表示你有权这样做：内容由你本人编写，或已获得雇主等权利人的同意。

第三方代码的许可须与 Apache 2.0 兼容。请在 pull request 中注明其来源和许可，并将需保留的声明加入 `NOTICE`。

CPUI 的名称和标识不随代码一同许可，见 [`TRADEMARKS.md`](../TRADEMARKS.md)。
