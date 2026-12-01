//! 持久化连接选项只包含凭据引用；密码和私钥正文由 Vault 保管。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CredentialRefs {
    pub password: Option<String>,
    pub private_key: Option<String>,
    pub passphrase: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectionOptions {
    /// OpenSSH IdentityFile 可以重复；key_path 为首选，其余依次尝试。
    pub additional_key_paths: Vec<String>,
    pub agent_socket: Option<String>,
    pub identities_only: bool,
    pub connect_timeout_secs: u64,
    pub keepalive_interval_secs: u64,
    pub keepalive_max: usize,
    pub default_cwd: Option<String>,
}

impl Default for ConnectionOptions {
    fn default() -> Self {
        Self {
            additional_key_paths: Vec::new(),
            agent_socket: None,
            identities_only: false,
            connect_timeout_secs: 30,
            keepalive_interval_secs: 30,
            keepalive_max: 3,
            default_cwd: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostSource {
    #[default]
    Manual,
    SshConfig {
        path: String,
        alias: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostKey {
    pub hostname: String,
    pub port: u16,
    pub algorithm: String,
    /// SSH 公钥的 OpenSSH base64 表示，不包含主机名或注释。
    pub public_key: String,
    pub fingerprint: String,
}

impl HostKey {
    pub fn endpoint(&self) -> String {
        format!(
            "[{}]:{}",
            self.hostname.trim_matches(['[', ']']).to_ascii_lowercase(),
            self.port
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostKeyStatus {
    Trusted,
    Unknown,
    Changed { previous: HostKey },
}
