//! Fail after the server executes a request, before its reply reaches the client.
//! The real SSH transport and the other PTY remain available throughout these tests.
use super::*;

#[derive(Clone, Copy)]
enum Action {
    Close,
    DropReply,
}

struct Plan {
    kind: u8,
    remaining: usize,
    failures: usize,
    action: Action,
}

#[derive(Default)]
pub(super) struct Faults {
    plan: SyncMutex<Option<Plan>>,
    requests: SyncMutex<HashMap<u8, usize>>,
    fired: AtomicUsize,
}

impl Faults {
    fn arm(&self, kind: u8, nth_reply: usize, action: Action) {
        assert!(nth_reply > 0);
        *self.plan.lock().unwrap() = Some(Plan {
            kind,
            remaining: nth_reply,
            failures: 1,
            action,
        });
    }

    fn count(&self, kind: u8) -> usize {
        self.requests
            .lock()
            .unwrap()
            .get(&kind)
            .copied()
            .unwrap_or(0)
    }

    fn reply(&self, kind: u8) -> Option<Action> {
        let mut plan = self.plan.lock().unwrap();
        let pending = plan.as_mut().filter(|p| p.kind == kind)?;
        pending.remaining -= 1;
        if pending.remaining != 0 {
            return None;
        }
        self.fired.fetch_add(1, Ordering::SeqCst);
        let action = pending.action;
        pending.failures -= 1;
        if pending.failures == 0 {
            plan.take();
        } else {
            pending.remaining = 1;
        }
        Some(action)
    }
}

pub(super) async fn serve(channel: Channel<server::Msg>, ssh: server::Handle, shared: Shared) {
    let faults = shared.faults.clone().unwrap();
    let id = channel.id();
    let (server, relay) = tokio::io::duplex(1024 * 1024);
    russh_sftp::server::run(server, Fs::new(shared)).await;
    tokio::spawn(async move {
        let (mut input, mut output) = tokio::io::split(channel.into_stream());
        let (mut replies, mut requests) = tokio::io::split(relay);
        let pending = SyncMutex::new(HashMap::new());
        // Keep each packet read alive until it completes: read_exact is not
        // cancellation-safe when the other direction becomes ready mid-packet.
        let incoming = async {
            while let Ok(packet) = latency::packet(&mut input).await {
                let kind = packet[4];
                *faults.requests.lock().unwrap().entry(kind).or_default() += 1;
                if kind != 1 {
                    // INIT/VERSION have no request id.
                    pending
                        .lock()
                        .unwrap()
                        .insert(u32::from_be_bytes(packet[5..9].try_into().unwrap()), kind);
                }
                if requests.write_all(&packet).await.is_err() {
                    break;
                }
            }
        };
        let outgoing = async {
            while let Ok(packet) = latency::packet(&mut replies).await {
                let action = if packet[4] == 2 {
                    None
                } else {
                    pending
                        .lock()
                        .unwrap()
                        .remove(&u32::from_be_bytes(packet[5..9].try_into().unwrap()))
                        .and_then(|kind| faults.reply(kind))
                };
                match action {
                    Some(Action::Close) => break,
                    Some(Action::DropReply) => continue,
                    None => {}
                }
                if output.write_all(&packet).await.is_err() {
                    break;
                }
            }
        };
        tokio::select! { _ = incoming => {}, _ = outgoing => {} }
        let _ = requests.shutdown().await;
        let _ = ssh.close(id).await;
    });
}

async fn setup() -> (Fixture, Arc<Faults>) {
    let faults = Arc::new(Faults::default());
    let shared = Shared {
        faults: Some(faults.clone()),
        ..Default::default()
    };
    shared.nodes.lock().unwrap().insert(
        "/home/source".into(),
        Node::file(&vec![73; CHUNK as usize * 16]),
    );
    (fixture(shared, false).await, faults)
}

async fn bounded<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(5), work)
        .await
        .expect("fault did not finish within its bound")
}

async fn echo(shell: &mut crate::connection::Shell, marker: &[u8]) {
    shell.channel.data(marker).await.unwrap();
    bounded(async {
        let mut output = Vec::new();
        while let Some(message) = shell.channel.wait().await {
            if let ChannelMsg::Data { data } = message {
                output.extend_from_slice(&data);
                if output.windows(marker.len()).any(|w| w == marker) {
                    return;
                }
            }
        }
        panic!("PTY closed while SFTP failed");
    })
    .await;
}

async fn remove_test_temps(f: &Fixture) {
    // Only remove exact paths created by this in-memory fixture, after the failed
    // operation has ended. Real connection loss may require this manual cleanup.
    let paths: Vec<_> = f
        .shared
        .nodes
        .lock()
        .unwrap()
        .keys()
        .filter(|path| path.starts_with("/home/.shelly-"))
        .cloned()
        .collect();
    for path in paths {
        f.sftp.remove(&path).await.unwrap();
    }
}

#[tokio::test]
async fn lost_read_reply_retries_on_a_new_sftp_channel_and_keeps_pty_alive() {
    let (f, faults) = setup().await;
    let mut shell = f.session.open_shell(80, 24).await.unwrap();
    faults.arm(5, 2, Action::Close); // READ: the first part of the file was delivered.
    let read = bounded(f.sftp.read_document("/home/source"));
    let (result, ()) = tokio::join!(read, echo(&mut shell, b"during-read-failure"));
    assert_eq!(result.unwrap().bytes, vec![73; CHUNK as usize * 16]);
    assert_eq!(faults.fired.load(Ordering::SeqCst), 1);
    assert_eq!(f.shared.opens.load(Ordering::SeqCst), 2);
    assert!(!f.session.handle.is_closed());
    echo(&mut shell, b"after-read-recovery").await;
    assert!(f.sftp.read_document("/home/missing").await.is_err());
    assert_eq!(
        f.shared.opens.load(Ordering::SeqCst),
        2,
        "ordinary status errors must not rebuild SFTP"
    );
    *faults.plan.lock().unwrap() = Some(Plan {
        kind: 5,
        remaining: 1,
        failures: 2,
        action: Action::Close,
    });
    assert!(bounded(f.sftp.read_document("/home/source")).await.is_err());
    assert_eq!(
        f.shared.opens.load(Ordering::SeqCst),
        3,
        "pure reads retry only once"
    );
    assert_eq!(faults.fired.load(Ordering::SeqCst), 3);
    assert_eq!(
        f.sftp.read_document("/home/source").await.unwrap().bytes,
        read_payload()
    );
    assert_eq!(f.shared.opens.load(Ordering::SeqCst), 4);
    shell.channel.close().await.unwrap();
    f.session.disconnect().await;
}

fn read_payload() -> Vec<u8> {
    vec![73; CHUNK as usize * 16]
}

#[tokio::test]
async fn lost_directory_mutation_replies_require_refresh_without_replaying() {
    for kind in [3, 14, 18, 13, 15] {
        // OPEN, MKDIR, RENAME, REMOVE, RMDIR
        let (f, faults) = setup().await;
        faults.arm(kind, 1, Action::Close);
        let result = bounded(async {
            match kind {
                3 => f.sftp.create_file("/home/created").await,
                14 => f.sftp.mkdir("/home/created").await,
                18 => f.sftp.rename("/home/source", "/home/created").await,
                13 => f.sftp.remove("/home/source").await,
                15 => f.sftp.remove("/home/sub").await,
                _ => unreachable!(),
            }
        })
        .await;
        let error = result.unwrap_err();
        assert!(format!("{error:#}").contains("提交结果未确认"));
        assert_eq!(faults.fired.load(Ordering::SeqCst), 1);
        assert_eq!(faults.count(kind), 1);
        assert_eq!(f.shared.opens.load(Ordering::SeqCst), 1);
        {
            let nodes = f.shared.nodes.lock().unwrap();
            if matches!(kind, 3 | 14 | 18) {
                assert!(nodes.contains_key("/home/created"));
            }
            if matches!(kind, 13 | 18) {
                assert!(!nodes.contains_key("/home/source"));
            }
            if kind == 15 {
                assert!(!nodes.contains_key("/home/sub"));
            }
        }
        f.sftp.list(".").await.unwrap();
        assert_eq!(f.shared.opens.load(Ordering::SeqCst), 2);
        assert_eq!(faults.count(kind), 1);
        f.session.disconnect().await;
    }
}

#[tokio::test]
async fn explicit_publish_refusal_keeps_original_and_is_not_an_uncertain_commit() {
    let f = fixture(
        Shared {
            reject_publish: true,
            ..Default::default()
        },
        false,
    )
    .await;
    let original = f.sftp.read_document("/home/a '中.sh").await.unwrap();
    let error = f
        .sftp
        .save_document(&original, b"must not publish")
        .await
        .unwrap_err();
    assert!(!format!("{error:#}").contains("提交结果未确认"));
    assert!(error.chain().any(|e| matches!(e.downcast_ref::<SftpError>(), Some(SftpError::Status(s)) if s.status_code == StatusCode::PermissionDenied)));
    assert_eq!(
        f.sftp.read_document(&original.path).await.unwrap().bytes,
        original.bytes
    );
    assert_eq!(f.shared.opens.load(Ordering::SeqCst), 1);
    bounded(async {
        while f
            .shared
            .nodes
            .lock()
            .unwrap()
            .keys()
            .any(|p| p.contains(".shelly-"))
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
    f.session.disconnect().await;
}

#[tokio::test]
async fn lost_publish_confirmation_is_not_replayed_for_save_or_upload() {
    for save in [true, false] {
        let (f, faults) = setup().await;
        let original = f.sftp.read_document("/home/a '中.sh").await.unwrap();
        let local = tempfile::tempdir().unwrap();
        let source = local.path().join("source");
        tokio::fs::write(&source, b"confirmed only on server")
            .await
            .unwrap();
        let kind = if save { 200 } else { 18 }; // EXTENDED posix-rename / RENAME
        faults.arm(kind, 1, Action::Close);
        let result = bounded(async {
            if save {
                f.sftp
                    .save_document(&original, b"confirmed only on server")
                    .await
                    .map(|_| ())
            } else {
                f.sftp.upload(&source, "/home/published", |_, _| {}).await
            }
        })
        .await;
        let error = result.expect_err("a missing commit reply is not success");
        assert!(
            format!("{error:#}").contains("提交结果未确认"),
            "lost confirmation must explain uncertain state: {error:#}"
        );
        assert_eq!(faults.fired.load(Ordering::SeqCst), 1);
        assert_eq!(
            faults.count(kind),
            1,
            "uncertain mutation must never be replayed"
        );
        assert_eq!(f.shared.opens.load(Ordering::SeqCst), 1);
        let path = if save {
            &original.path
        } else {
            "/home/published"
        };
        assert_eq!(
            f.shared.nodes.lock().unwrap()[path].bytes,
            b"confirmed only on server"
        );
        assert_eq!(
            f.sftp.read_document(path).await.unwrap().bytes,
            b"confirmed only on server"
        );
        assert_eq!(f.shared.opens.load(Ordering::SeqCst), 2);
        assert_eq!(faults.count(kind), 1);
        assert!(
            f.shared
                .nodes
                .lock()
                .unwrap()
                .keys()
                .all(|path| !path.contains(".shelly-"))
        );
        f.session.disconnect().await;
    }
}

#[tokio::test]
async fn lost_data_reply_never_publishes_a_partial_upload_or_download() {
    for upload in [true, false] {
        let (f, faults) = setup().await;
        let local = tempfile::tempdir().unwrap();
        let source = local.path().join("source");
        let target = local.path().join("target");
        let bytes = vec![73; CHUNK as usize * 16];
        tokio::fs::write(&source, &bytes).await.unwrap();
        let mut shell = f.session.open_shell(80, 24).await.unwrap();
        faults.arm(if upload { 6 } else { 5 }, 2, Action::Close);
        let transfer = bounded(async {
            if upload {
                f.sftp.upload(&source, "/home/target", |_, _| {}).await
            } else {
                f.sftp.download("/home/source", &target, |_, _| {}).await
            }
        });
        let (result, ()) = tokio::join!(transfer, echo(&mut shell, b"during-transfer-failure"));
        assert!(result.is_err());
        assert_eq!(faults.fired.load(Ordering::SeqCst), 1);
        assert_eq!(
            f.shared.opens.load(Ordering::SeqCst),
            1,
            "transfers must not restart invisibly"
        );
        assert!(!f.shared.nodes.lock().unwrap().contains_key("/home/target"));
        assert_eq!(f.shared.nodes.lock().unwrap()["/home/source"].bytes, bytes);
        assert_eq!(tokio::fs::read(&source).await.unwrap(), bytes);
        assert!(!target.exists());
        assert_eq!(
            std::fs::read_dir(local.path()).unwrap().count(),
            1,
            "local partial must be removed"
        );
        f.sftp.list(".").await.unwrap();
        assert_eq!(f.shared.opens.load(Ordering::SeqCst), 2);
        remove_test_temps(&f).await;
        echo(&mut shell, b"after-transfer-failure").await;
        shell.channel.close().await.unwrap();
        f.session.disconnect().await;
    }
}

#[tokio::test]
async fn unresponsive_sftp_request_times_out_without_blocking_pty_or_replaying_writes() {
    let (f, faults) = setup().await;
    f.sftp.wire().await.unwrap().raw.set_timeout(1);
    let mut shell = f.session.open_shell(80, 24).await.unwrap();
    let local = tempfile::tempdir().unwrap();
    let source = local.path().join("source");
    tokio::fs::write(&source, vec![9; CHUNK as usize * 16])
        .await
        .unwrap();
    faults.arm(6, 1, Action::DropReply);
    let transfer = bounded(f.sftp.upload(&source, "/home/target", |_, _| {}));
    let interactions = async {
        bounded(async {
            while faults.fired.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        for n in 0..3 {
            echo(&mut shell, format!("responsive-{n}").as_bytes()).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let (result, ()) = tokio::join!(transfer, interactions);
    let error = result.unwrap_err();
    assert!(
        error
            .chain()
            .any(|e| matches!(e.downcast_ref::<SftpError>(), Some(SftpError::Timeout)))
    );
    assert_eq!(faults.fired.load(Ordering::SeqCst), 1);
    assert_eq!(f.shared.opens.load(Ordering::SeqCst), 1);
    assert!(!f.shared.nodes.lock().unwrap().contains_key("/home/target"));
    f.sftp.list(".").await.unwrap();
    assert_eq!(f.shared.opens.load(Ordering::SeqCst), 2);
    remove_test_temps(&f).await;
    echo(&mut shell, b"after-sftp-timeout").await;
    shell.channel.close().await.unwrap();
    f.session.disconnect().await;
}
