//! SSH 连接池、SFTP 子系统与后台异步指令契约。
//!
//! M2 实施提示：直接将 `example/winssh-pro/crates/winssh-ssh/src/{connection.rs, bridge.rs, sftp.rs}`
//! 迁入本 crate，通过 [`BackendCommand`] 与 [`BackendEvent`] 对接主线程 `cpui::Waker`。

use shelly_domain::{HostProfile, RemoteFile};

/// UI 主线程发往后台 Tokio SSH 运行时的非阻塞指令。
#[derive(Debug, Clone)]
pub enum BackendCommand {
    ConnectHost {
        session_id: String,
        host: HostProfile,
        cols: u16,
        rows: u16,
    },
    OpenSplitShell {
        session_id: String,
        cols: u16,
        rows: u16,
    },
    SendBytes {
        session_id: String,
        secondary: bool,
        data: Vec<u8>,
    },
    ResizePty {
        session_id: String,
        secondary: bool,
        cols: u16,
        rows: u16,
    },
    ListRemoteDir {
        session_id: String,
        path: String,
    },
    ReadRemoteFile {
        session_id: String,
        path: String,
    },
    SaveRemoteFile {
        session_id: String,
        path: String,
        content: Vec<u8>,
    },
    DisconnectSession {
        session_id: String,
    },
}

/// 后台 Tokio 任务发回 UI 主线程并通过 `cpui::Waker::wake()` 驱动重绘的事件。
#[derive(Debug, Clone)]
pub enum BackendEvent {
    Connected {
        session_id: String,
        os_banner: String,
        latency_ms: u32,
    },
    TerminalOutput {
        session_id: String,
        secondary: bool,
        bytes: Vec<u8>,
    },
    RemoteDirListed {
        session_id: String,
        path: String,
        entries: Vec<RemoteFile>,
    },
    RemoteFileLoaded {
        session_id: String,
        path: String,
        content: String,
    },
    RemoteFileSaved {
        session_id: String,
        path: String,
    },
    Error {
        session_id: String,
        message: String,
    },
}
