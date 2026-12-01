# 01 — 技术调研与选型决策报告（Research & Decision Record）

> **项目名称**：Shelly（可执行文件 `shelly.exe`）  
> **目标平台**：Windows 10 (1809+) / Windows 11 优先，架构天然兼容 macOS / Linux  
> **使用性质**：GPL-3.0-only 开源原生桌面客户端（无 WebView、极致轻快、免远端部署 Agent）  
> **调研基准日期**：2026-11-30  

> **2026-12-01 实施补充**：当前 vendor 已同步 CPUI 正式 `v0.1.2`（`fce0789`）；本文的 0.1.1 对比为初始调研记录，当前来源与本地窗口补丁以 `vendor/cpui/PATCHES.md` 为准。

---

## 1. 核心需求与现有资产盘点

### 1.1 本地已有资产
1. **应用图标**：[`icon.png`](../icon.png)（1254×1254 PNG，深炭黑圆角底座 + 立体暖银色 `>_` 终端符号，质感与原型中的 Obsidian / Sumi Ink 风格高度统一，可直接用于生成 Windows `.ico` 多尺寸资源与顶栏图标）。
2. **高保真交互原型**：[`fronted-example/`](../fronted-example/)（React 19 + TypeScript + Tailwind 4），已完整定稿视觉与交互规范：
   - **视觉语言**：零分割线（Zero harsh line dividers），完全依靠暖灰宣纸色（Paper `#F3F0E9` / `#FFFFFF`）与深墨黑（Obsidian `#191918` / `#242422`）色块、柔和阴影与圆角岛屿（Island）区分层级。
   - **一体化自绘顶栏**：[`NativeTitlebar.tsx`](../fronted-example/src/components/ssh/NativeTitlebar.tsx)，38px 高度内嵌 App 图标、侧栏开关、滑动胶囊式会话标签栏（`SessionTabStrip`）、快捷连接 `+`、命令面板 `Ctrl+K`、分屏 `Ctrl+D`、SFTP 开关 `Ctrl+E`、IDE 模式切换 `Ctrl+I`、Snippets 浮层、偏好设置 `Ctrl+,` 以及右侧原生风格最小化/最大化/关闭三键。
   - **界面内点击变幻（Morphing Layout）**：[`App.tsx`](../fronted-example/src/App.tsx) 定义了两种无缝切换的工作区形态：
     - **经典终端模式（Classic Shell）**：`左侧主机栏 HostRail (192px)` + `中央终端舞台 TerminalStage（支持双窗格分屏）` + `右侧可选 SFTP 面板 SftpBox (224px)`。
     - **类 VS Code Remote 模式（Remote IDE）**：点击 SFTP 面板上的 `IDE` 按钮、双击远程文件或按 `Ctrl+I`，`左侧主机栏保持不变` + `文件树 SftpBox 移至第二列 (212px)` + `右上变为多标签代码编辑区 RemoteEditorArea（含面包屑、行号、语法高亮、重载、导出、保存）` + `右下变为可拖拽高度的终端抽屉 ResizableBottomTerminal`。
   - **国际化与主题令牌**：[`i18n.ts`](../fronted-example/src/i18n.ts)（简中/英文完整词条）与 [`cpuiTheme.ts`](../fronted-example/src/theme/cpuiTheme.ts)（1:1 对齐 `cpui::Theme` 字段与 `.compact()` 缩放比例）。

---

## 2. 前端框架深度对比：`cpui` (+ `Winc` 参考) vs `gpui-kit`

我们对候选仓库的主分支源码、`Cargo.toml` 及平台适配层进行了逐文件核查：

- **[DEEIX-AI/cpui](https://github.com/DEEIX-AI/cpui)**（`v0.1.1`，Apache-2.0）：从桌面编辑器 [DEEIX-AI/Winc](https://github.com/DEEIX-AI/Winc)（`v0.2.145`）剥离并扩展出的纯 CPU 渲染立即模式原生 UI 框架。
- **[longbridge/gpui-kit](https://github.com/longbridge/gpui-kit)**（`v0.11` / `main v0.12`，Apache-2.0，原 `gpui-component` 重命名合并仓）：基于 Zed GPUI（及 Longbridge 自研分支 [gpui-fast](https://github.com/longbridge/gpui-fast)）构建的重型 GPU 加速桌面组件框架。

### 2.1 架构与实测指标对比表

| 评估维度 | `cpui 0.1.1` + `Winc` 模块复用（最终选定） | `gpui-kit 0.11/0.12` (`gpui-fast` + `gpui-component`) |
|---|---|---|
| **渲染与排版底层** | **100% 纯 CPU 光栅化**（多线程脏区合成）+ `softbuffer`（Win32 GDI `BitBlt` + `GdiFlush`）+ `swash` 直接 `mmap` 系统字体，**零 GPU 上下文** | **GPU 硬件加速**（Windows 下为自研 Win32 窗口 + **DirectX 11 + DirectComposition** + **DirectWrite**） |
| **内存、体积与冷启动** | 空闲内存 **~27 MB**，Release 单文件 **2–6 MB**，冷启动 **<100 ms**，空闲时 **0 FPS / 0% CPU**，虚拟机/RDP/核显零兼容隐患 | 空闲内存 **60–140 MB**（含每窗口 5 张 4×MSAA 路径纹理池），Release **25–60 MB**，400+ crates 依赖树 |
| **Windows 编译环境要求** | **纯 Rust 零外部工具依赖**（仅注意 `russh` 的 `aws-lc-rs` 需开 `prebuilt-nasm`） | `--release` 硬性要求本机安装 Windows SDK **`fxc.exe`** 编译 HLSL 着色器；开 Tree-sitter 需 C 编译器编几十个语法库 |
| **与本地原型的契合度** | **100% 同源**：`cpuiTheme.ts` 中的颜色命名、圆角、控件高度、`.compact()` 密度与 `cpui::Theme` 完全一致 | 约 85%（shadcn 风格相近，但需要重写为 GPUI 的 `Render` + `Entity<T>` + Tailwind 链式调用） |
| **开发心智模型** | **立即模式（Immediate Mode）**：`if ui.button("Save").clicked()` 当场拿结果，纯 Rust `struct` 状态直传，无生命周期与异步闭包地狱 | **保留模式（Retained Entity Model）**：`Entity<T>`、`WeakEntity<T>`、`cx.spawn`、`cx.notify` 样板代码重，且 `0.x` 每周快照容易断 API |
| **终端与等宽网格能力** | **`cpui-render` 原生内置等宽单元格 API**：`Frame::cell_char` / `cell_text` / `cell_sequence` / `cell_ligatures` + `Canvas::ime()` 输入法光标定位 | 官方未内置终端组件；需引入社区 `gpui_xterm` 或从 `winssh-pro` 移植 `TerminalGridElement` 并对齐 `gpui-pre` 快照版本 |
| **轻量远程代码编辑器** | `cpui` 本体仅含基础 `TextInput`；但可直接复用同门 **Winc** 完全无 GUI 耦合的 **`winc-core` (`ropey`) + `winc-syntax`（零 C 依赖预编译 DFA 语法高亮）** | `gpui-component` 开箱自带重型编辑器（支持 20 万行、Tree-sitter 35 语言、LSP 协议接口） |
| **Windows 无边框一体化顶栏** | `cpui 0.1.1` 默认仅开系统标题栏；**需对本地 vendor 的 `cpui` 补约 50 行暴露 `Window` 与 `decorations(false)`，并直接复用 `Winc` 现成的 `windows/touch.rs` (`WM_NCHITTEST`) + `cloak.rs`** | `gpui-component` 内置 `TitleBar` 与 `WindowBorder` 组件 |

### 2.2 选型结论：**坚果断定采用 `cpui` + 参考/复用 `Winc` 核心模块**
1. 你在问题确认中明确选择了 **“轻量无 Agent 远程编辑”**（不需要重型远端 LSP），这彻底消除了 `gpui-kit` 唯一不可替代的优势，同时让你避开了 `gpui-kit` 400+ 依赖、Windows `fxc.exe` 编译门槛、DX11 窗口缩放黑边与每周 `gpui-pre` 版本锁冲突的维护负担。
2. **重要发现澄清**：Winc 自身其实并没有用高层 `cpui` crate，而是直接用 `cpui-render` + 手写布局；但作者刚刚把这套设计语言提炼成了带 **40+ 现成组件**（含 `Tabs`、`Tree`、`Resizable` 分屏、`Dialog`、`Popover`、`ContextMenu`、`Toast`、`TextInput`、`Select`、`Switch`）的 **`cpui 0.1.1`**。
3. 因此，**Shelly 的最优前端路线是“双剑合璧”**：
   - **常规 UI 外壳、弹窗、侧栏、文件树、分屏骨架**：直接用高层 **`cpui`** 组件极速搭出（省去像 Winc 那样手算几千行按钮/弹窗矩形坐标）。
   - **三大硬核底层能力**：直接从 **`Winc`** 搬运现成模块：
     1. Windows 无边框顶栏命中测试与防闪烁启动：`winc-app/src/windows/touch.rs`（支持原生拖拽、边缘缩放、双击放大、右键系统菜单、**Win11 最大化按钮悬停 Snap Layouts 分屏浮层**）+ `winc-app/src/windows/cloak.rs`（`DWMWA_CLOAK` 首帧绘完再显窗）。
     2. 编辑器文本与语法高亮内核：`winc-core`（基于 `ropey 1.6` 的文本缓冲、选区、多步 Undo/Redo、编码行尾处理）+ `winc-syntax`（零 C 依赖预编译 DFA 词法高亮，支持 YAML/JSON/TOML/Shell/Rust/Python/Nginx/Markdown/Dockerfile 等全部常用运维与开发语言）。
     3. 等宽单元格绘制套路：利用 `cpui::Ui::custom` + `cpui::Canvas::ime()`，在 `App::paint` 中直接调用 `cpui_render::Frame::cell_char` / `cell_text` 绘制终端网格与代码编辑器视图。

> **开源协议**：Shelly 采用 **GNU GPL v3.0（`GPL-3.0-only`）**，完整协议见根目录 [`LICENSE`](../LICENSE)。仓库内的第三方代码与资源保留各自的许可证和版权声明，包括 `vendor/cpui` 的 Apache-2.0 许可证、`NOTICE` 及字体许可证。后续复用 Winc、WinSSH Pro 等上游代码时，同样保留其来源与授权声明。

---

## 3. 后端开源项目调研与直接复用方案

为了做到 **“不重复造轮子，直接拆成熟同类型 Rust 项目的后端用”**，我们横向排查了 2025–2026 年 GitHub 上最活跃的原生 Rust SSH 客户端项目，锁定了 **两个黄金级开源参考/复用源**：

### 3.1 核心复用源盘点

| 开源项目 | 仓库链接与协议 | 核心架构亮点 | Shelly 直接复用哪些模块？ |
|---|---|---|---|
| **WinSSH Pro**（主力复用源） | [lantongxue/winssh-pro](https://github.com/lantongxue/winssh-pro)<br>`Apache-2.0` | 2026 年极高质量的中文注释模块化 Rust SSH 客户端，Workspace 拆分极其干净（`winssh-ssh`、`winssh-sftp`、`winssh-proxy`、`winssh-terminal`），底层正是 `russh 0.65` + `russh-sftp 3` + `alacritty_terminal` | 1. **`winssh-ssh/src/connection.rs`**：单条 SSH 连接 `Arc<Handle>` 多路复用（主终端、分屏第二终端、SFTP 子系统、后台命令采集共享同一认证会话，不重复握手！）<br>2. **`winssh-ssh/src/bridge.rs`**：UI 线程与 Tokio 异步 `russh::Channel` 之间的无锁 `mpsc` 双向桥 + 优雅关闭防远端残留僵尸 `pts`<br>3. **`winssh-ssh/src/sftp.rs`**：标准 SFTP 子系统握手 + **独创的 `sudo -S` 免 NOPASSWD 提权启动 `sftp-server` 状态机**（改 `/etc/nginx` 等 root 配置神器！）<br>4. **`winssh-proxy`**：`tokio-socks` SOCKS5 代理拨号封装<br>5. **Windows 构建避坑**：`aws-lc-rs = { features = ["prebuilt-nasm"] }` 免安装 NASM 汇编器直接编译通过 |
| **OxideTerm**（进阶补充源） | [AnalyseDeCircuit/oxideterm](https://github.com/AnalyseDeCircuit/oxideterm)<br>`GPL-3.0` | 包含完善的 Windows Agent 探测、ProxyJump 路由链以及纯 SFTP 驱动的轻量 Remote IDE 文件系统层 (`oxideterm-ide-fs`) | 1. **`oxideterm-ssh/src/agent_endpoint.rs`**：Windows `\\.\pipe\openssh-ssh-agent` 非阻塞探测（`WaitNamedPipeW` 防表单卡死）<br>2. **`oxideterm-ide-fs/src/node_sftp.rs`**：**无 Agent 远程编辑器的标准范本**——用 SFTP `stat` 记录 `mtime` + 内容哈希做保存前冲突检测（防覆盖他人修改）、文件大小上限拦截、二进制文件头嗅探、断线自动透明重连 SFTP 通道重试 |
| **Russh 官方生态** | [warp-tech/russh](https://github.com/warp-tech/russh)<br>`Apache-2.0` | Rust 事实标准的纯异步 Tokio SSH2 协议栈 | 1. **`russh 0.65`** + **`ssh-key`**：支持 Ed25519 / RSA / ECDSA 私钥（含加密 passphrase 解密）、密码认证、`keyboard-interactive`<br>2. **`russh::keys::agent::client::AgentClient`**：原生支持连接 Windows OpenSSH Named Pipe 与 **Pageant**（PuTTY/KeePassXC Agent）<br>3. **`direct-tcpip` 通道**：实现 **ProxyJump 多级跳板机**（在跳板机 `Handle` 上 `channel_open_direct_tcpip` 拿到流，直接喂给下一跳 `russh::client::connect_stream`，纯内存转发，无需落地临时端口！） |

### 3.2 为什么 Remote IDE 模式选“纯 SFTP + SSH 多路复用”而不是上传远端 Agent？
对比 Winc (`winc-server`) / VS Code Remote 与 OxideTerm (`NodeSftpIdeFileSystem`)：
- **VS Code / Winc 植入 Agent 模式**：首次连接需识别远端 CPU 架构（x86_64/aarch64/musl/glibc）、上传几 MB 二进制到 `~/.winc/bin` 并赋予执行权限。在生产容器（Alpine/只读根分区、`noexec` 挂载、受限跳板环境）经常失败或留下垃圾文件。
- **Shelly 采用的无 Agent 模式（纯 SSH 单连接多通道复用）**：
  1. 连上一台主机只建立 **1 条 TCP + SSH 认证会话**（`Arc<russh::client::Handle>`）。
  2. **Channel 1（PTY Shell）**：给 Classic 主终端 / IDE 底部终端跑交互式 Shell。
  3. **Channel 2（PTY Shell，按需）**：按 `Ctrl+D` 分屏时在同一连接秒开第二个 Shell，零额外认证耗时。
  4. **Channel 3（SFTP Subsystem）**：同时支撑 Classic 右侧文件树、IDE 左侧 Explorer、以及 `RemoteEditorArea` 打开/保存远程文件（几百 KB 配置文件读写仅需 10–30ms；遇到权限不足可一键切 `winssh-pro` 同款 `sudo sftp-server` 通道）。
  5. **Channel 4（Exec 短通道，按需）**：右上角心跳延迟测量 / 系统发行版识别（`uname` / `/etc/os-release`），用完即关，绝不污染用户的交互式终端输入行。

---

## 4. 终端仿真与本地加密存储选型

### 4.1 终端仿真引擎：`alacritty_terminal`（配合 `winssh-terminal` 适配层）
- **对比结论**：Winc 的 `winc-pty` 虽然精巧，但它强绑定了独立子进程 `winc-pty.exe` 的进程间管道协议；而 **`alacritty_terminal`（v0.25 / v0.26）** 是纯内存库（`Term` + `vte::ansi::Processor`），经过 Alacritty、Zed、WinSSH Pro 海量验证，原生支持：
  - 完整 xterm-256color / 24-bit TrueColor、vim/htop/btop/tmux 备用屏（Alt Screen）；
  - SGR 鼠标报告模式（支持点击、拖拽、滚轮转发与 `Shift` 强制本地选区逃生门）；
  - Bracketed Paste（自动将 Windows 剪贴板 `\r\n` 折算为 `\n` 并剥离危险 `ESC` 注入）；
  - 10,000 行回滚历史、语义分词双击选中（补齐中文标点分隔符）、正则搜索高亮。
- **对接 CPUI 渲染**：直接复用 `winssh-terminal` 中剥离 GUI 后的 `Emulator` 快照逻辑（`Term` → `Content` 格子数组），在 `cpui` 的 `App::paint` 中按行遍历：先合并连续同色背景画 `frame.rect`，再调 `frame.cell_char` 画字符，性能可达数千 FPS，且零闪烁。

### 4.2 配置与本地加密凭据库（Vault）
- **本地存储路径**：默认 `%APPDATA%\Shelly\`；若 `shelly.exe` 同级目录存在便携文件夹 `data\`，自动切换为 Portable 便携模式（借鉴 Winc 的便携版设计，方便放 U 盘或同步盘）。
- **结构化存储**：**`rusqlite`（开启 `bundled` 静态编译 SQLite，零系统依赖，比 `sea-orm` 轻十倍）** 存储主机配置（`hosts`）、分组、跳板与代理配置、命令片段（`snippets`）、已知主机指纹（`known_hosts`）及偏好设置。
- **密码与私钥安全加密（本地加密 Vault）**：
  - 采用 **`argon2`（密钥派生）+ `chacha20poly1305` 或 `aes-gcm`（AEAD 认证加密）+ `zeroize`（内存擦除）**。
  - **体验平衡（专为个人自用优化）**：支持两种解锁策略供你在设置中切换：
    1. **无感本机绑定模式（默认推荐）**：主密钥自动用 **Windows DPAPI (`CryptProtectData`)** 或 Windows Credential Manager 保护在本机当前登录账号下——启动 `shelly.exe` 自动静默解锁，无需每次输主密码，但数据库文件被拷走到别的电脑完全无法解密。
    2. **主密码锁模式（可选开启）**：设置自定义 Master Password，启动或首次连接时输入一次派生密钥驻留内存。
- **`~/.ssh/config` 兼容导入与解析**：使用纯 Rust 的 **`ssh2-config`** crate 读取 `C:\Users\<User>\.ssh\config`（自动识别 `Host`、`HostName`、`User`、`Port`、`IdentityFile`、`ProxyJump`），支持一键导入或实时映射合并。

---

## 5. 本机开发环境就绪度核查

已实测你当前机器（`E:\Shelly-Project`）的工具链状态：
- **OS**：Windows（当前工作目录 `E:\Shelly-Project`）
- **`rustc` / `cargo`**：**`1.95.0` (2026-04-14)** —— **已完全满足 `cpui 0.1.1` 的 `edition = "2024"` 与 `rust-version = "1.89"` 要求**！（注：若参考 `Winc` 源码，只需删掉或忽略 Winc 仓库根下的 `rust-toolchain.toml` `1.99.1`，其代码在 `1.89+` 同样可编译）。
- **`git`**：`2.51.1.windows.1` —— 可直接拉取 `cpui` / `Winc` / `winssh-pro` 作为对比参考或 `vendor/` 补丁包。
