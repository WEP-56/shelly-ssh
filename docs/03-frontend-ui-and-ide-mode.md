# 03 — CPUI 前端实现、无边框顶栏与 Remote IDE 变幻规范（Frontend & Remote IDE Spec）

> 本文档将你已有的 React 原型（[`fronted-example/`](../fronted-example/)）1:1 映射为原生 **`cpui` + `cpui-render`** 实现方案，涵盖：色板主题、Windows 11 无边框自绘顶栏补丁、终端网格高速渲染、轻量无 Agent 远程代码编辑器，以及点击变幻（Classic Shell ↔ Remote IDE）的状态机。

---

## 1. 原型组件 → 原生 `cpui` 实现精确映射表

| 原型文件 (`fronted-example/src/`) | 原生模块 (`crates/shelly-app/src/`) | 对应 `cpui` / `cpui-render` 原生 API |
|---|---|---|
| `theme/cpuiTheme.ts` | `theme.rs` (`shelly_themes()`) | `cpui::Theme { background, surface, muted, accent, radius_lg: 10.0, .. }.compact()` + 扩展结构体 `TerminalPalette` |
| `i18n.ts` | `locales/zh-CN.ftl`, `locales/en-US.ftl` | `cpui::i18n::Translations` + `cpui::t!("rail.newHost")` 零分配宏 |
| `NativeTitlebar.tsx` | `ui/titlebar.rs` + `shelly-win32::touch` | `Style::row().h(38)` + `ui.tabs()` 胶囊会话条 + `ui.popover()` Snippets + 右侧 Win32 三键（挂 `WM_NCHITTEST`） |
| `HostRail.tsx` | `ui/host_rail.rs` | `Style::column().w(192).bg(theme.muted).rounded(10).p(8)` + `ui.text_input().clearable()` + `ui.sidebar_item()` + `ui.context_menu()` |
| `TerminalStage.tsx` | `ui/terminal_stage.rs` | `ui.canvas(Sizing::FILL, Sizing::FILL).ime()` 采集键盘/输入法 + `ui.custom(tag, ..)` 在 `App::paint` 中调 `Frame::cell_char` 渲染 `alacritty_terminal` 网格 |
| `SftpBox.tsx` | `ui/sftp_box.rs` | 顶栏含 `IDE` 变幻按钮 (`ui.button("IDE").variant(Soft)`) + **`ui.tree()`** 虚拟化远程文件树 + 原生文件框 `ui.open_file_dialog()` 上传下载 |
| `RemoteEditorArea.tsx` | `ui/editor_area.rs` | 顶部文档胶囊标签栏 + 面包屑状态栏 + `ui.canvas().ime()` + `ui.custom(editor_tag, ..)` 调用 `winc-core` & `winc-syntax` 按行号与 Token 着色 |
| `ResizableBottomTerminal.tsx` | `ui/ide_workspace.rs` | **`ui.resizable(&mut self.bottom_term_height).vertical().min(110).max(480)`** + 28px 拖拽胶囊手柄顶栏 + 折叠态 (`height = 28`) |
| `SshModals.tsx` (`CommandPalette`, `HostEditor`, `Preferences`) | `ui/modals.rs` | `ui.dialog()`、`ui.alert_dialog()`、`ui.select()`、`ui.switch()`、`ui.tabs()`、`ui.kbd()`、`ui.toast()` |

---

## 2. 主题色板精确还原（Paper 档案纸白 & Obsidian 深墨黑）

原型最出彩的视觉质感来自 **“无硬分割线（`border` 与背景融合或透明），纯靠色块明度差与柔和阴影分层”**。在 `shelly-app/src/theme.rs` 中直接按 [`cpuiTheme.ts`](../fronted-example/src/theme/cpuiTheme.ts) 构造两套 `cpui::Theme`：

```rust
use cpui::{Color, Theme};

pub fn paper_theme(compact: bool) -> Theme {
    let base = Theme {
        background: Color::hex(0xF3F0E9),          // 窗口暖纸底色
        foreground: Color::hex(0x161615),          // Sumi 墨黑正文
        surface: Color::hex(0xFFFFFF),             // 浮起纯白卡片/选中项
        muted: Color::hex(0xEAE6DD),               // 侧边栏/标签槽底色
        muted_foreground: Color::hex(0x706D64),    // 次要说明文字
        border: Color::hex(0xEAE6DD),              // 弱化分割线，保持色块感
        border_strong: Color::hex(0xDCD7CC),
        accent: Color::hex(0x181817),              // 主按钮墨黑
        accent_hover: Color::hex(0x2B2B29),
        accent_active: Color::hex(0x0B0B0A),
        accent_foreground: Color::hex(0xFCFBF8),
        secondary: Color::hex(0xE5E1D7),
        secondary_foreground: Color::hex(0x161615),
        danger: Color::hex(0xC83737),
        danger_hover: Color::hex(0xB32D2D),
        danger_active: Color::hex(0x992424),
        danger_foreground: Color::hex(0xFFFFFF),
        success: Color::hex(0x2E7D55),
        success_foreground: Color::hex(0xFFFFFF),
        warning: Color::hex(0xB57B24),
        warning_foreground: Color::hex(0xFFFFFF),
        ring: Color::hex(0x161615).alpha(0.15),
        shadow: Color::hex(0x161410).alpha(0.07),
        scrim: Color::hex(0x14120F).alpha(0.24),
        tooltip: Color::hex(0x181817),
        tooltip_foreground: Color::hex(0xFAF8F3),
        selection: Color::hex(0x161615).alpha(0.12),
        radius_sm: 4.0,
        radius: 6.0,
        radius_lg: 10.0,
        ..Theme::light()
    };
    if compact { base.compact() } else { base }
}

pub fn obsidian_theme(compact: bool) -> Theme {
    let base = Theme {
        background: Color::hex(0x191918),
        foreground: Color::hex(0xF3F1EC),
        surface: Color::hex(0x242422),
        muted: Color::hex(0x20201E),
        muted_foreground: Color::hex(0x8E8B82),
        border: Color::hex(0x242422),
        border_strong: Color::hex(0x343430),
        accent: Color::hex(0xF3F1EC),
        accent_hover: Color::hex(0xFFFFFF),
        accent_active: Color::hex(0xDFDDD6),
        accent_foreground: Color::hex(0x151514),
        secondary: Color::hex(0x2B2B28),
        secondary_foreground: Color::hex(0xF3F1EC),
        danger: Color::hex(0xD94848),
        danger_hover: Color::hex(0xE55A5A),
        danger_active: Color::hex(0xB83838),
        danger_foreground: Color::hex(0xFFFFFF),
        success: Color::hex(0x4EA874),
        success_foreground: Color::hex(0x052E16),
        warning: Color::hex(0xD49B42),
        warning_foreground: Color::hex(0x2A1803),
        ring: Color::hex(0xF3F1EC).alpha(0.22),
        shadow: Color::hex(0x000000).alpha(0.42),
        scrim: Color::hex(0x000000).alpha(0.52),
        tooltip: Color::hex(0xF3F1EC),
        tooltip_foreground: Color::hex(0x161615),
        selection: Color::hex(0xF3F1EC).alpha(0.16),
        radius_sm: 4.0,
        radius: 6.0,
        radius_lg: 10.0,
        ..Theme::dark()
    };
    if compact { base.compact() } else { base }
}
```
同时保留原型中独特的 **Paper 模式搭配墨黑终端（`TerminalTone::Ink`: `#161615`）或纸白终端（`TerminalTone::Paper`: `#FDFCF9`）** 双表面选项，满足白天看柔和暖纸侧栏、中间盯高对比度深色代码的舒适视觉。

---

## 3. Windows 无边框一体化顶栏精准改造方案（`vendor/cpui` + `shelly-win32`）

如调研报告所述，上游 `cpui 0.1.1` 默认只打开标准系统标题栏。为了让 `NativeTitlebar` 在 Windows 10/11 上获得**与 VS Code / Winc 完全一致的原生无边框体验**（支持顶栏空白处拖拽、双击最大化、边缘 5px 缩放、右键弹系统窗口菜单、圆角阴影保留），我们只需做两步极小且干净的集成：

### 3.1 对 `vendor/cpui` 的最小化补丁（合计约 45 行，维护成本极低）
1. 在 `vendor/cpui/crates/cpui/src/app.rs` 的 `Options` 结构体新增：
   ```rust
   pub decorations: bool, // 默认 true；Shelly 设为 false（或配合 Win32 DWM 扩展客户区）
   ```
2. 在 `vendor/cpui/crates/cpui/src/app/view.rs` 的 `View::attributes()` 中透传：
   ```rust
   .with_decorations(options.decorations)
   ```
3. 在 `Ui<'_>` 上暴露当前窗口句柄与控制动作（供自绘顶栏按钮调用）：
   - `ui.raw_winit_window() -> Option<&Arc<winit::window::Window>>`（首帧创建窗口后拿一次安装 `shelly-win32::WindowInput` 子类回调）
   - `ui.minimize_window()` / `ui.toggle_maximize()` / `ui.is_maximized() -> bool`

### 3.2 直接复用 `Winc` 的 `shelly-win32` 模块
从 [DEEIX-AI/Winc `crates/winc-app/src/windows/`](https://github.com/DEEIX-AI/Winc/tree/dev/crates/winc-app/src/windows) 直接迁入两个现成文件：
- **`touch.rs` (`WindowInput` + `WindowHitTest`)**：
  - 每帧在 `NativeTitlebar` 布局完成后，把顶栏上所有可交互控件的矩形（侧栏按钮、Session Tabs 区域、`+` 号、右侧工具图标组、最小化/最大化/关闭按钮）收集进 `WindowHitTest { caption_height: 38.0, resize_border: 5.0, client: interactive_rects }`，调用 `window_input.update(hit)`。
  - 顶栏其余空白区域在 Win32 `WM_NCHITTEST` 中自动返回 `HTCAPTION`——系统接管窗口拖动、Aero Snap 贴边分屏、双击缩放以及触控屏手势！
  - **额外增强（Win11 Snap Layouts）**：在 `WindowHitTest::hit` 中对右上角“最大化按钮”矩形返回 `HTMAXBUTTON (9)` 并处理 `WM_NCLBUTTONDOWN`，即可让鼠标悬停在自绘最大化按钮上时自动弹出 Windows 11 原生四分屏布局菜单。
- **`cloak.rs` (`show_cloaked` + `set_cloaked`)**：防止 Windows 无边框窗口在启动首帧绘制前闪一下白框。

---

## 4. “点击变幻”工作区状态机（Classic Shell ↔ Remote IDE）

这是 Shelly 最核心的交互特色——**不断开任何 SSH/SFTP 连接、不重建终端历史、在同一个窗口内丝滑切换工作台形态**。

### 4.1 布局切换前后结构对比

```text
【形态 A：Classic Shell 模式 (ide_mode = false)】
┌────────────────────────────────────────────────────────────────────────────┐
│ [>_] [◧] [ ● prod-tokyo × | ○ mac-mini × ] [+]      [🔍][◫][📁][<>][⚡][⚙][─][□][×] │
├──────────────┬───────────────────────────────────────────┬─────────────────┤
│ HostRail     │ TerminalStage (全尺寸主舞台)               │ SftpBox (可选)  │
│ (192px)      │  ┌──────────────────┬──────────────────┐  │ (224px, 浮起白) │
│ [🔍 筛选   ] │  │ Pane 1 (Primary) │ Pane 2 (Split)   │  │ Files [IDE][↑][×]│
│ 生产         │  │                  │ (Ctrl+D 按需开)  │  │ ▾ 📁 srv        │
│ ● prod-tokyo │  │                  │                  │  │    📄 compose   │
│ ○ api-edge   │  │                  │                  │  │    📄 deploy.sh │
│              │  └──────────────────┴──────────────────┘  │                 │
│ [+ 新建主机] │                                           │ [prod-tokyo SFTP]│
└──────────────┴───────────────────────────────────────────┴─────────────────┘
                                     │
       点击 SftpBox 顶部的 [IDE] 按钮 / 双击任意远程文件 / 按下 Ctrl+I / 顶栏 [<>]
                                     ▼
【形态 B：Remote IDE 模式 (ide_mode = true)】
┌────────────────────────────────────────────────────────────────────────────┐
│ [>_] [◧] [ ● prod-tokyo × | ○ mac-mini × ] [+]      [🔍][◫][📁][<>][⚡][⚙][─][□][×] │
├──────────────┬─────────────────┬───────────────────────────────────────────┤
│ HostRail     │ Explorer        │ RemoteEditorArea (上半部自适应 flex-1)    │
│ (192px 不变!)│ (SftpBox 左移!  │ [📄 compose.yaml ● ×][📄 deploy.sh ×] [▶][💾]│
│ [🔍 筛选   ] │  212px, 静音底) │ prod-tokyo ❯ /srv/compose.yaml  YAML Ln 8 │
│ 生产         │ 资源管理器 [⇄][+]│  1 │ version: "3.9"                      │
│ ● prod-tokyo │ ▾ 📁 srv        │  2 │ services:                            │
│ ○ api-edge   │    📄 compose   │  3 │   gateway:                           │
│              │    📄 deploy.sh │────┴──────────────────────────────────────│
│              │                 │ ══════ 拖拽手柄 (Resizable.vertical) ═════│
│              │                 │ ResizableBottomTerminal (默认 190px 可折叠)│
│              │                 │ >_ 终端 deploy@prod-tokyo (18ms) [◫][🧹][⌄]│
│ [+ 新建主机] │ [prod-tokyo 远程]│ deploy@prod-tokyo:/srv ❯ ./deploy.sh     │
└──────────────┴─────────────────┴───────────────────────────────────────────┘
```

### 4.2 变幻时的数据连续性与状态绑定规则
1. **每个 `SessionTab` 独立维护自己的工作区状态**（切换顶部主机 Tab 时互不串台）：
   - `ide_mode: bool`（当前会话处于 Classic 还是 IDE 模式）
   - `primary_terminal: TerminalInstance` & `secondary_terminal: Option<TerminalInstance>`（**极其关键**：切换到 IDE 模式时，底部 `ResizableBottomTerminal` 渲染的就是**同一个** `primary_terminal` / `secondary_terminal` 实例！你在全屏终端敲了一半的 `vim` 或正在跑的日志，切进 IDE 模式会无缝缩到底部终端抽屉继续滚动，仅通过 `window_change(cols, rows)` 自动自适应新的行列尺寸！）
   - `sftp_tree: RemoteTreeState`（Classic 右侧文件栏和 IDE 左侧 Explorer 共用同一棵已展开的目录树缓存，切换模式时目录展开状态、选中文件完全保留，零网络重新请求）
   - `open_documents: Vec<RemoteDocument>` & `active_doc_id: Option<DocId>`（该主机当前打开的远程文件标签页）
2. **智能窗口尺寸联动**（可选开关，复刻原型 `App.tsx` 第 791–798 行的设计巧思）：
   - 若窗口处于非最大化状态且当前尺寸偏小（例如 Classic 默认 `960×620`），首次切入 `ide_mode` 时可平滑扩展窗口至 `1140×720`（不超出显示器工作区 `work_size`），让三栏 + 底部终端一步到位舒展显示。

---

## 5. 两大自绘核心组件的落地细节

### 5.1 高性能终端画布（`TerminalStage` = `alacritty_terminal` + `cpui`）
原型中为了在浏览器演示用了假命令行的 `<input>`；在真实 Rust 客户端中，我们用 **100% 标准 VT 终端网格**：
1. **布局与输入采集（在 `App::ui` 中）**：
   - 使用 `let resp = ui.canvas(Sizing::FILL, Sizing::FILL).ime().paint(|p| { ... });` 占位并接管焦点与输入法；
   - 根据容器像素宽高除以 `Font::mono(terminal_font_size)` 的 `metrics.cell` 与 `line_height`，算出精确 `(cols, rows)`；若与上一帧不同，立即更新 `Term::resize` 并通过 `SshBridge::window_tx` 发送 SSH `window_change`；
   - 读取 `ui.ime_on(&resp)` 拿到键盘打字、粘贴与中文输入法上屏文本，转换后发往 `SshBridge::input_tx`；并在绘制时调用 `p.ime_caret(cursor_rect)` 让微软拼音/搜狗输入法候选框精准跟随终端光标！
   - 方向键、Ctrl+C、`Tab`、功能键、滚轮、鼠标拖选词直接复用 `winssh-terminal/src/keys.rs` 与 `emulator.rs` 的成熟映射逻辑。
2. **网格像素级高速渲染（在 `App::paint` 中通过 `Ui::custom`）**：
   - 使用 `CustomOptions::new().revision(term.snapshot_revision).opaque(true)`，**终端没新输出且没动选区时，`cpui` 连这片区域都不会重画（0 开销）**！
   - 绘制顺序：
     1. `frame.rounded(rect, 10.0, term_palette.bg)` 铺底；
     2. 遍历可见行的 `GridCell`：将连续相同非默认背景色及选区高亮合并为单条 `frame.rect(...)`；
     3. 对非空格字符调用 **`frame.cell_char(font, (x, baseline), cell_w, width_cells, ch, fg_color, rect)`**（对于带零宽组合符或 Emoji 的格子调 `frame.cell_text` / `frame.cell_sequence`）；`cpui-render` 已内置处理了 CJK 双宽对齐与制表框线 `┌─┐` 无缝拼接！
     4. 根据偏好设置绘制光标（`Block` 实心块 / 失焦空心框、`Bar` 2px 竖线、`Underline` 2px 底线）。

### 5.2 轻量无 Agent 远程编辑器（`RemoteEditorArea` = `winc-core` + `winc-syntax` + `SFTP`）
无需在远端装任何组件，打开、编辑、高亮、保存体验媲美本地编辑器：
1. **打开文件流程（借鉴 `oxideterm-ide-fs`）**：
   - 在文件树单击（IDE 模式）或双击（Classic 模式自动切入 IDE 模式）文件时：
   - 先通过共享 `SftpSession` 查 `stat(path)`：
     - 若 `size > 10 MB`，弹窗提示文件过大建议下载而非在线全量加载；
     - 读取前 8KB 检查是否含 NUL 字节（识别 ELF 二进制/图片，显示只读占位提示如原型中的 `<ELF 64-bit LSB executable>`）；
     - 用 `chardetng` + `encoding_rs` 自动识别 UTF-8 / GBK / UTF-16 编码并记录原始换行符（`LF` / `CRLF` — **极其重要：在 Windows 上改 Linux 的 `.sh` 脚本绝不能把 `LF` 污染成 `CRLF`！**）以及远端 `mtime` 与 SHA256 版本摘要。
   - 加载进 `winc-core` 的 `ropey::Rope` 编辑缓冲，同时按文件扩展名/首行 Shebang 匹配 `winc-syntax::detect` 语言规则初始化 `Highlighter`。
2. **编辑与渲染（在 `shelly-app` 中）**：
   - 左侧 44px 行号栏（Gutter）+ 右侧代码编辑视口，只遍历当前屏幕可见的 30~50 行；
   - 对每一可见行调用 `winc_syntax::highlight_line` 获取 `TokenKind`（Keyword, String, Comment, Function, Type, Number, Operator, Property），映射到 Paper / Obsidian 代码语法色板，逐段用 `frame.cell_text` 绘制；
   - 支持核心高频快捷键：`Ctrl+S`（保存回远端）、`Ctrl+Z` / `Ctrl+Y`（多步撤销重做）、`Ctrl+F`（页内查找条）、`Tab` / `Shift+Tab`（缩进）、选中复制粘贴。
3. **安全保存与一键运行闭环**：
   - **`Ctrl+S` 保存**：后台任务先 `sftp.stat(path)` 对比打开时的 `mtime`；若远端文件在此期间被其他进程改过，弹出 `AlertDialog` 询问“远端文件已变更，是否覆盖？”；确认无冲突后写回字节流（保持原文件 Unix 权限位与 LF 换行），右上角弹绿色 Toast：`已将 compose.yaml 保存到 prod-tokyo`。
   - **右上角 `[▶ 在终端中运行]` 按钮**：若当前文件有未保存修改可自动先保存，然后根据扩展名拼装安全的切换目录并执行指令（如 `cd '/srv' && ./deploy.sh\r` 或 `python3 script.py\r`）直接注入底部的活动终端窗格！

---

## 6. 全局快捷键总表（Windows 优先，对齐原型）

| 快捷键 (Windows) | 功能说明 | 作用域 |
|---|---|---|
| `Ctrl + K` | 打开 / 关闭快速跳转与命令面板（支持直接敲 `user@ip:port` 临时直连） | 全局 |
| `Ctrl + \` | 显示 / 隐藏左侧主机设备栏 (`HostRail`) | 全局 |
| `Ctrl + E` | 显示 / 隐藏 SFTP 文件面板（Classic 模式） | 全局 |
| `Ctrl + I` | **一键变幻：切换 Classic 经典终端 ↔ Remote IDE 工作区模式** | 全局 |
| `Ctrl + D` | 当前会话终端拆分双窗格 / 关闭拆分窗格 | 全局 / 终端 |
| `Ctrl + ,` | 打开偏好设置弹窗（外观 Paper/Obsidian、终端色调、紧凑度、字号、光标、中英文） | 全局 |
| `Ctrl + S` | 保存当前激活的远程文档至 SFTP 服务器 | 编辑器聚焦时 |
| `Ctrl + F` | 页内查找（在编辑器中搜代码 / 在终端中搜回滚历史） | 编辑器 / 终端 |
| `Ctrl + Shift + C` / `Ctrl + Shift + V`（及右键或智能 `Ctrl+C/V`） | 终端复制选区（无选区时 `Ctrl+C` 发送 `\x03` SIGINT 中断）与安全粘贴 | 终端聚焦时 |
| `Ctrl + W` / `Ctrl + Tab` | 关闭当前标签页 / 循环切换顶部会话标签页 | 全局 |
