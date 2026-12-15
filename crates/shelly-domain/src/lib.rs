//! Shelly 核心领域数据结构（零 GUI 依赖，供 Vault、SSH、Terminal、Editor 与 App 共享）。

use serde::{Deserialize, Serialize};

mod connection;
mod remote;
pub use connection::{ConnectionOptions, CredentialRefs, HostKey, HostKeyStatus, HostSource};
pub use remote::{
    FileVersion, RemoteDocument, RemoteMetadata, format_size, remote_join, remote_parent,
    shell_quote,
};

/// SSH 认证方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    #[default]
    #[serde(alias = "ed25519_key")]
    PrivateKey,
    SshAgent,
    Password,
}

/// 路由拨号方式（直连 / ProxyJump 跳板机 / SOCKS5 代理）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum RouteConfig {
    #[default]
    Direct,
    ProxyJump {
        jump_host_id: String,
    },
    ProxyJumpChain {
        jump_host_ids: Vec<String>,
    },
    Socks5 {
        host: String,
        port: u16,
        #[serde(default)]
        username: Option<String>,
        #[serde(default)]
        password_secret_id: Option<String>,
    },
}

/// 主机在线状态摘要。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HostStatus {
    Connected,
    #[default]
    Online,
    Idle,
}

/// 单台远程主机的保存档案。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostProfile {
    pub id: String,
    pub alias: String,
    pub group: String,
    pub hostname: String,
    pub port: u16,
    pub username: String,
    pub auth_method: AuthMethod,
    #[serde(default)]
    pub key_path: Option<String>,
    #[serde(default)]
    pub credentials: CredentialRefs,
    #[serde(default)]
    pub options: ConnectionOptions,
    #[serde(default)]
    pub source: HostSource,
    #[serde(default)]
    pub route: RouteConfig,
    #[serde(default)]
    pub sftp_sudo: bool,
    /// Opt-in Linux/Python metadata checks. Pure SFTP remains the compatibility default.
    #[serde(default)]
    pub preserve_remote_metadata: bool,
    pub latency_ms: u32,
    pub os_label: String,
    pub status: HostStatus,
}

impl Default for HostProfile {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            alias: String::new(),
            group: "General".into(),
            hostname: String::new(),
            port: 22,
            username: String::new(),
            auth_method: AuthMethod::default(),
            key_path: None,
            credentials: CredentialRefs::default(),
            options: ConnectionOptions::default(),
            source: HostSource::default(),
            route: RouteConfig::Direct,
            sftp_sudo: false,
            preserve_remote_metadata: false,
            latency_ms: 0,
            os_label: String::new(),
            status: HostStatus::Idle,
        }
    }
}

/// 快捷命令片段。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetItem {
    pub id: String,
    pub label: String,
    pub command: String,
}

/// 远程文件节点类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemoteFileKind {
    Dir,
    File,
}

/// SFTP / Remote IDE 目录树节点。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFile {
    pub id: String,
    pub name: String,
    pub kind: RemoteFileKind,
    pub size: Option<String>,
    pub modified: String,
    pub permissions: String,
    pub content: Option<String>,
    #[serde(default)]
    pub children: Vec<RemoteFile>,
}

impl RemoteFile {
    pub fn is_dir(&self) -> bool {
        self.kind == RemoteFileKind::Dir
    }
}

/// Which UI color scheme is active. The selected theme palettes are stored separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceSetting {
    #[default]
    System,
    Light,
    Dark,
}

/// Built-in appearance themes. Paper and Obsidian retain their original serialized IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    #[default]
    Paper,
    Obsidian,
    WincDay,
    WincPaper,
    Sky,
    PlainPaper,
    Vermilion,
    Mist,
    SnowVeil,
    LinenVeil,
    WincNight,
    WincSlate,
    Ink,
    Ember,
    Midnight,
    Dusk,
    NightVeil,
    UmberVeil,
}

impl AppearanceMode {
    pub const fn is_dark(self) -> bool {
        matches!(
            self,
            Self::Obsidian
                | Self::WincNight
                | Self::WincSlate
                | Self::Ink
                | Self::Ember
                | Self::Midnight
                | Self::Dusk
                | Self::NightVeil
                | Self::UmberVeil
        )
    }

    pub const fn all() -> &'static [Self] {
        &[
            Self::WincDay,
            Self::WincPaper,
            Self::Sky,
            Self::PlainPaper,
            Self::Vermilion,
            Self::Mist,
            Self::SnowVeil,
            Self::LinenVeil,
            Self::Paper,
            Self::WincNight,
            Self::WincSlate,
            Self::Obsidian,
            Self::Ink,
            Self::Ember,
            Self::Midnight,
            Self::Dusk,
            Self::NightVeil,
            Self::UmberVeil,
        ]
    }
}

/// Paper 外观下的终端表面色调（墨黑高对比 vs 纸白同色系）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TerminalTone {
    #[default]
    Ink,
    Paper,
}

/// 终端与编辑器光标形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
}

/// 界面显示语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AppLanguage {
    #[default]
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en-US")]
    EnUs,
}

impl AppLanguage {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }
}

/// 用户界面与终端偏好设置。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserPreferences {
    #[serde(default)]
    pub close_to_tray: bool,
    #[serde(default)]
    pub window: WindowGeometry,
    #[serde(default)]
    pub appearance_setting: AppearanceSetting,
    #[serde(default = "default_light_theme")]
    pub light_theme: AppearanceMode,
    #[serde(default = "default_dark_theme")]
    pub dark_theme: AppearanceMode,
    /// Read only to migrate pre-split settings; never written back to disk.
    #[serde(default, rename = "appearance", skip_serializing)]
    legacy_appearance: Option<AppearanceMode>,
    pub terminal_tone: TerminalTone,
    pub compact: bool,
    pub terminal_font_size: u32,
    #[serde(default)]
    pub history_enabled: bool,
    #[serde(default = "default_history_rows")]
    pub history_rows: u8,
    pub cursor_style: CursorStyle,
    pub language: AppLanguage,
    pub sidebar_open: bool,
    pub sftp_open: bool,
    pub bottom_terminal_height: f32,
    #[serde(default = "default_host_sidebar_width")]
    pub host_sidebar_width: f32,
    #[serde(default = "default_classic_sftp_width")]
    pub classic_sftp_width: f32,
    #[serde(default = "default_ide_explorer_width")]
    pub ide_explorer_width: f32,
    #[serde(default = "default_terminal_split_width")]
    pub terminal_split_width: f32,
    #[serde(default)]
    pub auto_check_updates: bool,
}

impl UserPreferences {
    /// Preserve the old single-theme preference when loading settings saved before
    /// the light/dark palettes and appearance mode became independent.
    pub fn migrate_legacy_appearance(&mut self) {
        let Some(theme) = self.legacy_appearance.take() else {
            return;
        };
        if theme.is_dark() {
            self.appearance_setting = AppearanceSetting::Dark;
            self.dark_theme = theme;
        } else {
            self.appearance_setting = AppearanceSetting::Light;
            self.light_theme = theme;
        }
    }

    pub const fn theme_for(&self, dark: bool) -> AppearanceMode {
        if dark {
            self.dark_theme
        } else {
            self.light_theme
        }
    }
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            close_to_tray: false,
            window: WindowGeometry::default(),
            appearance_setting: AppearanceSetting::System,
            light_theme: default_light_theme(),
            dark_theme: default_dark_theme(),
            legacy_appearance: None,
            terminal_tone: TerminalTone::Ink,
            compact: true,
            terminal_font_size: 13,
            history_enabled: false,
            history_rows: default_history_rows(),
            cursor_style: CursorStyle::Block,
            language: AppLanguage::ZhCn,
            sidebar_open: true,
            sftp_open: false,
            bottom_terminal_height: 190.0,
            host_sidebar_width: default_host_sidebar_width(),
            classic_sftp_width: default_classic_sftp_width(),
            ide_explorer_width: default_ide_explorer_width(),
            terminal_split_width: default_terminal_split_width(),
            auto_check_updates: false,
        }
    }
}

const fn default_history_rows() -> u8 {
    4
}

const fn default_light_theme() -> AppearanceMode {
    AppearanceMode::Paper
}

const fn default_dark_theme() -> AppearanceMode {
    AppearanceMode::Obsidian
}

const fn default_host_sidebar_width() -> f32 {
    192.0
}

const fn default_classic_sftp_width() -> f32 {
    228.0
}

const fn default_ide_explorer_width() -> f32 {
    220.0
}

const fn default_terminal_split_width() -> f32 {
    360.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowGeometry {
    pub width: u32,
    pub height: u32,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximized: bool,
}
impl Default for WindowGeometry {
    fn default() -> Self {
        Self {
            width: 980,
            height: 640,
            x: None,
            y: None,
            maximized: false,
        }
    }
}

/// 根据文件名推断语法语言标识。
pub fn infer_language(filename: &str) -> &'static str {
    let lower = filename.to_ascii_lowercase();
    if lower.ends_with(".rs") {
        "Rust"
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        "YAML"
    } else if lower.ends_with(".sh") || lower.ends_with(".bash") || lower.ends_with(".zsh") {
        "Shell"
    } else if lower.ends_with(".conf") || lower.ends_with(".ini") || lower == "config" {
        "Config"
    } else if lower.ends_with(".toml") {
        "TOML"
    } else if lower.ends_with(".json") {
        "JSON"
    } else if lower.starts_with(".env") || lower.ends_with(".env") {
        "Env"
    } else if lower.ends_with(".md") {
        "Markdown"
    } else {
        "Plain Text"
    }
}

/// 在文件树中递归查找指定 `target_id` 的文件及其完整远端路径。
pub fn find_remote_file<'a>(
    files: &'a [RemoteFile],
    target_id: &str,
    parent_path: &str,
) -> Option<(&'a RemoteFile, String)> {
    for item in files {
        let current_path = if parent_path.is_empty() {
            format!("/{}", item.name)
        } else {
            format!("{parent_path}/{}", item.name)
        };
        if item.id == target_id {
            return Some((item, current_path));
        }
        if !item.children.is_empty()
            && let Some(found) = find_remote_file(&item.children, target_id, &current_path)
        {
            return Some(found);
        }
    }
    None
}

/// 默认预置主机列表（对齐前端原型 `sshData.ts`）。
pub fn initial_hosts() -> Vec<HostProfile> {
    vec![
        HostProfile {
            id: "h-tokyo".into(),
            alias: "prod-tokyo".into(),
            group: "Production".into(),
            hostname: "10.24.8.14".into(),
            port: 22,
            username: "deploy".into(),
            auth_method: AuthMethod::PrivateKey,
            key_path: Some("~/.ssh/id_ed25519".into()),
            route: RouteConfig::Direct,
            sftp_sudo: false,
            latency_ms: 18,
            os_label: "Debian 12.6".into(),
            status: HostStatus::Connected,
            ..HostProfile::default()
        },
        HostProfile {
            id: "h-edge".into(),
            alias: "api-edge".into(),
            group: "Production".into(),
            hostname: "10.24.8.32".into(),
            port: 22,
            username: "root".into(),
            auth_method: AuthMethod::PrivateKey,
            key_path: Some("~/.ssh/id_ed25519".into()),
            route: RouteConfig::Direct,
            sftp_sudo: false,
            latency_ms: 24,
            os_label: "Ubuntu 24.04".into(),
            status: HostStatus::Online,
            ..HostProfile::default()
        },
        HostProfile {
            id: "h-db".into(),
            alias: "db-replica".into(),
            group: "Production".into(),
            hostname: "10.24.12.9".into(),
            port: 2222,
            username: "pgadmin".into(),
            auth_method: AuthMethod::SshAgent,
            key_path: None,
            route: RouteConfig::ProxyJump {
                jump_host_id: "h-tokyo".into(),
            },
            sftp_sudo: false,
            latency_ms: 31,
            os_label: "Debian 12.6".into(),
            status: HostStatus::Online,
            ..HostProfile::default()
        },
        HostProfile {
            id: "h-mac".into(),
            alias: "mac-mini".into(),
            group: "Lab".into(),
            hostname: "192.168.1.40".into(),
            port: 22,
            username: "yuki".into(),
            auth_method: AuthMethod::PrivateKey,
            key_path: Some("~/.ssh/id_ed25519".into()),
            route: RouteConfig::Direct,
            sftp_sudo: false,
            latency_ms: 4,
            os_label: "macOS 15.2".into(),
            status: HostStatus::Online,
            ..HostProfile::default()
        },
        HostProfile {
            id: "h-eu".into(),
            alias: "staging-eu".into(),
            group: "Lab".into(),
            hostname: "172.16.4.88".into(),
            port: 22,
            username: "ops".into(),
            auth_method: AuthMethod::Password,
            key_path: None,
            route: RouteConfig::Direct,
            sftp_sudo: false,
            latency_ms: 112,
            os_label: "Alpine 3.20".into(),
            status: HostStatus::Idle,
            ..HostProfile::default()
        },
    ]
}

/// 默认命令片段库。
pub fn initial_snippets() -> Vec<SnippetItem> {
    vec![
        SnippetItem {
            id: "s-1".into(),
            label: "Disk usage".into(),
            command: "df -h".into(),
        },
        SnippetItem {
            id: "s-2".into(),
            label: "Containers".into(),
            command: "docker ps".into(),
        },
        SnippetItem {
            id: "s-3".into(),
            label: "Load & uptime".into(),
            command: "uptime".into(),
        },
        SnippetItem {
            id: "s-4".into(),
            label: "Nginx errors".into(),
            command: "cat error.log".into(),
        },
        SnippetItem {
            id: "s-5".into(),
            label: "Listening ports".into(),
            command: "ss -tlnp".into(),
        },
    ]
}

/// 演示用远端文件系统快照（M3 接入真实 `russh-sftp` 后直接替换数据源）。
pub fn demo_host_files(host_id: &str) -> Vec<RemoteFile> {
    if host_id == "h-mac" {
        return vec![
            RemoteFile {
                id: "m-proj".into(),
                name: "Projects".into(),
                kind: RemoteFileKind::Dir,
                size: None,
                modified: "Today".into(),
                permissions: "drwxr-xr-x".into(),
                content: None,
                children: vec![
                    RemoteFile {
                        id: "m-cargo".into(),
                        name: "Cargo.toml".into(),
                        kind: RemoteFileKind::File,
                        size: Some("620 B".into()),
                        modified: "Today".into(),
                        permissions: "-rw-r--r--".into(),
                        content: Some(
                            "[package]\nname = \"shelly\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\ncpui = \"0.1.1\"\n".into(),
                        ),
                        children: vec![],
                    },
                    RemoteFile {
                        id: "m-main".into(),
                        name: "main.rs".into(),
                        kind: RemoteFileKind::File,
                        size: Some("2.8 KB".into()),
                        modified: "Today".into(),
                        permissions: "-rw-r--r--".into(),
                        content: Some(
                            "fn main() -> Result<(), cpui::Error> {\n    cpui::run(Options::default(), ShellyApp::new())\n}\n".into(),
                        ),
                        children: vec![],
                    },
                ],
            },
            RemoteFile {
                id: "m-ssh".into(),
                name: ".ssh".into(),
                kind: RemoteFileKind::Dir,
                size: None,
                modified: "Feb 04".into(),
                permissions: "drwx------".into(),
                content: None,
                children: vec![RemoteFile {
                    id: "m-cfg".into(),
                    name: "config".into(),
                    kind: RemoteFileKind::File,
                    size: Some("510 B".into()),
                    modified: "Feb 04".into(),
                    permissions: "-rw-------".into(),
                    content: Some(
                        "Host prod-tokyo\n  HostName 10.24.8.14\n  User deploy\n  IdentityFile ~/.ssh/id_ed25519\n".into(),
                    ),
                    children: vec![],
                }],
            },
        ];
    }

    vec![
        RemoteFile {
            id: "f-srv".into(),
            name: "srv".into(),
            kind: RemoteFileKind::Dir,
            size: None,
            modified: "Today".into(),
            permissions: "drwxr-xr-x".into(),
            content: None,
            children: vec![
                RemoteFile {
                    id: "f-compose".into(),
                    name: "compose.yaml".into(),
                    kind: RemoteFileKind::File,
                    size: Some("1.4 KB".into()),
                    modified: "14:20".into(),
                    permissions: "-rw-r--r--".into(),
                    content: Some(
                        "version: \"3.9\"\n\nservices:\n  gateway:\n    image: ghcr.io/shelly/edge:2.4.1\n    container_name: tokyo-edge-ingress\n    ports:\n      - \"80:80\"\n      - \"443:8443\"\n    environment:\n      - REGION=ap-northeast-1\n      - CPUI_RENDER_THREADS=4\n      - LOG_FORMAT=json\n    volumes:\n      - /etc/nginx/certs:/etc/ssl/certs:ro\n      - /var/log/shelly:/var/log/gateway\n    restart: unless-stopped\n\n  redis:\n    image: redis:7.2-alpine\n    command: [\"redis-server\", \"--appendonly\", \"yes\"]\n    restart: unless-stopped\n".into(),
                    ),
                    children: vec![],
                },
                RemoteFile {
                    id: "f-deploy".into(),
                    name: "deploy.sh".into(),
                    kind: RemoteFileKind::File,
                    size: Some("890 B".into()),
                    modified: "Today".into(),
                    permissions: "-rwxr-xr-x".into(),
                    content: Some(
                        "#!/usr/bin/env bash\nset -euo pipefail\n\necho \"=== [Shelly Remote Deploy] Tokyo Cluster ===\"\necho \"Pulling latest edge containers...\"\ndocker compose pull gateway\n\necho \"Running health checks...\"\ncurl -fsS http://127.0.0.1:8080/health || exit 1\n\necho \"Zero-downtime rolling reload...\"\ndocker compose up -d --no-deps --build gateway\necho \"Deploy completed successfully at $(date -u)\"\n".into(),
                    ),
                    children: vec![],
                },
                RemoteFile {
                    id: "f-env".into(),
                    name: ".env.prod".into(),
                    kind: RemoteFileKind::File,
                    size: Some("412 B".into()),
                    modified: "Yesterday".into(),
                    permissions: "-rw-------".into(),
                    content: Some(
                        "NODE_ENV=production\nREGION=ap-northeast-1\nINSTANCE_ID=i-09f48ac1\nPORT=8443\nLOG_LEVEL=warn\nMETRICS_PORT=9090\nDATABASE_URL=postgres://pgadmin@10.24.12.9:2222/shelly_prod\n".into(),
                    ),
                    children: vec![],
                },
                RemoteFile {
                    id: "f-bin".into(),
                    name: "shelly-agent".into(),
                    kind: RemoteFileKind::File,
                    size: Some("4.2 MB".into()),
                    modified: "Feb 18".into(),
                    permissions: "-rwxr-xr-x".into(),
                    content: Some("<ELF 64-bit LSB executable, x86-64, dynamically linked>".into()),
                    children: vec![],
                },
            ],
        },
        RemoteFile {
            id: "f-etc".into(),
            name: "etc".into(),
            kind: RemoteFileKind::Dir,
            size: None,
            modified: "Feb 12".into(),
            permissions: "drwxr-xr-x".into(),
            content: None,
            children: vec![RemoteFile {
                id: "f-nginx".into(),
                name: "nginx.conf".into(),
                kind: RemoteFileKind::File,
                size: Some("2.1 KB".into()),
                modified: "Feb 12".into(),
                permissions: "-rw-r--r--".into(),
                content: Some(
                    "worker_processes auto;\nevents {\n    worker_connections 2048;\n}\nhttp {\n    keepalive_timeout 65;\n    server_tokens off;\n}\n".into(),
                ),
                children: vec![],
            }],
        },
        RemoteFile {
            id: "f-log".into(),
            name: "var/log".into(),
            kind: RemoteFileKind::Dir,
            size: None,
            modified: "09:42".into(),
            permissions: "drwxr-x---".into(),
            content: None,
            children: vec![RemoteFile {
                id: "f-err".into(),
                name: "error.log".into(),
                kind: RemoteFileKind::File,
                size: Some("18 KB".into()),
                modified: "09:42".into(),
                permissions: "-rw-r-----".into(),
                content: Some(
                    "2026/11/30 09:41:02 [notice] 1402#0: signal process started\n2026/11/30 09:42:18 [info] tls handshake completed 1.8ms\n".into(),
                ),
                children: vec![],
            }],
        },
        RemoteFile {
            id: "f-readme".into(),
            name: "README.txt".into(),
            kind: RemoteFileKind::File,
            size: Some("340 B".into()),
            modified: "Jan 29".into(),
            permissions: "-rw-r--r--".into(),
            content: Some(
                "Primary Tokyo ingress node.\nManaged via Shelly SSH + Ed25519 hardware key.\n".into(),
            ),
            children: vec![],
        },
    ]
}

#[cfg(test)]
mod appearance_tests {
    use super::AppearanceMode;

    #[test]
    fn legacy_theme_ids_stay_stable_and_the_catalog_is_groupable() {
        assert_eq!(
            serde_json::from_str::<AppearanceMode>("\"paper\"").unwrap(),
            AppearanceMode::Paper
        );
        assert_eq!(
            serde_json::from_str::<AppearanceMode>("\"obsidian\"").unwrap(),
            AppearanceMode::Obsidian
        );
        assert_eq!(
            serde_json::to_string(&AppearanceMode::Paper).unwrap(),
            "\"paper\""
        );
        assert_eq!(
            serde_json::to_string(&AppearanceMode::Obsidian).unwrap(),
            "\"obsidian\""
        );
        assert_eq!(
            AppearanceMode::all()
                .iter()
                .filter(|theme| !theme.is_dark())
                .count(),
            9
        );
        assert_eq!(
            AppearanceMode::all()
                .iter()
                .filter(|theme| theme.is_dark())
                .count(),
            9
        );
    }
}

#[cfg(test)]
mod layout_preference_tests {
    use super::{AppearanceMode, AppearanceSetting, UserPreferences};

    #[test]
    fn history_preferences_migrate_and_round_trip() {
        let mut value = serde_json::to_value(UserPreferences::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("history_enabled");
        object.remove("history_rows");
        let mut prefs: UserPreferences = serde_json::from_value(value).unwrap();
        assert!(!prefs.history_enabled);
        assert_eq!(prefs.history_rows, 4);
        prefs.history_enabled = true;
        prefs.history_rows = 7;
        assert_eq!(
            serde_json::from_value::<UserPreferences>(serde_json::to_value(&prefs).unwrap())
                .unwrap(),
            prefs
        );
    }

    #[test]
    fn split_appearance_preferences_keep_system_mode_and_independent_palettes() {
        let mut preferences = UserPreferences::default();
        preferences.light_theme = AppearanceMode::Sky;
        preferences.dark_theme = AppearanceMode::Ember;
        let json = serde_json::to_string(&preferences).unwrap();
        let decoded: UserPreferences = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.appearance_setting, AppearanceSetting::System);
        assert_eq!(decoded.light_theme, AppearanceMode::Sky);
        assert_eq!(decoded.dark_theme, AppearanceMode::Ember);
        assert_eq!(decoded.theme_for(false), AppearanceMode::Sky);
        assert_eq!(decoded.theme_for(true), AppearanceMode::Ember);
    }

    #[test]
    fn legacy_single_theme_migrates_to_its_matching_fixed_scheme() {
        let mut value = serde_json::to_value(UserPreferences::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        object.remove("appearance_setting");
        object.remove("light_theme");
        object.remove("dark_theme");
        object.insert("appearance".into(), serde_json::json!("ember"));
        let mut preferences: UserPreferences = serde_json::from_value(value).unwrap();
        preferences.migrate_legacy_appearance();
        assert_eq!(preferences.appearance_setting, AppearanceSetting::Dark);
        assert_eq!(preferences.dark_theme, AppearanceMode::Ember);
        assert_eq!(preferences.light_theme, AppearanceMode::Paper);
        let saved = serde_json::to_value(preferences).unwrap();
        assert!(saved.get("appearance").is_none());
    }

    #[test]
    fn missing_layout_widths_keep_legacy_preferences_loadable() {
        let mut value = serde_json::to_value(UserPreferences::default()).unwrap();
        let object = value.as_object_mut().unwrap();
        for field in [
            "host_sidebar_width",
            "classic_sftp_width",
            "ide_explorer_width",
            "terminal_split_width",
            "auto_check_updates",
        ] {
            object.remove(field);
        }

        let preferences: UserPreferences = serde_json::from_value(value).unwrap();
        assert_eq!(preferences.host_sidebar_width, 192.0);
        assert_eq!(preferences.classic_sftp_width, 228.0);
        assert_eq!(preferences.ide_explorer_width, 220.0);
        assert_eq!(preferences.terminal_split_width, 360.0);
        assert!(!preferences.auto_check_updates);
    }
}

pub mod command_history;
