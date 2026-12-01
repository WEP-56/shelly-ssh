//! Remote file identities are POSIX paths, never paths on the Windows client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileVersion {
    pub hash: [u8; 32],
    pub size: u64,
    pub mtime: Option<u32>,
    pub permissions: Option<u32>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct RemoteDocument {
    pub path: String,
    pub resolved_path: String,
    pub bytes: Vec<u8>,
    pub version: FileVersion,
    pub metadata: Option<RemoteMetadata>,
}

/// Digests of a Linux file's identity and accessible metadata; no xattr values
/// are sent to the client. The fingerprint also includes content and ctime.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoteMetadata {
    pub fingerprint: String,
    pub attributes: String,
    pub hard_links: u64,
}

/// Quote a single POSIX shell argument, including apostrophes and newlines.
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

pub fn remote_join(parent: &str, name: &str) -> String {
    format!("{}/{}", parent.trim_end_matches('/'), name)
}

pub fn remote_parent(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit_once('/')
        .map(|(p, _)| if p.is_empty() { "/" } else { p })
        .unwrap_or(".")
}

pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GiB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}
