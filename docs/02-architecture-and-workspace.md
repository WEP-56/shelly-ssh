# 02 — 系统架构与 Workspace 设计规范（Architecture & Workspace Spec）

> 本文档定义 `Shelly` 的 Cargo Workspace 模块划分、单向下沉依赖准则、核心数据结构、SSH 多路复用通道模型，以及 CPUI 渲染线程与 Tokio 异步运行时的通信机制。本文含最初设计模板；实际已实现接口、版本和修正见 [`05-backend-progress.md`](./05-backend-progress.md)，依赖以根 `Cargo.toml` / `Cargo.lock` 为准。

---

## 1. 仓库目录与 Cargo Workspace 结构

采用**严格单向下沉**的分层 Workspace 设计（借鉴 `Winc` 与 `winssh-pro` 的成熟拆分经验：后端核心完全不知道 GUI 框架的存在，方便独立单测与极速增量编译）：

```text
E:\Shelly-Project\
├── Cargo.toml                     # Workspace 根配置、统一依赖钉死、编译优化 Profile
├── build.rs                       # (或在 crates/shelly/build.rs) 编译 icon.png -> Windows .ico 资源与 Manifest
├── icon.png                       # 已有应用主图标资产 (1254x1254)
├── fronted-example/               # 已有高保真 React + CPUI 令牌交互原型（视觉与交互真源，workspace exclude）
├── docs/                          # 开工架构与实现规范文档
│   ├── 01-research-and-decisions.md
│   ├── 02-architecture-and-workspace.md
│   ├── 03-frontend-ui-and-ide-mode.md
│   └── 04-implementation-roadmap.md
├── vendor/                        # 本地薄补丁依赖（workspace exclude）
│   └── cpui/                      # 从 DEEIX-AI/cpui v0.1.1 检出，仅打 ~50 行无边框窗口与 HWND 暴露补丁
└── crates/
    ├── shelly-domain/             # [L0 领域模型层] 纯数据结构：HostProfile, AuthConfig, ProxyJump, Snippet, ThemeMode
    ├── shelly-vault/              # [L1 存储与加密层] SQLite (rusqlite) + DPAPI/Argon2 ChaCha20-Poly1305 + ~/.ssh/config 导入
    ├── shelly-ssh/                # [L2 网络与协议层] Tokio 全局 Runtime、russh 连接池、Agent/Pageant、ProxyJump/SOCKS5、SFTP (含 sudo)
    ├── shelly-terminal/           # [L2 终端仿真层] alacritty_terminal 网格缓冲、VT 解析、键鼠编码、选区、Bracketed Paste、快照导出
    ├── shelly-editor/             # [L2 轻量远程编辑层] 移植/封装 winc-core(ropey) + winc-syntax(DFA 高亮) + SFTP 异步读写与冲突检测
    ├── shelly-win32/              # [L2 Windows 平台增强层] 移植 Winc 的 touch.rs (WM_NCHITTEST 无边框顶栏/Snap) + cloak.rs + DPAPI
    ├── shelly-app/                # [L3 界面与工作区层] cpui::App 状态机、Paper/Obsidian 主题、Classic <-> Remote IDE 变幻布局、全部组件与绘制
    └── shelly/                    # [L4 二进制壳] 极薄 main.rs (#![windows_subsystem = "windows"]) + winres 图标嵌入
```

### 依赖流向铁律（严禁反向依赖或循环依赖）
```text
shelly-domain
    ▲
    ├── shelly-vault      (仅依赖 domain)
    ├── shelly-ssh        (依赖 domain, vault 凭据解密接口)
    ├── shelly-terminal   (依赖 domain, shelly-ssh 的字节流桥 SshBridge)
    ├── shelly-editor     (依赖 domain, shelly-ssh 的 SftpSession)
    └── shelly-win32      (仅依赖 windows-sys, winit, cpui-render::Rect)
            ▲
            └── shelly-app (汇聚全部下层 crate + cpui)
                    ▲
                    └── shelly (可执行文件入口)
```

---

## 2. 根 `Cargo.toml` 标准模板（Windows 免折腾可直接编译）

以下配置已解决 Windows 下最常见的三大构建痛点：
1. **`aws-lc-rs` 开启 `prebuilt-nasm`**：免去本机手动安装 NASM 汇编器；
2. **`[profile.dev.package."*"] opt-level = 2`**：解决软件光栅化（`cpui-render`/`swash`）和终端解析（`alacritty_terminal`）在 Debug 模式下卡顿的问题，同时保留你自己的 `shelly-*` crate `opt-level = 0` 秒级增量编译；
3. **`rusqlite` 开启 `bundled`**：静态内置 SQLite C 源码，纯 `cargo build` 一键出单文件 `shelly.exe`。

```toml
[workspace]
resolver = "3"
members = ["crates/*"]
default-members = ["crates/shelly"]
exclude = ["fronted-example", "vendor"]

[workspace.package]
version = "0.1.0"
edition = "2024"
rust-version = "1.89"
license = "GPL-3.0-only"

[workspace.dependencies]
# 内部模块
shelly-domain = { path = "crates/shelly-domain" }
shelly-vault = { path = "crates/shelly-vault" }
shelly-ssh = { path = "crates/shelly-ssh" }
shelly-terminal = { path = "crates/shelly-terminal" }
shelly-editor = { path = "crates/shelly-editor" }
shelly-win32 = { path = "crates/shelly-win32" }
shelly-app = { path = "crates/shelly-app" }

# UI 与渲染引擎（通过 vendor/cpui 挂载无边框顶栏补丁）
cpui = { path = "vendor/cpui/crates/cpui", features = ["png", "i18n"] }
cpui-render = { path = "vendor/cpui/crates/cpui-render" }
cpui-icons = { path = "vendor/cpui/crates/cpui-icons" }
winit = "0.30"

# 异步运行时与通道
tokio = { version = "1", features = ["rt-multi-thread", "net", "sync", "time", "io-util", "fs", "macros"] }
tokio-util = { version = "0.7", features = ["rt", "compat"] }
tokio-socks = "0.5"
futures = "0.3"

# SSH / SFTP / Agent / Config 解析
russh = { version = "0.65", default-features = false, features = ["aws-lc-rs", "rsa"] }
russh-sftp = "3"
# 密钥类型使用 russh::keys 的同版本导出，避免与 russh 解析出的 ssh-key 冲突。
ssh2-config = "0.9"
aws-lc-rs = { version = "1.16", features = ["prebuilt-nasm"] }

# 终端仿真核心
alacritty_terminal = "0.26"

# 编辑器文本与轻量语法高亮（可直接提取 Winc 的 winc-core + winc-syntax 或 ropey + DFA）
ropey = { version = "1.6", default-features = false, features = ["simd", "cr_lines"] }
encoding_rs = "0.8"
chardetng = "0.1"
regex-automata = { version = "0.4", default-features = false, features = ["std", "dfa-search"] }
unicode-width = "0.2"
unicode-segmentation = "1"

# 本地数据库与加密保险箱
rusqlite = { version = "0.34", features = ["bundled"] }
chacha20poly1305 = "0.10"
argon2 = "0.5"
zeroize = { version = "1.8", features = ["derive"] }
rand = "0.9"

# 基础工具
serde = { version = "1", features = ["derive"] }
serde_json = "1"
anyhow = "1"
thiserror = "2"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
chrono = "0.4"
dirs = "6"
uuid = { version = "1", features = ["v4", "serde"] }

# Windows 原生 API（顶栏命中测试、DWM Cloak、NamedPipe Agent 探测、DPAPI）
[workspace.dependencies.windows-sys]
version = "0.59"
features = [
    "Win32_Foundation",
    "Win32_Graphics_Dwm",
    "Win32_Graphics_Gdi",
    "Win32_Security",
    "Win32_Security_Cryptography",
    "Win32_Storage_FileSystem",
    "Win32_System_Pipes",
    "Win32_UI_HiDpi",
    "Win32_UI_Input_KeyboardAndMouse",
    "Win32_UI_Shell",
    "Win32_UI_WindowsAndMessaging",
]

# Debug 构建优化第三方依赖，保证 cpui 软件合成与终端刷屏丝滑不卡顿
[profile.dev]
debug = "line-tables-only"

[profile.dev.package."*"]
opt-level = 2
debug = false

[profile.release]
opt-level = 2
lto = "fat"
codegen-units = 1
strip = true
panic = "abort"
```

---

## 3. 线程模型：CPUI 主线程 ↔ Tokio 后台连接池

`cpui` 是极简的**单主线程立即模式 UI**：主线程由 `winit` 事件循环驱动，仅当窗口有输入事件或后台调用 `cpui::Waker::wake()` 时才执行一次 `App::ui(&mut self, ui: &mut Ui)` 并重绘脏矩形，空闲时完全休眠（0% CPU）。

**核心交互闭环（零锁竞争、永不阻塞 UI 线程）**：

```text
┌─────────────────────────────────────────────────────────────────────────┐
│ 主线程 (Win32 / winit / cpui::App)                                      │
│                                                                         │
│  1. App::ui() 每帧开头非阻塞排空 `event_rx.try_recv()` 更新内存状态     │
│  2. 用户点击主机 / 按键输入 / 保存远程文件                              │
│     └──▶ 通过 `cmd_tx.send(BackendCmd::...)` 投递异步指令（微秒级返回） │
│  3. App::paint() 直接读 TerminalSnapshot / EditorBuffer 调 Frame 绘制   │
└───────────────────┬───────────────────────────────────────▲─────────────┘
                    │ mpsc::UnboundedSender                 │ cpui::Waker::wake()
                    ▼                                       │ + event_tx.send(AppEvent)
┌───────────────────────────────────────────────────────────┴─────────────┐
│ 后台全局多线程 Tokio Runtime (`shelly_ssh::runtime()`)                  │
│                                                                         │
│  - 连接管理器 `SessionPool`: 维护 HashMap<SessionId, Arc<SshSession>>   │
│  - 每个终端窗格一个 `bridge_task`: select! 读写 russh::Channel          │
│    └── 收到远端字节立即喂给后台 `alacritty_terminal::Term` 并在每批后   │
│        生成脏标记 + 合并唤醒 `waker.wake()`（避免刷屏时每字节唤醒 UI）   │
│  - 每个会话按需懒加载一个 `Arc<SftpSession>`:                           │
│    └── 处理列目录、上传下载流式进度、Remote IDE 打开/保存文件与冲突校验 │
└─────────────────────────────────────────────────────────────────────────┘
```

### 关键防卡顿设计：帧合并唤醒（Coalesced Wakeup）
当远端执行 `find /` 或 `docker logs -f` 疯狂刷屏时，Tokio 读通道每秒可能收到数万个数据包。不能每收到一个包就调一次 `waker.wake()`，而应采用 **`AtomicBool` 脏门栓**：
```rust
pub struct UiNotifier {
    waker: cpui::Waker,
    dirty: Arc<AtomicBool>,
}

impl UiNotifier {
    /// 后台任意任务状态更新后调用：若当前帧尚未请求重绘，才向 Win32 消息队列发一次 Wake
    pub fn notify(&self) {
        if !self.dirty.swap(true, Ordering::AcqRel) {
            self.waker.wake();
        }
    }
    /// 主线程在 App::ui() 入口处重置门栓
    pub fn begin_frame(&self) {
        self.dirty.store(false, Ordering::Release);
    }
}
```

---

## 4. 核心领域模型规范（`shelly-domain`）

在原型 [`sshData.ts`](../fronted-example/src/data/sshData.ts) 的基础上，补齐真实生产所需的认证、跳板机、代理与 `~/.ssh/config` 来源字段：

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostProfile {
    pub id: String,                        // UUID 或 "sshcfg:<alias>"
    pub alias: String,                     // 显示名称，如 "prod-tokyo"
    pub group: String,                     // 分组，如 "Production" / "Lab" / "SSH Config"
    pub hostname: String,                  // IP 或域名
    pub port: u16,                         // 默认 22
    pub username: String,                  // 默认 "root"
    pub auth: AuthConfig,                  // 认证方式与凭据引用
    pub route: RouteConfig,                // 直连 / ProxyJump 跳板链 / SOCKS5 代理
    pub default_cwd: Option<String>,       // 连接后初始 SFTP/IDE 目录（如 "/srv"）
    pub sftp_sudo: bool,                   // SFTP 是否启用 sudo sftp-server 提权
    pub source: HostSource,                // Vault 手建 | SshConfig 导入
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AuthConfig {
    /// 私钥认证（可指向本机文件路径如 ~/.ssh/id_ed25519，或存入加密 Vault 的私钥文本）
    PrivateKey {
        key_source: KeySource,             // FilePath(PathBuf) | VaultSecret { secret_id }
        passphrase_secret_id: Option<String>,
    },
    /// 系统 SSH Agent（Windows OpenSSH `\\.\pipe\openssh-ssh-agent` 或 Pageant）
    Agent {
        custom_pipe: Option<String>,
    },
    /// 密码认证（密码密文存储在 Vault secrets 表中，绝不明文落盘）
    Password {
        secret_id: Option<String>,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub enum RouteConfig {
    #[default]
    Direct,
    /// 引用另一个已保存的 HostProfile 作为跳板机（支持 A -> B -> C 递归拨号！）
    ProxyJump {
        jump_host_id: String,
    },
    /// 经由 SOCKS5 代理拨号（目标域名交由远端代理解析）
    Socks5 {
        host: String,
        port: u16,
        username: Option<String>,
        password_secret_id: Option<String>,
    },
}
```

---

## 5. SSH / SFTP / ProxyJump / Agent 后端实现要点（`shelly-ssh`）

直接复用 **`winssh-pro`** 与 **`oxideterm`** 验证过的实现方案：

### 5.1 单连接多路复用（Multiplexing）
每个打开的 `SessionTab` 对应一个后台 `SshSession`：
```rust
pub struct SshSession {
    pub handle: Arc<russh::client::Handle<SshClientHandler>>,
    pub sftp: tokio::sync::OnceCell<Arc<russh_sftp::client::SftpSession>>,
    pub rtt_ms: Arc<AtomicU32>,
}
```
- **开主终端 / 分屏第二终端**：在同一 `handle` 上调用 `handle.channel_open_session().await?` → `request_pty("xterm-256color", cols, rows, ...)` → `request_shell(true)`。分屏无需二次认证，毫秒级秒开。
- **开 SFTP（Classic 文件栏与 IDE 模式共用）**：首次访问 `sftp` 时初始化 `OnceCell`——开一条新 `session` channel，`request_subsystem(true, "sftp")`（或当主机开启 `sftp_sudo` 时走 `winssh-pro/crates/winssh-ssh/src/sftp.rs` 的 `sudo -S` 握手状态机），随后 `SftpSession::new(channel.into_stream()).await`。若通道因网络抖动断开，参考 `oxideterm-ide-fs` 的 `with_sftp_retry` 自动销毁旧 `OnceCell` 重建一次。
- **实时延迟测量 (`18ms` 胶囊标签)**：后台每 15 秒用 `Instant::now()` 计时发送一次轻量级 SSH keepalive / 空请求或 `echo`，更新 `rtt_ms` 供右上角与底部终端栏展示。

### 5.2 ProxyJump 多级跳板机实现（纯内存流串联，零临时端口）
`russh::client::connect_stream` 接收任意实现 `AsyncRead + AsyncWrite + Unpin + Send` 的流。因此实现 `ProxyJump` 只需不到 30 行递归异步代码：
1. 若主机 `C` 配置了 `ProxyJump(B)`，先递归获取或建立到跳板机 `B` 的已认证 `Arc<Handle>`；
2. 在 `B` 的 `handle` 上调用：
   ```rust
   let jump_channel = jump_handle
       .channel_open_direct_tcpip(&target.hostname, target.port as u32, "127.0.0.1", 0)
       .await?;
   let stream = jump_channel.into_stream();
   ```
3. 把 `stream` 直接传给 `russh::client::connect_stream(config, stream, handler)` 完成目标机 `C` 的握手与认证！全程端到端加密，支持任意层数嵌套（`Local -> SOCKS5 -> Bastion1 -> Bastion2 -> Target`）。

### 5.3 Windows SSH Agent 与 `~/.ssh/config` 无缝衔接
1. **Windows Agent 自动识别顺序**：
   - 先用 `oxideterm` 同款非阻塞 `WaitNamedPipeW` 检查环境变量 `SSH_AUTH_SOCK` 或默认 Windows OpenSSH 服务管道 `\\.\pipe\openssh-ssh-agent`；
   - 若可用，通过 `tokio::net::windows::named_pipe::ClientOptions::new().open(...)` 接入 `russh::keys::agent::client::AgentClient::connect(pipe)` 枚举公钥签名；
   - 若未开 OpenSSH Agent，回退探测 Windows Pageant 共享内存窗口（`russh` 生态内置 Pageant 支持，兼容 PuTTY / 1Password / KeePassXC）。
2. **`~/.ssh/config` 导入与同步**：
   - 启动或点击“导入 SSH Config”时，解析 `%USERPROFILE%\.ssh\config`（含 `Include` 子文件）；
   - 将每个非通配符 `Host` 转换为 `HostProfile`（自动映射 `HostName`、`Port`、`User`、`IdentityFile`、`ProxyJump` 关联关系）。
   - 对于首次连接的未知主机密钥（`check_server_key`），采用弹窗展示 SHA256 指纹（TOFU: Trust On First Use），用户确认后存入 SQLite `known_hosts` 表，指纹变更时标红强阻断告警。

---

## 6. SQLite 本地加密数据库表结构（`shelly-vault`）

单文件数据库位于 `%APPDATA%\Shelly\shelly.db`（或便携模式 `./data/shelly.db`）：

```sql
-- 1. 元信息与加密主密钥信封
CREATE TABLE IF NOT EXISTS vault_meta (
    key   TEXT PRIMARY KEY,
    value BLOB NOT NULL
);
-- 包含: schema_version, unlock_mode ('dpapi' | 'master_password'), wrapped_master_key, argon2_salt

-- 2. 主机配置表（明文索引元数据，不含敏感密码/私钥）
CREATE TABLE IF NOT EXISTS hosts (
    id            TEXT PRIMARY KEY,
    alias         TEXT NOT NULL,
    group_name    TEXT NOT NULL DEFAULT 'General',
    hostname      TEXT NOT NULL,
    port          INTEGER NOT NULL DEFAULT 22,
    username      TEXT NOT NULL DEFAULT 'root',
    auth_json     TEXT NOT NULL,   -- 序列化 AuthConfig（仅含 secret_id 引用）
    route_json    TEXT NOT NULL,   -- 序列化 RouteConfig
    default_cwd   TEXT,
    sftp_sudo     INTEGER NOT NULL DEFAULT 0,
    os_label      TEXT NOT NULL DEFAULT '',
    sort_order    INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
);

-- 3. 加密凭据表（AEAD ChaCha20-Poly1305: nonce(12B) || ciphertext || tag(16B)）
CREATE TABLE IF NOT EXISTS secrets (
    id            TEXT PRIMARY KEY,
    kind          TEXT NOT NULL,   -- 'password' | 'private_key' | 'passphrase' | 'proxy_password'
    nonce         BLOB NOT NULL,
    ciphertext    BLOB NOT NULL,
    created_at    INTEGER NOT NULL
);

-- 4. 已知主机公钥指纹表 (Known Hosts)
CREATE TABLE IF NOT EXISTS known_hosts (
    host_port     TEXT PRIMARY KEY, -- "10.24.8.14:22"
    key_type      TEXT NOT NULL,    -- "ssh-ed25519"
    public_key    TEXT NOT NULL,
    fingerprint   TEXT NOT NULL,
    trusted_at    INTEGER NOT NULL
);

-- 5. 快捷命令片段表 (Snippets)
CREATE TABLE IF NOT EXISTS snippets (
    id            TEXT PRIMARY KEY,
    label         TEXT NOT NULL,
    command       TEXT NOT NULL,
    sort_order    INTEGER NOT NULL DEFAULT 0
);

-- 6. 界面偏好与窗口几何记忆
CREATE TABLE IF NOT EXISTS preferences (
    key           TEXT PRIMARY KEY,
    value_json    TEXT NOT NULL
);
-- 包含: appearance ('paper'|'obsidian'), terminal_tone ('ink'|'paper'), compact (true),
--       terminal_font_size (13), cursor_style ('block'), locale ('zh-CN'), window_bounds, bottom_term_height
```
