//! 本地配置与主机档案存储层。
//!
//! - 便携模式优先：若 `shelly.exe` 同级目录存在 `data/` 文件夹，数据读写均落在 `./data/`；
//! - 常规模式：落在 `%APPDATA%\Shelly\`（macOS/Linux 落在 `~/.config/shelly/`）。
//! - M2 阶段在此 crate 内直接替换为 `rusqlite (bundled)` + Windows DPAPI / `chacha20poly1305` 即可，
//!   上层 `shelly-app` 调用接口保持不变。

use std::fs;
use std::path::PathBuf;

use shelly_domain::{
    HostProfile, SnippetItem, UserPreferences, initial_hosts, initial_snippets,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct VaultSnapshot {
    pub hosts: Vec<HostProfile>,
    pub snippets: Vec<SnippetItem>,
    pub preferences: UserPreferences,
}

impl Default for VaultSnapshot {
    fn default() -> Self {
        Self {
            hosts: initial_hosts(),
            snippets: initial_snippets(),
            preferences: UserPreferences::default(),
        }
    }
}

pub struct VaultStore {
    data_dir: PathBuf,
    ephemeral: bool,
}

impl VaultStore {
    pub fn open_default() -> Self {
        let data_dir = resolve_data_dir();
        let _ = fs::create_dir_all(&data_dir);
        Self {
            data_dir,
            ephemeral: false,
        }
    }

    /// 供离线单元测试使用的纯内存模式，不读写磁盘文件。
    pub fn new_ephemeral() -> Self {
        Self {
            data_dir: PathBuf::new(),
            ephemeral: true,
        }
    }

    pub fn data_dir(&self) -> &PathBuf {
        &self.data_dir
    }

    fn state_path(&self) -> PathBuf {
        self.data_dir.join("shelly-state.json")
    }

    pub fn load(&self) -> VaultSnapshot {
        if self.ephemeral {
            return VaultSnapshot::default();
        }
        let path = self.state_path();
        match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw).unwrap_or_default(),
            Err(_) => VaultSnapshot::default(),
        }
    }

    pub fn save(&self, snapshot: &VaultSnapshot) -> anyhow::Result<()> {
        if self.ephemeral {
            return Ok(());
        }
        let _ = fs::create_dir_all(&self.data_dir);
        let json = serde_json::to_string_pretty(snapshot)?;
        fs::write(self.state_path(), json)?;
        Ok(())
    }
}

fn resolve_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let portable = exe_dir.join("data");
        if portable.is_dir() {
            return portable;
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("Shelly");
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return PathBuf::from(home).join(".config").join("shelly");
    }
    PathBuf::from("data")
}
