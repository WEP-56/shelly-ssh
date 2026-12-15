//! SQLite 只由 Vault 工作线程访问。所有迁移与配置更新均以事务提交。

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use shelly_domain::{HostKey, HostKeyStatus, HostStatus};
use zeroize::Zeroizing;

use crate::{
    SecretKind, UnlockMode, VaultSnapshot,
    crypto::{self, MasterKey},
};

const SCHEMA_VERSION: i64 = 1;
const WRAP_AAD: &[u8] = b"Shelly/vault/master-key/v1";

pub(crate) struct Database {
    pub(crate) conn: Connection,
    key: Option<MasterKey>,
    mode: UnlockMode,
}

impl Database {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).context("无法创建 Shelly 数据目录")?;
        let conn = Connection::open(dir.join("shelly.db")).context("无法打开 Shelly 数据库")?;
        let mut db = Self::initialize(conn)?;
        db.migrate_json(&dir.join("shelly-state.json"))?;
        db.prepare_key()?;
        Ok(db)
    }

    pub fn memory() -> Result<Self> {
        let mut db = Self::initialize(Connection::open_in_memory()?)?;
        db.key = Some(crypto::random_key()?);
        db.mode = UnlockMode::Ephemeral;
        Ok(db)
    }

    fn initialize(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(Duration::from_secs(5))?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;",
        )?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        ensure!(
            version <= SCHEMA_VERSION,
            "Vault 来自较新版本，不能降级打开"
        );
        if version == 0 {
            tx.execute_batch("
                CREATE TABLE vault_meta (key TEXT PRIMARY KEY, value BLOB NOT NULL);
                CREATE TABLE hosts (id TEXT PRIMARY KEY, sort_order INTEGER NOT NULL, profile_json TEXT NOT NULL);
                CREATE TABLE snippets (id TEXT PRIMARY KEY, sort_order INTEGER NOT NULL, item_json TEXT NOT NULL);
                CREATE TABLE preferences (key TEXT PRIMARY KEY, value_json TEXT NOT NULL);
                CREATE TABLE secrets (id TEXT PRIMARY KEY, kind TEXT NOT NULL, encrypted BLOB NOT NULL);
                CREATE TABLE known_hosts (endpoint TEXT NOT NULL, algorithm TEXT NOT NULL, key_json TEXT NOT NULL,
                    PRIMARY KEY (endpoint, algorithm));
                PRAGMA user_version=1;")?;
        }
        tx.commit()?;
        Ok(Self {
            conn,
            key: None,
            mode: UnlockMode::Uninitialized,
        })
    }

    fn meta(&self, key: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM vault_meta WHERE key=?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    fn prepare_key(&mut self) -> Result<()> {
        match self.meta("unlock_mode")?.as_deref() {
            Some(b"dpapi") => {
                self.mode = UnlockMode::Dpapi;
                let blob = self.meta("wrapped_key")?.context("Vault 缺少主密钥信封")?;
                self.key = Some(crypto::key_from_bytes(&crypto::dpapi(&blob, false)?)?);
            }
            Some(b"password") => self.mode = UnlockMode::Password,
            Some(_) => bail!("不支持的 Vault 解锁方式"),
            None => {
                #[cfg(windows)]
                {
                    let key = crypto::random_key()?;
                    let wrapped = crypto::dpapi(key.as_ref(), true)?;
                    let tx = self
                        .conn
                        .transaction_with_behavior(TransactionBehavior::Immediate)?;
                    let exists: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM vault_meta WHERE key='unlock_mode')",
                        [],
                        |row| row.get(0),
                    )?;
                    if !exists {
                        for (name, value) in [
                            ("unlock_mode", b"dpapi".as_slice()),
                            ("wrapped_key", wrapped.as_slice()),
                            ("salt", &[]),
                        ] {
                            tx.execute(
                                "INSERT INTO vault_meta VALUES (?1,?2)",
                                params![name, value],
                            )?;
                        }
                    }
                    tx.commit()?;
                    if exists {
                        return self.prepare_key();
                    }
                    self.mode = UnlockMode::Dpapi;
                    self.key = Some(key);
                }
            }
        }
        Ok(())
    }

    pub fn mode(&self) -> UnlockMode {
        self.mode
    }
    pub fn is_locked(&self) -> bool {
        self.key.is_none()
    }
    pub fn lock(&mut self) {
        self.key = None;
    }

    pub fn unlock(&mut self, password: &str) -> Result<()> {
        match self.mode {
            UnlockMode::Password => {
                let salt = self.meta("salt")?.context("Vault 缺少主密码盐")?;
                let wrapped = self.meta("wrapped_key")?.context("Vault 缺少主密钥信封")?;
                let kek = crypto::derive_key(password, &salt)?;
                self.key = Some(crypto::key_from_bytes(&crypto::decrypt(
                    &kek, &wrapped, WRAP_AAD,
                )?)?);
            }
            UnlockMode::Dpapi => {
                let wrapped = self.meta("wrapped_key")?.context("Vault 缺少主密钥信封")?;
                self.key = Some(crypto::key_from_bytes(&crypto::dpapi(&wrapped, false)?)?);
            }
            UnlockMode::Uninitialized => self.set_password(password)?,
            UnlockMode::Ephemeral => ensure!(!self.is_locked(), "临时 Vault 已锁定"),
        }
        Ok(())
    }

    pub fn set_password(&mut self, password: &str) -> Result<()> {
        let key = match self.key.as_ref() {
            Some(key) => Zeroizing::new(**key),
            None if self.mode == UnlockMode::Uninitialized => crypto::random_key()?,
            None => bail!("请先解锁 Vault"),
        };
        let salt = crypto::random_salt()?;
        let kek = crypto::derive_key(password, &salt)?;
        let wrapped = crypto::encrypt(&kek, key.as_ref(), WRAP_AAD)?;
        self.write_envelope(UnlockMode::Password, &wrapped, &salt)?;
        self.key = Some(key);
        Ok(())
    }

    pub fn use_dpapi(&mut self) -> Result<()> {
        let key = self.key.as_ref().context("请先解锁 Vault")?;
        let wrapped = crypto::dpapi(key.as_ref(), true)?;
        self.write_envelope(UnlockMode::Dpapi, &wrapped, &[])
    }

    fn write_envelope(&mut self, mode: UnlockMode, wrapped: &[u8], salt: &[u8]) -> Result<()> {
        let label: &[u8] = match mode {
            UnlockMode::Dpapi => b"dpapi",
            _ => b"password",
        };
        let tx = self.conn.transaction()?;
        for (name, value) in [
            ("unlock_mode", label),
            ("wrapped_key", wrapped),
            ("salt", salt),
        ] {
            tx.execute(
                "INSERT OR REPLACE INTO vault_meta (key,value) VALUES (?1,?2)",
                params![name, value],
            )?;
        }
        tx.commit()?;
        self.mode = mode;
        Ok(())
    }

    pub fn load(&self) -> Result<VaultSnapshot> {
        let mut snapshot = VaultSnapshot::default();
        let mut hosts = self
            .conn
            .prepare("SELECT profile_json FROM hosts ORDER BY sort_order")?;
        for json in hosts.query_map([], |row| row.get::<_, String>(0))? {
            let mut host: shelly_domain::HostProfile =
                serde_json::from_str(&json?).context("主机配置损坏")?;
            host.status = HostStatus::Idle;
            host.latency_ms = 0;
            snapshot.hosts.push(host);
        }
        let mut snippets = self
            .conn
            .prepare("SELECT item_json FROM snippets ORDER BY sort_order")?;
        let raw = snippets
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        if self.meta("snapshot_saved")?.is_some() {
            snapshot.snippets = raw
                .iter()
                .map(|raw| serde_json::from_str(raw))
                .collect::<Result<_, _>>()?;
        }
        if let Some(json) = self
            .conn
            .query_row(
                "SELECT value_json FROM preferences WHERE key='ui'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            snapshot.preferences = serde_json::from_str(&json).context("偏好设置损坏")?;
            snapshot.preferences.migrate_legacy_appearance();
        }
        Ok(snapshot)
    }

    pub fn save(&mut self, snapshot: &VaultSnapshot) -> Result<()> {
        self.save_inner(snapshot, false)
    }

    fn save_inner(&mut self, snapshot: &VaultSnapshot, migrated: bool) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM hosts", [])?;
        for (index, host) in snapshot.hosts.iter().enumerate() {
            tx.execute(
                "INSERT INTO hosts VALUES (?1,?2,?3)",
                params![host.id, index as i64, serde_json::to_string(host)?],
            )?;
        }
        tx.execute("DELETE FROM snippets", [])?;
        for (index, item) in snapshot.snippets.iter().enumerate() {
            tx.execute(
                "INSERT INTO snippets VALUES (?1,?2,?3)",
                params![item.id, index as i64, serde_json::to_string(item)?],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO preferences VALUES ('ui',?1)",
            [serde_json::to_string(&snapshot.preferences)?],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO vault_meta VALUES ('snapshot_saved',X'01')",
            [],
        )?;
        if migrated {
            tx.execute("INSERT INTO vault_meta VALUES ('json_migrated',X'01')", [])?;
        }
        tx.commit()?;
        Ok(())
    }

    fn migrate_json(&mut self, path: &Path) -> Result<()> {
        if self.meta("json_migrated")?.is_some()
            || self.meta("snapshot_saved")?.is_some()
            || !path.exists()
        {
            return Ok(());
        }
        let raw = fs::read(path).context("无法读取旧版配置")?;
        let snapshot: VaultSnapshot =
            serde_json::from_slice(&raw).context("旧版配置损坏，已保留原文件")?;
        // 原 JSON 保留；事务提交成功才写入标记，失败不会留下半份迁移。
        self.save_inner(&snapshot, true)
    }

    // A separate authenticated payload, outside host credentials, preferences and exports.
    pub fn load_history(&self) -> Result<Option<Vec<String>>> {
        let Some(key) = &self.key else {
            return Ok(None);
        };
        let Some(bytes) = self.meta("command_history_v1")? else {
            return Ok(Some(Vec::new()));
        };
        let data = crypto::decrypt(key, &bytes, b"Shelly/command-history/v1")?;
        Ok(Some(serde_json::from_slice(&data)?))
    }

    pub fn save_history(&self, commands: &[String]) -> Result<()> {
        if commands.is_empty() {
            self.conn
                .execute("DELETE FROM vault_meta WHERE key='command_history_v1'", [])?;
        } else {
            let key = self.key.as_ref().context("Vault 已锁定")?;
            let data = Zeroizing::new(serde_json::to_vec(commands)?);
            let encrypted = crypto::encrypt(key, &data, b"Shelly/command-history/v1")?;
            self.conn.execute(
                "INSERT OR REPLACE INTO vault_meta VALUES ('command_history_v1', ?1)",
                params![encrypted],
            )?;
        }
        Ok(())
    }

    pub fn put_secret(&mut self, id: &str, kind: SecretKind, value: &[u8]) -> Result<()> {
        ensure!(!id.is_empty(), "凭据 ID 不能为空");
        let key = self.key.as_ref().context("Vault 已锁定")?;
        let aad = serde_json::to_vec(&("Shelly/secret/v1", id, kind.label()))?;
        let encrypted = crypto::encrypt(key, value, &aad)?;
        self.conn.execute(
            "INSERT OR REPLACE INTO secrets VALUES (?1,?2,?3)",
            params![id, kind.label(), encrypted],
        )?;
        Ok(())
    }

    pub fn secret(&self, id: &str, kind: SecretKind) -> Result<Zeroizing<Vec<u8>>> {
        let key = self.key.as_ref().context("Vault 已锁定")?;
        let blob: Vec<u8> = self
            .conn
            .query_row(
                "SELECT encrypted FROM secrets WHERE id=?1 AND kind=?2",
                params![id, kind.label()],
                |row| row.get(0),
            )
            .optional()?
            .context("凭据不存在或类型不匹配")?;
        let aad = serde_json::to_vec(&("Shelly/secret/v1", id, kind.label()))?;
        crypto::decrypt(key, &blob, &aad)
    }

    pub fn delete_secret(&mut self, id: &str) -> Result<()> {
        ensure!(!self.is_locked(), "Vault 已锁定");
        self.conn.execute("DELETE FROM secrets WHERE id=?1", [id])?;
        Ok(())
    }

    pub fn host_key_status(&self, key: &HostKey) -> Result<HostKeyStatus> {
        let stored: Option<String> = self.conn.query_row("SELECT key_json FROM known_hosts WHERE endpoint=?1 ORDER BY (algorithm=?2) DESC, algorithm LIMIT 1", params![key.endpoint(), key.algorithm], |row| row.get(0)).optional()?;
        let Some(raw) = stored else {
            return Ok(HostKeyStatus::Unknown);
        };
        let previous: HostKey = serde_json::from_str(&raw).context("已知主机记录损坏")?;
        if previous.algorithm == key.algorithm
            && previous.public_key == key.public_key
            && previous.fingerprint == key.fingerprint
        {
            Ok(HostKeyStatus::Trusted)
        } else {
            Ok(HostKeyStatus::Changed { previous })
        }
    }

    /// 首次信任只能插入；密钥变化必须显式忘记原记录，不能被普通确认覆盖。
    pub fn trust_host_key(&mut self, key: &HostKey) -> Result<()> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing: Option<String> = tx.query_row("SELECT key_json FROM known_hosts WHERE endpoint=?1 ORDER BY (algorithm=?2) DESC, algorithm LIMIT 1", params![key.endpoint(),key.algorithm], |row|row.get(0)).optional()?;
        if let Some(raw) = existing {
            let old: HostKey = serde_json::from_str(&raw)?;
            ensure!(
                old.algorithm == key.algorithm
                    && old.public_key == key.public_key
                    && old.fingerprint == key.fingerprint,
                "主机密钥已改变，拒绝覆盖信任记录"
            );
        } else {
            tx.execute(
                "INSERT INTO known_hosts VALUES (?1,?2,?3)",
                params![key.endpoint(), key.algorithm, serde_json::to_string(key)?],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn forget_host_key(&mut self, hostname: &str, port: u16) -> Result<()> {
        let endpoint = format!(
            "[{}]:{}",
            hostname.trim_matches(['[', ']']).to_ascii_lowercase(),
            port
        );
        self.conn
            .execute("DELETE FROM known_hosts WHERE endpoint=?1", [endpoint])?;
        Ok(())
    }
}

pub(crate) fn resolve_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let portable = dir.join("data");
        if portable.is_dir() {
            return portable;
        }
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("Shelly");
    }
    if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(config).join("shelly");
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        return PathBuf::from(home).join(".config/shelly");
    }
    PathBuf::from("data")
}
