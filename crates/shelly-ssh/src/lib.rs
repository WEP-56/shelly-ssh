//! SSH 连接、认证、PTY 通道桥与后台运行时。shelly-app::backend 负责 UI 命令与事件路由。

pub mod bridge;
pub mod connection;
pub mod interaction;
pub mod sftp;
mod transport;

pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("shelly-ssh")
            .enable_all()
            .build()
            .expect("Tokio runtime")
    })
}

#[cfg(test)]
#[path = "tests/connection.rs"]
mod connection_tests;

#[cfg(test)]
#[path = "tests/live_linux.rs"]
mod live_linux_tests;
