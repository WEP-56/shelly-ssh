//! SQLite 配置与加密 Vault。磁盘和密钥派生工作只在专用线程执行。

mod crypto;
mod database;
pub mod ssh_config;
mod worker;

pub use worker::VaultStore;
pub use zeroize::Zeroizing;

use shelly_domain::{HostProfile, SnippetItem, UserPreferences, initial_hosts, initial_snippets};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VaultSnapshot {
    pub hosts: Vec<HostProfile>,
    pub snippets: Vec<SnippetItem>,
    pub preferences: UserPreferences,
}

impl Default for VaultSnapshot {
    fn default() -> Self {
        Self {
            hosts: Vec::new(),
            snippets: initial_snippets(),
            preferences: UserPreferences::default(),
        }
    }
}

impl VaultSnapshot {
    /// 仅供原型和离屏测试使用，生产环境从实际存储加载。
    pub fn demo() -> Self {
        Self {
            hosts: initial_hosts(),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnlockMode {
    Dpapi,
    Password,
    Uninitialized,
    Ephemeral,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultStatus {
    pub mode: UnlockMode,
    pub locked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretKind {
    Password,
    PrivateKey,
    Passphrase,
    ProxyPassword,
}

impl SecretKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Password => "password",
            Self::PrivateKey => "private_key",
            Self::Passphrase => "passphrase",
            Self::ProxyPassword => "proxy_password",
        }
    }
}

#[cfg(test)]
#[path = "tests/database.rs"]
mod database_tests;
