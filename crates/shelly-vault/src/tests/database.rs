use super::*;
use crate::database::Database;
use shelly_domain::{HostKey, HostKeyStatus, HostProfile, HostStatus};

#[test]
fn metadata_policy_is_opt_in_for_existing_hosts_and_persists_per_host() {
    let mut raw = serde_json::to_value(HostProfile::default()).unwrap();
    raw.as_object_mut()
        .unwrap()
        .remove("preserve_remote_metadata");
    let legacy: HostProfile = serde_json::from_value(raw).unwrap();
    assert!(!legacy.preserve_remote_metadata);
    let strict = HostProfile {
        preserve_remote_metadata: true,
        ..HostProfile::default()
    };
    let mut db = Database::memory().unwrap();
    let mut snapshot = db.load().unwrap();
    snapshot.hosts = vec![legacy.clone(), strict.clone()];
    db.save(&snapshot).unwrap();
    let loaded = db.load().unwrap();
    assert!(
        !loaded
            .hosts
            .iter()
            .find(|h| h.id == legacy.id)
            .unwrap()
            .preserve_remote_metadata
    );
    assert!(
        loaded
            .hosts
            .iter()
            .find(|h| h.id == strict.id)
            .unwrap()
            .preserve_remote_metadata
    );
}

#[test]
fn fresh_database_has_no_demo_hosts_and_atomic_save_preserves_previous_state() {
    let mut db = Database::memory().unwrap();
    assert!(db.load().unwrap().hosts.is_empty());
    let mut snapshot = VaultSnapshot::demo();
    db.save(&snapshot).unwrap();
    snapshot.hosts.push(snapshot.hosts[0].clone()); // Duplicate primary key must roll back DELETE too.
    assert!(db.save(&snapshot).is_err());
    let loaded = db.load().unwrap();
    assert_eq!(loaded.hosts.len(), 5);
    assert!(
        loaded
            .hosts
            .iter()
            .all(|host| host.status == HostStatus::Idle && host.latency_ms == 0)
    );
}

#[test]
fn secrets_are_authenticated_and_bound_to_record_identity_and_kind() {
    let mut db = Database::memory().unwrap();
    db.put_secret("first", SecretKind::Password, b"sensitive-value-123")
        .unwrap();
    db.put_secret("second", SecretKind::Password, b"other-value")
        .unwrap();
    assert_eq!(
        &**db.secret("first", SecretKind::Password).as_ref().unwrap(),
        b"sensitive-value-123"
    );
    assert!(db.secret("first", SecretKind::PrivateKey).is_err());
    db.conn.execute("UPDATE secrets SET encrypted=(SELECT encrypted FROM secrets WHERE id='first') WHERE id='second'", []).unwrap();
    assert!(db.secret("second", SecretKind::Password).is_err());
    let mut blob: Vec<u8> = db
        .conn
        .query_row(
            "SELECT encrypted FROM secrets WHERE id='first'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(
        !blob
            .windows(b"sensitive-value-123".len())
            .any(|bytes| bytes == b"sensitive-value-123")
    );
    let last = blob.len() - 1;
    blob[last] ^= 1;
    db.conn
        .execute("UPDATE secrets SET encrypted=?1 WHERE id='first'", [blob])
        .unwrap();
    assert!(db.secret("first", SecretKind::Password).is_err());
}

#[test]
fn password_change_rewraps_master_key_without_losing_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    db.set_password("first-master-password").unwrap();
    db.put_secret("key", SecretKind::PrivateKey, b"private-key-material")
        .unwrap();
    db.lock();
    assert!(db.secret("key", SecretKind::PrivateKey).is_err());
    assert!(db.unlock("incorrect").is_err());
    assert!(db.set_password("cannot-reset-a-locked-vault").is_err());
    db.unlock("first-master-password").unwrap();
    db.set_password("replacement-password").unwrap();
    drop(db);
    let mut reopened = Database::open(dir.path()).unwrap();
    assert!(reopened.is_locked());
    assert!(reopened.unlock("first-master-password").is_err());
    reopened.unlock("replacement-password").unwrap();
    assert_eq!(
        reopened
            .secret("key", SecretKind::PrivateKey)
            .unwrap()
            .as_slice(),
        b"private-key-material"
    );
    drop(reopened);
    for entry in std::fs::read_dir(dir.path()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        for needle in [b"private-key-material".as_slice(), b"replacement-password"] {
            assert!(!bytes.windows(needle.len()).any(|window| window == needle));
        }
    }
}

#[cfg(windows)]
#[test]
fn dpapi_survives_reopen_under_the_same_windows_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    assert_eq!(db.mode(), UnlockMode::Dpapi);
    db.put_secret("password", SecretKind::Password, b"dpapi-test-password")
        .unwrap();
    drop(db);
    let db = Database::open(dir.path()).unwrap();
    assert_eq!(
        db.secret("password", SecretKind::Password)
            .unwrap()
            .as_slice(),
        b"dpapi-test-password"
    );
}

#[test]
fn legacy_json_migrates_once_and_corrupt_json_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("shelly-state.json");
    std::fs::write(&legacy, b"corrupt legacy data").unwrap();
    assert!(Database::open(dir.path()).is_err());
    assert_eq!(std::fs::read(&legacy).unwrap(), b"corrupt legacy data");
    let json = serde_json::to_string(&VaultSnapshot::demo())
        .unwrap()
        .replace("private_key", "ed25519_key");
    std::fs::write(&legacy, &json).unwrap();
    let mut db = Database::open(dir.path()).unwrap();
    assert_eq!(db.load().unwrap().hosts.len(), 5);
    db.save(&VaultSnapshot::default()).unwrap();
    drop(db);
    let db = Database::open(dir.path()).unwrap();
    assert!(db.load().unwrap().hosts.is_empty());
    assert_eq!(std::fs::read_to_string(&legacy).unwrap(), json);
}

#[test]
fn trust_refuses_changed_keys_and_keeps_ports_separate() {
    let mut db = Database::memory().unwrap();
    let key = HostKey {
        hostname: "EXAMPLE.com".into(),
        port: 22,
        algorithm: "ssh-ed25519".into(),
        public_key: "original".into(),
        fingerprint: "SHA256:original".into(),
    };
    assert_eq!(db.host_key_status(&key).unwrap(), HostKeyStatus::Unknown);
    db.trust_host_key(&key).unwrap();
    let mut incoming = key.clone();
    incoming.hostname = "example.com".into();
    assert_eq!(
        db.host_key_status(&incoming).unwrap(),
        HostKeyStatus::Trusted
    );
    incoming.public_key = "changed".into();
    assert!(matches!(
        db.host_key_status(&incoming).unwrap(),
        HostKeyStatus::Changed { .. }
    ));
    assert!(db.trust_host_key(&incoming).is_err());
    incoming.algorithm = "ssh-rsa".into();
    assert!(matches!(
        db.host_key_status(&incoming).unwrap(),
        HostKeyStatus::Changed { .. }
    ));
    assert!(db.trust_host_key(&incoming).is_err());
    incoming.port = 2222;
    assert_eq!(
        db.host_key_status(&incoming).unwrap(),
        HostKeyStatus::Unknown
    );
    db.trust_host_key(&incoming).unwrap();
    assert_eq!(db.host_key_status(&key).unwrap(), HostKeyStatus::Trusted);
}

#[tokio::test]
async fn worker_flushes_pending_saves_and_reports_failed_transactions() {
    let dir = tempfile::tempdir().unwrap();
    let store = VaultStore::open(dir.path()).unwrap();
    let mut snapshot = VaultSnapshot::default();
    snapshot.hosts.push(HostProfile {
        alias: "saved".into(),
        hostname: "localhost".into(),
        ..HostProfile::default()
    });
    store.save(&snapshot).unwrap();
    store.flush().await.unwrap();
    assert_eq!(store.load().hosts[0].alias, "saved");
    snapshot.hosts.push(snapshot.hosts[0].clone());
    store.save(&snapshot).unwrap();
    store.flush().await.unwrap();
    assert_eq!(store.take_errors().len(), 1);
    assert_eq!(store.load().hosts.len(), 1);
    snapshot.hosts.pop();
    snapshot.hosts[0].alias = "flushed-on-drop".into();
    store.save(&snapshot).unwrap();
    drop(store);
    assert_eq!(
        VaultStore::open(dir.path()).unwrap().load().hosts[0].alias,
        "flushed-on-drop"
    );
}
