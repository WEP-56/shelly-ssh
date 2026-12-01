# 04 — 直接开工指南与里程碑拆解（Ready-to-Start Implementation Roadmap）

> 本文档是**从零建仓到完整交付 Shelly v1.0 的逐步执行手册**。每一步都标明了具体的命令、要从哪个开源仓库提取哪些文件、新建哪些模块，以及可量化的验收标准（DoD）。

---

## 0. 开工前一次性准备清单（Bootstrap Checklist）

在 `E:\Shelly-Project` 下初始化工程时，依次执行以下 4 步即可跑通第一个带图标和无边框顶栏的原生空窗口：

### Step 0.1：参考源码与 `vendor/cpui`（已就绪）
上游参考仓库已统一浅克隆在 `E:\Shelly-Project\example\` 下（已在 `.gitignore` 忽略），`vendor/cpui` 已完成无边框窗口补丁（详见 [`vendor/cpui/PATCHES.md`](../vendor/cpui/PATCHES.md)）：
```powershell
# 已存在于 E:\Shelly-Project\example\ 供随时对照复用：
# - E:\Shelly-Project\example\cpui       (DEEIX-AI/cpui 上游原版)
# - E:\Shelly-Project\example\Winc       (DEEIX-AI/Winc 桌面编辑器源码)
# - E:\Shelly-Project\example\winssh-pro (lantongxue/winssh-pro 模块化 SSH/SFTP/终端源码)
```

### Step 0.2：应用图标资产处理（`icon.png` → Windows `.ico` & 顶栏位图）
你根目录已有的 [`icon.png`](../icon.png)（1254×1254）会在两处复用：
1. **Windows 可执行文件与任务栏多尺寸图标**：在 `crates/shelly/build.rs` 中用 `image`（构建期缩放为 16/24/32/48/64/256 px 生成 `target/shelly.ico`）配合 `winres = "0.1"` 写入 PE 资源段，使 `shelly.exe` 在资源管理器、Alt+Tab 与任务栏直接呈现高清图标。
2. **窗口内嵌顶栏左上角图标**：通过 `cpui::Bitmap::from_png(include_bytes!("../../../icon.png"))` 加载传给 `Options::icon` 并在 `NativeTitlebar` 最左侧渲染为 `18×18` 圆角图标。

### Step 0.3：各开源模块“精准提取清单”（Copy & Adapt Map）
避免盲目全量搬运导致无关依赖膨胀，只提取以下最核心文件：

| 目标 Crate | 提取来源路径 | 提取内容与适配改动 |
|---|---|---|
| `vendor/cpui` | `DEEIX-AI/cpui` (`crates/cpui/src/app.rs`, `app/view.rs`, `window.rs`) | 给 `Options` 增加 `pub decorations: bool`，暴露 `ui.raw_winit_window()`、`minimize_window()`、`toggle_maximize()`、`is_maximized()` |
| `shelly-win32` | `Winc/crates/winc-app/src/windows/touch.rs` & `cloak.rs` | 移除 `winc_i18n` 引用，保留纯 `WindowInput` (`WM_NCHITTEST` + `SetWindowSubclass`) 与 `show_cloaked` (`DWMWA_CLOAK`)，补一行 `HTMAXBUTTON` 支持 Win11 悬停分屏 |
| `shelly-ssh` | `winssh-pro/crates/winssh-ssh/src/{connection.rs, bridge.rs, client.rs, exec.rs, sftp.rs, keygen.rs}` | 将 `winssh_domain` 类型替换为 `shelly_domain::HostProfile`；保留 `Arc<Handle>` 多路复用、`SshBridge` 无锁通道与 `sudo -S` SFTP 提权；补入 `ProxyJump` (`channel_open_direct_tcpip`) 和 Windows Agent NamedPipe / Pageant 认证分支 |
| `shelly-terminal` | `winssh-pro/crates/winssh-terminal/src/{emulator.rs, keys.rs, search.rs, links.rs}` | **剥离 `gpui-kit` 依赖**！把 `Entity<Emulator>` / `cx.spawn` 改为纯 Tokio 后台任务驱动 + `Arc<FairMutex<Term>>` + `UiNotifier` 唤醒 `cpui`；键盘映射入参改为 `cpui::{Key, KeyCode, Mods}` |
| `shelly-editor` | `Winc/crates/winc-core` + `Winc/crates/winc-syntax` + 参考 `oxideterm-ide-fs/src/node_sftp.rs` | 直接复用 `winc-core`（`ropey` 编辑/选区/撤销栈）与 `winc-syntax`（预编译 DFA 语言高亮）；外层包一层异步 SFTP `load_remote_file` / `save_remote_file`（保编码、保 LF、校验 `mtime` 防冲突） |

---

## 1. 五阶段开发里程碑（Phased Milestones）

按照**“每一阶段结束都能编译运行、自己当天就能上手体验”**的敏捷节奏拆分为 M1 ~ M5：

---

### ✅ M1（已完成落地）：工程骨架 + 无边框 CPUI 原生窗口壳 + 主题与点击变幻布局
**状态**：**已完成并编译通过（单文件 Release 仅 `4.53 MB`，`cargo run` 直接运行）**。
**目标**：跑起 `shelly.exe`，100% 还原 [`fronted-example`](../fronted-example/) 的视觉质感、一体化顶栏与 Classic ↔ IDE 点击变幻骨架。

- **具体任务**：
  1. 初始化 Cargo Workspace 及全部 8 个成员 crate 空壳，配置根 `Cargo.toml` 与 `crates/shelly/build.rs`（嵌入 `icon.png`）。
  2. 完成 `vendor/cpui` 无边框补丁与 `shelly-win32`（`WindowInput` + `DWMWA_CLOAK`）接入，验证窗口拖动、边缘缩放、双击顶栏放大、最小化/最大化/关闭三键及 Win11 Snap Layouts。
  3. 在 `shelly-app` 实现 `Paper` / `Obsidian` 主题切换、`Ink` / `Paper` 终端表面切换、`.compact()` 紧凑密度，以及 `zh-CN` / `en-US` Fluent 语言包（直接转换 [`i18n.ts`](../fronted-example/src/i18n.ts) 的全部键值）。
  4. 搭出完整布局流：
     - 顶栏 `NativeTitlebar`（含滑动胶囊会话标签、工具图标、Snippets 浮层）；
     - 左侧 `HostRail`（分组筛选、右键菜单、新建/编辑主机弹窗、删除确认弹窗）；
     - `Ctrl+K` 命令面板与 `Ctrl+,` 偏好设置弹窗；
     - `Ctrl+I` / 点击 `IDE` 按钮触发 **Classic Shell ↔ Remote IDE** 布局无缝切换（含底部 `Resizable.vertical` 终端抽屉拖拽与折叠）。
- **验收标准（DoD）**：
  - `cargo run` 启动耗时 < 150ms，空闲 CPU 0%，内存 ~30MB；
  - 界面视觉与 [`main-light.png`](../fronted-example/main-light.png)、[`main-night.png`](../fronted-example/main-night.png)、[`remote-ide.png`](../fronted-example/remote-ide.png) 一致，无闪烁、无突兀边框线。

---

### M2：本地加密存储（Vault）+ `~/.ssh/config` 导入 + 真机 SSH 终端直连
**目标**：打通真实的 SSH 连接与高性能终端渲染，能代替日常 Windows Terminal 连服务器干活。

- **具体任务**：
  1. 实现 `shelly-vault`：SQLite 建表、Windows DPAPI 自动主密钥封装（支持可选主密码模式）、`ChaCha20-Poly1305` 密码/私钥加解密、偏好设置与窗口尺寸持久化。
  2. 实现 `~/.ssh/config` 解析器：读取 `%USERPROFILE%\.ssh\config` 一键导入或同步主机列表。
  3. 实现 `shelly-ssh` 连接核心：
     - 支持 Ed25519 / RSA / ECDSA 私钥认证（文件或 Vault 存储 + passphrase）、密码认证；
     - 支持 Windows OpenSSH Agent（`\\.\pipe\openssh-ssh-agent`）与 Pageant 认证；
     - 支持 **ProxyJump 跳板机递归拨号** 与 **SOCKS5 代理拨号**；
     - 首次连接未知主机弹出 TOFU 指纹确认框并写入 `known_hosts`；
     - 实时 RTT 延迟探测（刷新终端右上角 `18ms` 状态胶囊）。
  4. 实现 `shelly-terminal` + `TerminalStage` 绘制：
     - 对接 `alacritty_terminal`，在 `App::paint` 中通过 `Frame::cell_char` / `cell_text` 绘制 24-bit 真彩网格；
     - 接通 `Canvas::ime()` 中文输入法光标跟随、鼠标划词复制、右键菜单、`Bracketed Paste` 安全粘贴、`Ctrl+D` 同连接秒开第二分屏 Shell、断线一键重连、Snippets 点击注入执行。
- **验收标准（DoD）**：
  - 通过密钥、密码、Windows SSH Agent 及跳板机成功登录远程 Linux 主机；
  - 在终端运行 `vim`、`htop`、`btop`、`tmux`、中文输入与大日志刷屏均丝滑跟手、色彩与框线字符严丝合缝；
  - `Ctrl+D` 分屏秒开且关闭分屏不留远端残留进程。

---

### M3：SFTP 文件树面板 + 流式上传下载 + Sudo 提权
**目标**：打通远程文件浏览与传输能力，为 Classic 右栏和 IDE 左栏提供统一数据源。

- **具体任务**：
  1. 在 `shelly-ssh` 中完善共享 `SftpSession` 管理（断线自动透明重建 + 可选 `sudo -S` 提权模式）。
  2. 实现异步目录懒加载树（`RemoteTreeState`）：按目录排序、显示文件大小/权限/修改时间、支持刷新、新建文件、新建文件夹、重命名、删除（带 `AlertDialog` 二次确认）、复制路径、在当前终端 `cd` 到该目录。
  3. 接入系统原生文件选择框与窗口外部文件拖入（`winit::event::WindowEvent::DroppedFile`，`cpui` 已内置 `input.dropped`）：
     - 支持将 Windows 资源管理器中的文件直接拖进 `SftpBox` 上传到当前远程目录；
     - 支持流式分块上传/下载进度条提示与 `CancellationToken` 中途取消。
- **验收标准（DoD）**：
  - Classic 模式下 `Ctrl+E` 开关右侧 SFTP 面板流畅浏览任意层级目录；
  - 上传/下载几百 MB 归档包不阻塞界面或终端打字，开启 `sudo` 模式可直接读写 `/etc/nginx/`。

---

### M4：Remote IDE 模式完整闭环（多标签语法高亮编辑器 + 终端联动）
**目标**：真正点亮“界面内点击变幻”的灵魂功能——无需装任何远端插件，像本地改代码一样改远程配置与脚本。

- **具体任务**：
  1. 集成 `shelly-editor`：引入 `winc-core`（`ropey` 缓冲、选区、多步 Undo/Redo、缩进）与 `winc-syntax`（DFA 词法高亮规则库）。
  2. 打通远程文件打开管线：
     - Classic 模式下双击文件自动切入 `ide_mode = true` 并在右上 `RemoteEditorArea` 打开标签页；
     - 自动检测文件编码（UTF-8 / GBK）与行尾格式（严格保留 Linux `LF`），大文件（>10MB）与二进制文件友好拦截。
  3. 实现 `RemoteEditorArea` 原生绘制与交互：
     - 顶部无边框胶囊文档标签栏（含未保存修改圆点 `●`、关闭未保存文件提示框）；
     - 面包屑路径栏 + 右侧语言/编码/行列号状态显示；
     - 行号栏（Gutter）+ 彩色代码视口 + 鼠标点选/拖选 + `Canvas::ime()` 中文注释输入 + `Ctrl+F` 页内查找替换；
     - `Ctrl+S` 写回远端（带 `mtime` 冲突检测提示）；
     - `[▶ 在终端中运行]` 按钮一键将脚本执行指令发送到下方 `ResizableBottomTerminal`。
- **验收标准（DoD）**：
  - 点击 `IDE` 或按 `Ctrl+I`，左侧主机栏不动、文件树左移、右上编辑器与右下可伸缩终端瞬间就位，且原终端会话不断连、历史不丢失；
  - 打开远程 `compose.yaml`、`nginx.conf`、`deploy.sh`，语法高亮清晰，修改后 `Ctrl+S` 20ms 内保存成功且不破坏文件权限与 `LF` 换行。

---

### M5：打磨、快捷键细节、便携打包与日常自用调优
**目标**：消除边角毛刺，产出单文件极速 Release 包供自己主力使用。

- **具体任务**：
  1. 窗口位置、最大化状态、侧边栏开关、底部终端高度自动记忆恢复。
  2. 终端内 `Ctrl+F` 搜索高亮与 URL 按住 `Ctrl` 点击打开浏览器。
  3. Release 编译体积与性能优化调校（`cargo build --release`，验证单文件 `shelly.exe` 体积控制在 ~5MB 左右，放任意目录建 `data/` 即变便携版）。

---

## 2. 开发期关键避坑备忘录（Pitfalls & Guardrails）

1. **绝不在 `App::ui` 或 `App::paint` 中做任何阻塞 IO / `block_on`**：所有 SQLite 写库（或走后台写队列）、SSH 拨号、SFTP `stat/read/write` 一律通过 channel 发给后台 Tokio Runtime，完成后通过 `UiNotifier::notify()` 触发下一帧更新。
2. **Windows 换行符陷阱**：
   - 终端粘贴：在 `Bracketed Paste` 模式下务必将 `\r\n` 替换为 `\n`，并过滤掉 `0x1b` (`ESC`)；
   - 远程编辑器保存：读取远程文件时记住原文件的 `LineEnding`（Linux 默认 `LF`），保存编码时按原 `LineEnding` 输出，防止把 `.sh` 脚本存成 `\r\n` 导致远端报错 `/usr/bin/env: ‘bash\r’: No such file or directory`。
3. **SSH 单通道退出不误杀整条会话**：复用 `winssh-pro` 的 `bridge.rs` 设计——当用户在分屏的第二个终端里敲 `exit` 时，只关闭该 `Channel` (`channel.close().await`)，**不要**调用 `handle.disconnect(...)`，否则会把主终端、SFTP 和正在编辑的未保存远程文档一并掐断！
4. **Debug 模式流畅度**：务必保持根 `Cargo.toml` 中的 `[profile.dev.package."*"] opt-level = 2`，否则纯 CPU 光栅化字形混合在 `opt-level = 0` 下帧耗时会慢 10 倍以上，造成“误以为框架卡顿”的假象。
