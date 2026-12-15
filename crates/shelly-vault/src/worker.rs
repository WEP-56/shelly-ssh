use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

use anyhow::{Context, Result, anyhow};
use shelly_domain::{HostKey, HostKeyStatus};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

use crate::{
    SecretKind, VaultSnapshot, VaultStatus,
    database::{Database, resolve_data_dir},
};

type Job = Box<dyn FnOnce(&mut Database) + Send>;
type Wake = Arc<dyn Fn() + Send + Sync>;

struct Shared {
    history: shelly_domain::command_history::CommandHistory,
    history_queued: AtomicBool,
    snapshot: Mutex<VaultSnapshot>,
    errors: Mutex<Vec<String>>,
    wake: Mutex<Option<Wake>>,
}

impl Shared {
    fn reload_history(&self, db: &Database) {
        match db.load_history() {
            Ok(items) => self.history.restore(items),
            Err(error) => {
                self.history.restore(None);
                self.report(&error);
            }
        }
    }

    fn report(&self, error: &anyhow::Error) {
        if let Ok(mut errors) = self.errors.lock() {
            errors.push(format!("{error:#}"));
        }
        let wake = self.wake.lock().ok().and_then(|wake| wake.clone());
        if let Some(wake) = wake {
            wake();
        }
    }
}

struct Inner {
    tx: Option<mpsc::SyncSender<Job>>,
    join: Option<thread::JoinHandle<()>>,
    shared: Arc<Shared>,
    data_dir: PathBuf,
}

impl Drop for Inner {
    fn drop(&mut self) {
        // 最后一个持有者退出时关闭队列，等待已经排队的配置写入完成。
        self.tx.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[derive(Clone)]
pub struct VaultStore(Arc<Inner>);

impl VaultStore {
    pub fn default_data_dir() -> PathBuf {
        resolve_data_dir()
    }
    /// 在进入 UI 事件循环前调用；启动完成后所有 IO 均在 Vault 线程。
    pub fn open_default() -> Result<Self> {
        Self::open(resolve_data_dir())
    }

    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        let db_dir = dir.clone();
        Self::start(dir, move || Database::open(&db_dir))
    }

    pub fn new_ephemeral() -> Self {
        Self::start(PathBuf::new(), Database::memory).expect("in-memory Vault")
    }

    fn start(
        dir: PathBuf,
        open: impl FnOnce() -> Result<Database> + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Job>(128);
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let shared = Arc::new(Shared {
            history: Default::default(),
            history_queued: AtomicBool::new(false),
            snapshot: Mutex::new(VaultSnapshot::default()),
            errors: Mutex::new(Vec::new()),
            wake: Mutex::new(None),
        });
        let state = shared.clone();
        let join = thread::Builder::new()
            .name("shelly-vault".into())
            .spawn(move || {
                let mut db = match open().and_then(|db| {
                    *state
                        .snapshot
                        .lock()
                        .map_err(|_| anyhow!("Vault 缓存锁损坏"))? = db.load()?;
                    state.reload_history(&db);
                    Ok(db)
                }) {
                    Ok(db) => {
                        let _ = ready_tx.send(Ok(()));
                        db
                    }
                    Err(error) => {
                        let _ = ready_tx.send(Err(error));
                        return;
                    }
                };
                while let Ok(job) = rx.recv() {
                    job(&mut db);
                }
            })?;
        if let Err(error) = ready_rx.recv().context("Vault 工作线程启动失败")? {
            let _ = join.join();
            return Err(error);
        }
        Ok(Self(Arc::new(Inner {
            tx: Some(tx),
            join: Some(join),
            shared,
            data_dir: dir,
        })))
    }

    pub fn data_dir(&self) -> &PathBuf {
        &self.0.data_dir
    }

    /// 内存快照，不访问磁盘。
    pub fn load(&self) -> VaultSnapshot {
        self.0
            .shared
            .snapshot
            .lock()
            .expect("Vault snapshot mutex")
            .clone()
    }

    pub fn set_waker(&self, wake: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut slot) = self.0.shared.wake.lock() {
            *slot = Some(Arc::new(wake));
        }
    }

    pub fn take_errors(&self) -> Vec<String> {
        self.0
            .shared
            .errors
            .lock()
            .map(|mut errors| std::mem::take(&mut *errors))
            .unwrap_or_default()
    }

    fn enqueue(&self, job: Job) -> Result<()> {
        self.0
            .tx
            .as_ref()
            .context("Vault 已关闭")?
            .try_send(job)
            .map_err(|_| anyhow!("Vault 队列已满或工作线程已退出"))
    }

    /// UI 线程仅排队，失败通过 take_errors 返回并唤醒 UI。
    pub fn save(&self, snapshot: &VaultSnapshot) -> Result<()> {
        let snapshot = snapshot.clone();
        let shared = self.0.shared.clone();
        let result = self.enqueue(Box::new(move |db| match db.save(&snapshot) {
            Ok(()) => {
                if let Ok(mut cached) = shared.snapshot.lock() {
                    *cached = snapshot;
                }
            }
            Err(error) => shared.report(&error),
        }));
        if let Err(error) = &result {
            self.0.shared.report(error);
        }
        result
    }

    async fn call<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Database) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        self.enqueue(Box::new(move |db| {
            let _ = tx.send(job(db));
        }))?;
        rx.await.context("Vault 工作线程已退出")?
    }

    pub fn command_history(&self) -> shelly_domain::command_history::CommandHistory {
        self.0.shared.history.clone()
    }

    /// Only queue an encrypted write after an import, confirmed command or explicit clear.
    pub fn sync_command_history(&self) -> Result<()> {
        let state = self.0.shared.clone();
        if !state.history.is_dirty() || state.history_queued.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let result = self.enqueue(Box::new(move |db| {
            // A lock queued before this job may already have drained the shelf.
            // An empty locked snapshot is not an explicit user clear.
            state.history_queued.store(false, Ordering::Release);
            if state.history.take_dirty()
                && let Err(error) = db.save_history(&state.history.snapshot())
            {
                state.report(&error);
            }
        }));
        if let Err(error) = &result {
            self.0.shared.history_queued.store(false, Ordering::Release);
            self.0.shared.report(error);
        }
        result
    }

    pub async fn flush(&self) -> Result<()> {
        self.sync_command_history()?;
        self.call(|_| Ok(())).await
    }
    pub async fn status(&self) -> Result<VaultStatus> {
        self.call(|db| {
            Ok(VaultStatus {
                mode: db.mode(),
                locked: db.is_locked(),
            })
        })
        .await
    }
    pub async fn unlock(&self, password: Zeroizing<String>) -> Result<()> {
        let state = self.0.shared.clone();
        self.call(move |db| {
            let locked = db.is_locked();
            db.unlock(&password)?;
            if locked {
                state.reload_history(db);
            }
            Ok(())
        })
        .await
    }
    pub async fn lock(&self) -> Result<()> {
        let state = self.0.shared.clone();
        self.call(move |db| {
            if let Some(commands) = state.history.lock_and_drain()
                && let Err(error) = db.save_history(&commands)
            {
                state.history.restore((!db.is_locked()).then_some(commands));
                state.history.retry();
                return Err(error);
            }
            db.lock();
            Ok(())
        })
        .await
    }
    pub async fn set_password(&self, password: Zeroizing<String>) -> Result<()> {
        let state = self.0.shared.clone();
        self.call(move |db| {
            let locked = db.is_locked();
            db.set_password(&password)?;
            if locked {
                state.reload_history(db);
            }
            Ok(())
        })
        .await
    }
    pub async fn use_dpapi(&self) -> Result<()> {
        self.call(Database::use_dpapi).await
    }
    pub async fn put_secret(
        &self,
        id: String,
        kind: SecretKind,
        value: Zeroizing<Vec<u8>>,
    ) -> Result<()> {
        self.call(move |db| db.put_secret(&id, kind, &value)).await
    }
    pub async fn secret(&self, id: String, kind: SecretKind) -> Result<Zeroizing<Vec<u8>>> {
        self.call(move |db| db.secret(&id, kind)).await
    }
    pub async fn delete_secret(&self, id: String) -> Result<()> {
        self.call(move |db| db.delete_secret(&id)).await
    }
    pub async fn host_key_status(&self, key: HostKey) -> Result<HostKeyStatus> {
        self.call(move |db| db.host_key_status(&key)).await
    }
    pub async fn trust_host_key(&self, key: HostKey) -> Result<()> {
        self.call(move |db| db.trust_host_key(&key)).await
    }
    pub async fn forget_host_key(&self, hostname: String, port: u16) -> Result<()> {
        self.call(move |db| db.forget_host_key(&hostname, port))
            .await
    }
}

#[tokio::test]
async fn queued_refresh_after_lock_does_not_delete_the_shelf() {
    use std::task::{Context, Waker};
    let dir = tempfile::tempdir().unwrap();
    let store = VaultStore::open(dir.path()).unwrap();
    let phrase = || Zeroizing::new("test phrase".to_owned());
    store.set_password(phrase()).await.unwrap();
    let history = store.command_history();
    history.record("pnpm run inspect".to_owned());
    let (release, wait) = mpsc::channel();
    store
        .enqueue(Box::new(move |_| {
            let _ = wait.recv();
        }))
        .unwrap();
    // Deterministically enqueue lock first, then a frame's dirty-history sync.
    let mut lock = Box::pin(store.lock());
    assert!(
        lock.as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_pending()
    );
    store.sync_command_history().unwrap();
    release.send(()).unwrap();
    lock.as_mut().await.unwrap();
    store.flush().await.unwrap();
    assert!(history.is_locked());
    store.unlock(phrase()).await.unwrap();
    assert_eq!(history.snapshot(), ["pnpm run inspect"]);
    history.clear();
    store.flush().await.unwrap();
    drop(lock);
    drop(store);
    let reopened = VaultStore::open(dir.path()).unwrap();
    reopened.unlock(phrase()).await.unwrap();
    assert!(reopened.command_history().is_empty());
}
