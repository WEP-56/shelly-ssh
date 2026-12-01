//! Delay replies independently, as network RTT would, while the SFTP server keeps
//! accepting requests. Sleeping inside Handler::read/write would serialize the
//! server itself and could not exercise a client request window.
use super::*;
use futures_util::{StreamExt, stream::FuturesUnordered};
use tokio::io::{AsyncRead, AsyncWrite};

#[derive(Default)]
pub(super) struct Network {
    requests: SyncMutex<HashMap<u32, u8>>,
    active: [AtomicUsize; 2],
    pub max_active: [AtomicUsize; 2],
    last_reply: [AtomicUsize; 2],
    pub reordered: AtomicUsize,
}

impl Network {
    fn request(&self, packet: &[u8]) {
        let kind = packet[4];
        if matches!(kind, 5 | 6) {
            let id = u32::from_be_bytes(packet[5..9].try_into().unwrap());
            self.requests.lock().unwrap().insert(id, kind);
            let slot = (kind - 5) as usize;
            let active = self.active[slot].fetch_add(1, Ordering::SeqCst) + 1;
            self.max_active[slot].fetch_max(active, Ordering::SeqCst);
        }
    }

    fn delay(&self, packet: &[u8]) -> Duration {
        if packet[4] == 2 {
            return Duration::ZERO;
        } // VERSION has no request id.
        let id = u32::from_be_bytes(packet[5..9].try_into().unwrap());
        if self.requests.lock().unwrap().contains_key(&id) {
            Duration::from_millis(40 + (id % 3) as u64 * 40)
        } else {
            Duration::ZERO
        }
    }

    fn reply(&self, packet: &[u8]) {
        if packet[4] == 2 {
            return;
        }
        let id = u32::from_be_bytes(packet[5..9].try_into().unwrap());
        if let Some(kind) = self.requests.lock().unwrap().remove(&id) {
            let slot = (kind - 5) as usize;
            self.active[slot].fetch_sub(1, Ordering::SeqCst);
            if self.last_reply[slot].swap(id as usize, Ordering::SeqCst) > id as usize {
                self.reordered.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

pub(super) async fn packet(stream: &mut (impl AsyncRead + Unpin)) -> std::io::Result<Vec<u8>> {
    let len = stream.read_u32().await?;
    assert!(len <= 256 * 1024);
    let mut bytes = vec![0; len as usize + 4];
    bytes[..4].copy_from_slice(&len.to_be_bytes());
    stream.read_exact(&mut bytes[4..]).await?;
    Ok(bytes)
}

pub(super) async fn serve(
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    shared: Shared,
) {
    let Some(network) = shared.network.clone() else {
        russh_sftp::server::run(stream, Fs::new(shared)).await;
        return;
    };
    let (server, relay) = tokio::io::duplex(1024 * 1024);
    russh_sftp::server::run(server, Fs::new(shared)).await;
    let (mut input, mut output) = tokio::io::split(stream);
    let (mut replies, mut requests) = tokio::io::split(relay);
    let request_network = network.clone();
    tokio::spawn(async move {
        while let Ok(bytes) = packet(&mut input).await {
            request_network.request(&bytes);
            if requests.write_all(&bytes).await.is_err() {
                break;
            }
        }
        let _ = requests.shutdown().await;
    });
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    tokio::spawn(async move {
        while let Ok(bytes) = packet(&mut replies).await {
            if tx.send(bytes).await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        let mut waiting = FuturesUnordered::new();
        let mut closed = false;
        while !closed || !waiting.is_empty() {
            tokio::select! {
                next = rx.recv(), if !closed => match next {
                    Some(bytes) => {
                        let delay = network.delay(&bytes);
                        waiting.push(async move {
                            tokio::time::sleep(delay).await;
                            bytes
                        });
                    }
                    None => closed = true,
                },
                Some(bytes) = waiting.next(), if !waiting.is_empty() => {
                    network.reply(&bytes);
                    if output.write_all(&bytes).await.is_err() { break; }
                }
            }
        }
        let _ = output.shutdown().await;
    });
}

#[tokio::test]
async fn bounded_pipeline_preserves_bytes_with_short_and_reordered_replies() {
    let network = Arc::new(Network::default());
    let f = fixture(
        Shared {
            network: Some(network.clone()),
            read_limit: 7_001,
            ..Default::default()
        },
        false,
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    let bytes: Vec<u8> = (0..3 * 1024 * 1024 + 123)
        .map(|i| (i % 251) as u8)
        .collect();
    std::fs::write(&source, &bytes).unwrap();
    let last = std::cell::Cell::new(0);
    f.sftp
        .upload(&source, "/home/pipelined", |done, total| {
            assert!(done >= last.replace(done) && done <= total);
        })
        .await
        .unwrap();
    assert_eq!(last.get(), bytes.len() as u64);
    last.set(0);
    f.sftp
        .download("/home/pipelined", &target, |done, total| {
            assert!(done >= last.replace(done) && done <= total);
        })
        .await
        .unwrap();
    assert_eq!(std::fs::read(target).unwrap(), bytes);
    assert_eq!(last.get(), bytes.len() as u64);
    for (max, limit) in network.max_active.iter().zip([4, 8]) {
        let max = max.load(Ordering::SeqCst);
        assert!(max > 1 && max <= limit, "outstanding requests: {max}");
    }
    assert!(network.reordered.load(Ordering::SeqCst) > 0);
    let document = f.sftp.read_document("/home/pipelined").await.unwrap();
    assert_eq!(document.bytes, bytes);
    let saved = f
        .sftp
        .save_document(&document, &bytes[..90_001])
        .await
        .unwrap();
    assert_eq!(saved.bytes, bytes[..90_001]);
    assert_eq!(saved.version.permissions, document.version.permissions);
}

#[tokio::test]
async fn read_pipeline_handles_unknown_sizes_empty_files_and_inconsistent_servers() {
    let f = fixture(
        Shared {
            read_limit: 997,
            ..Default::default()
        },
        false,
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    let bytes: Vec<u8> = (0..100_007).map(|i| (i % 251) as u8).collect();
    let mut node = Node::file(&bytes);
    node.attrs.size = None;
    f.shared
        .nodes
        .lock()
        .unwrap()
        .insert("/home/unknown".into(), node);
    f.sftp
        .download("/home/unknown", &target, |_, _| {})
        .await
        .unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), bytes);
    assert_eq!(
        f.sftp.read_document("/home/unknown").await.unwrap().bytes,
        bytes
    );
    f.sftp.create_file("/home/empty").await.unwrap();
    let empty = dir.path().join("empty");
    f.sftp
        .download("/home/empty", &empty, |_, _| {})
        .await
        .unwrap();
    assert_eq!(std::fs::metadata(&empty).unwrap().len(), 0);
    f.sftp
        .upload(&empty, "/home/empty-upload", |_, _| {})
        .await
        .unwrap();
    assert!(
        f.sftp
            .read_document("/home/empty-upload")
            .await
            .unwrap()
            .bytes
            .is_empty()
    );
    // A stale or false size must not publish a truncated or growing file.
    for size in [1, bytes.len() as u64 + 1] {
        f.shared
            .nodes
            .lock()
            .unwrap()
            .get_mut("/home/unknown")
            .unwrap()
            .attrs
            .size = Some(size);
        assert!(
            f.sftp
                .download("/home/unknown", &dir.path().join("bad"), |_, _| {})
                .await
                .is_err()
        );
        assert!(!dir.path().join("bad").exists());
    }
    for shared in [
        Shared {
            empty_read: true,
            ..Default::default()
        },
        Shared {
            oversized_read: true,
            ..Default::default()
        },
    ] {
        let f = fixture(shared, false).await;
        assert!(
            f.sftp
                .download("/home/a '中.sh", &dir.path().join("bad"), |_, _| {})
                .await
                .is_err()
        );
        assert!(!dir.path().join("bad").exists());
    }
}

#[tokio::test]
async fn failed_pipelined_write_never_publishes_or_overwrites() {
    let f = fixture(
        Shared {
            network: Some(Arc::new(Network::default())),
            fail_write_at: Some(CHUNK as u64),
            ..Default::default()
        },
        false,
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let bytes = vec![7; 3 * 1024 * 1024];
    std::fs::write(&source, &bytes).unwrap();
    assert!(
        f.sftp
            .upload(&source, "/home/failed", |_, _| {})
            .await
            .is_err()
    );
    let original = f.sftp.read_document("/home/a '中.sh").await.unwrap();
    assert!(f.sftp.save_document(&original, &bytes).await.is_err());
    wait_for_cleanup(&f).await;
    assert!(!f.shared.nodes.lock().unwrap().contains_key("/home/failed"));
    assert_eq!(
        f.sftp.read_document(&original.path).await.unwrap().bytes,
        original.bytes
    );
    f.sftp.list(".").await.unwrap();
    assert_eq!(f.shared.opens.load(Ordering::SeqCst), 1);
}

async fn wait_for_cleanup(f: &Fixture) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if !f
                .shared
                .nodes
                .lock()
                .unwrap()
                .keys()
                .any(|p| p.contains(".shelly-"))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn cancelling_full_request_windows_cleans_both_ends_and_keeps_session_usable() {
    let network = Arc::new(Network::default());
    let f = fixture(
        Shared {
            network: Some(network.clone()),
            ..Default::default()
        },
        false,
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    let target = dir.path().join("target");
    let bytes = vec![3; 4 * 1024 * 1024];
    std::fs::write(&source, &bytes).unwrap();
    for upload in [true, false] {
        f.shared
            .nodes
            .lock()
            .unwrap()
            .insert("/home/source".into(), Node::file(&bytes));
        let cancel = tokio_util::sync::CancellationToken::new();
        let progress = |done, _| {
            if done > 0 {
                cancel.cancel();
            }
        };
        let transfer = async {
            if upload {
                f.sftp.upload(&source, "/home/cancelled", progress).await
            } else {
                f.sftp.download("/home/source", &target, progress).await
            }
        };
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {},
            result = transfer => panic!("completed before cancel: {result:?}"),
        }
        wait_for_cleanup(&f).await;
        assert!(
            !f.shared
                .nodes
                .lock()
                .unwrap()
                .contains_key("/home/cancelled")
        );
        assert!(!target.exists());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        // Let late replies arrive before reusing the cached SFTP channel.
        tokio::time::sleep(Duration::from_millis(160)).await;
        f.sftp.list(".").await.unwrap();
        assert_eq!(f.shared.opens.load(Ordering::SeqCst), 1);
    }
    assert!(
        network
            .max_active
            .iter()
            .all(|max| max.load(Ordering::SeqCst) > 1)
    );
}
