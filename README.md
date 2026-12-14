<div align="center">
  <img src="./icon.png" width="96" alt="Shelly Icon" />
  <h1>Shelly</h1>
  <p><b>Windows 优先的纯原生 Rust 轻量 SSH / SFTP 客户端，内置点击变幻的轻量 Remote IDE 工作区。</b></p>
</div>

---

## 分支说明

- `main`：当前 Rust + CPUI 原生版本，代码来自 `Shelly-Project`。
- [`old`](https://github.com/WEP-56/shelly-ssh/tree/old)：迁移前的 Tauri 版本，保留原有代码、提交历史及许可证。

当前原生版本已接入 SQLite 加密凭据库、SSH Config 导入、真实 SSH/Alacritty 终端和 SFTP 文件操作。新安装从空主机列表开始；可以新建主机，或在偏好设置/命令面板导入 SSH Config。支持目录浏览、普通文件传输/取消、sudo SFTP 及远程编辑保存；文件读写采用有界请求流水线，保存会检查版本冲突并保留编码、行尾与权限。编辑器已接入 Winc 的 Rope、事务撤销、跨行高亮、选区与查找替换；已加入窗口状态恢复、终端历史搜索与网页链接打开。真实 Linux 文件操作和传输验收已通过，窗口内的 TUI/IME 交互仍待验收。已验证范围及后续工作见 [`docs/05-backend-progress.md`](./docs/05-backend-progress.md)，人工操作清单见 [`docs/06-interactive-acceptance.md`](./docs/06-interactive-acceptance.md)。

## 项目定位与设计哲学

- **100% 原生编译，零 WebView / 零 GPU 负担**：前端采用 **[CPUI](https://github.com/DEEIX-AI/cpui)**（从桌面编辑器 [Winc](https://github.com/DEEIX-AI/Winc) 剥离的纯 CPU 光栅化立即模式 UI 框架），资源占用与构建体积以 [实施记录](./docs/05-backend-progress.md) 中的当前版本测量为准。
- **温润无分割线色块设计**：提供 **Paper（暖白档案纸）** 与 **Obsidian（深墨黑）** 两套主题，搭配 Windows 11 无边框一体化顶栏（支持原生拖拽与 Snap Layouts 分屏吸附）。
- **单连接多通道 SSH 后端**：复用成熟开源方案（`russh` + `russh-sftp` + `alacritty_terminal`），主终端、分屏终端、SFTP 文件树与远程代码编辑器共享同一条已认证 SSH 会话，支持 `~/.ssh/config` 导入、Windows OpenSSH Agent / Pageant、ProxyJump 多级跳板机、SOCKS5 代理及 `sudo` SFTP 提权。
- **一键变幻 Remote IDE 模式（免远端安装 Agent）**：点击 SFTP 面板上的 `IDE` 按钮或按 `Ctrl+I`，原左侧主机栏保持不变，右侧文件树平滑移入左列，右上方展开多标签语法高亮代码编辑器（基于 `winc-core` + `winc-syntax`），右下方变为可拖拽高度的集成终端，远程文件秒开秒存且原终端会话不断连。

### 交互原型预览

| 经典终端模式（Paper 纸白 + 墨黑终端） | 经典终端模式（Obsidian 深色） | 点击变幻：Remote IDE 模式 |
| :---: | :---: | :---: |
| ![Main Light](./fronted-example/main-light.png) | ![Main Night](./fronted-example/main-night.png) | ![Remote IDE](./fronted-example/remote-ide.png) |

---

## 下载、MCP 与后台运行

GitHub Releases 提供 Windows x64 **Setup 安装包**与 **Portable 便携包**，两个包均附对应源码和许可证。偏好设置的「通用」页可以启用登录自启和关闭到托盘；托盘菜单支持恢复窗口与明确退出。

`shelly.exe --mcp` 启动本地 stdio MCP。握手、工具发现和列出档案不创建窗口或托盘；连接等操作前打开实时监督窗口。提供列出连接、连接、执行命令、任务状态与断开五个工具。一个配置目录同时只允许一个进程访问；客户端配置与行为说明见 [`docs/08-mcp-and-desktop.md`](./docs/08-mcp-and-desktop.md)。

## 快速编译与运行

```powershell
# 开发模式运行（已开启依赖级 opt-level=2，软件光栅化满帧流畅）
cargo run

# 运行全工作区单元测试（含 CPUI Offscreen 无头渲染与 Fluent 多语言静态检查）
cargo test --workspace

# 构建单文件 Release（静态 C 运行时，当前约 12.63 MiB，已内嵌 icon.png）
cargo build --release --locked

# 从已提交源码生成便携包（附源码与许可证）
./scripts/package.ps1 -Installer
```

---

## 仓库现有资产与开工文档导航

### 现有资产与参考目录
- [`crates/`](./crates/)：9 个分层 Workspace Crates（`shelly-domain` / `vault` / `ssh` / `terminal` / `editor` / `win32` / `mcp` / `app` / `shelly`），M1 完整 CPUI 界面与无边框顶栏已落地。
- [`vendor/cpui/`](./vendor/cpui/)：打好 Windows 无边框阴影与窗口控制补丁的 CPUI 引擎（改动清单见 [`PATCHES.md`](./vendor/cpui/PATCHES.md)）。
- `example/`：已克隆好的上游参考源码（`cpui`、`Winc`、`winssh-pro`，供推进 M2~M4 后端时直接提取）。
- [`icon.png`](./icon.png)：应用主图标设计源文件（1254×1254 PNG，已在 `crates/shelly/build.rs` 自动编译嵌入 `shelly.exe`）。
- [`fronted-example/`](./fronted-example/)：使用 React + TypeScript 搭建的高保真交互预览与 CPUI 主题规范真源。

### 直接开工设计文档（`docs/`）
1. **[`docs/01-research-and-decisions.md`](./docs/01-research-and-decisions.md)**  
   **技术调研与选型报告**：`cpui` (+ `Winc`) vs `gpui-kit` 源码级对比，以及 `winssh-pro` / `oxideterm` / `russh` / `alacritty_terminal` 后端开源复用选型决策。
2. **[`docs/02-architecture-and-workspace.md`](./docs/02-architecture-and-workspace.md)**  
   **系统架构与 Workspace 规范**：8 个分层 Crate 目录结构、可直接拷贝的根 `Cargo.toml`、CPUI 主线程 ↔ Tokio 后台无锁通信模型、ProxyJump/Agent 机制与本地加密 SQLite Vault 表结构。
3. **[`docs/03-frontend-ui-and-ide-mode.md`](./docs/03-frontend-ui-and-ide-mode.md)**  
   **前端实现与 Remote IDE 规范**：原型组件到 `cpui` API 的 1:1 映射表、Paper/Obsidian 主题代码、Windows 无边框顶栏 ~45 行补丁 + Winc `WM_NCHITTEST` 复用、终端网格与语法高亮编辑器自绘细节、Classic ↔ IDE 变幻状态机。
4. **[`docs/04-implementation-roadmap.md`](./docs/04-implementation-roadmap.md)**  
   **直接开工路线图与提取清单**：开工前准备命令、从 `cpui` / `Winc` / `winssh-pro` 提取的具体文件路径映射、M1–M5 阶段验收标准（DoD）与 Windows 开发避坑清单。

## 开源协议

除另有声明的第三方代码与资源外，Shelly 采用 **GNU General Public License v3.0（`GPL-3.0-only`）**，完整协议见 [`LICENSE`](./LICENSE)。

`vendor/cpui` 保留其原有 Apache-2.0 [`LICENSE`](./vendor/cpui/LICENSE)、[`NOTICE`](./vendor/cpui/NOTICE) 与字体许可证；Winc 派生的 Windows 顶栏实现及上游版权说明见根目录 [`NOTICE`](./NOTICE)。第三方依赖按各自许可证发布。
