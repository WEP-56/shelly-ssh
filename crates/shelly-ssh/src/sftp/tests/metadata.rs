use super::*;
use shelly_domain::RemoteMetadata;
use std::sync::atomic::AtomicBool;

pub(super) struct Server {
    pub calls: AtomicUsize,
    pub fail_prepare: AtomicBool,
    pub response: Vec<u8>,
    pub status: Option<u32>,
    pub sudo_prompt: bool,
    pub fail_verify: bool,
    pub hang: bool,
    pub closed: AtomicBool,
}
impl Default for Server {
    fn default() -> Self {
        let stamp = RemoteMetadata {
            fingerprint: "a".repeat(64),
            attributes: "b".repeat(64),
            hard_links: 1,
        };
        Self {
            calls: AtomicUsize::new(0),
            fail_prepare: AtomicBool::new(false),
            response: serde_json::to_vec(&serde_json::json!({"ok":true,"stamp":stamp})).unwrap(),
            status: Some(0),
            sudo_prompt: false,
            fail_verify: false,
            hang: false,
            closed: AtomicBool::new(false),
        }
    }
}

pub(super) async fn serve(
    behavior: Arc<Server>,
    command: &str,
    mut channel: Channel<server::Msg>,
    session: &mut server::Session,
) -> Result<()> {
    let call = behavior.calls.fetch_add(1, Ordering::SeqCst) + 1;
    let id = channel.id();
    session.channel_success(id)?;
    let response = if (behavior.fail_verify && call == 3)
        || (behavior.fail_prepare.load(Ordering::SeqCst) && command.contains("\"op\":\"prepare\""))
    {
        br#"{"ok":false,"reason":"conflict"}"#.to_vec()
    } else {
        behavior.response.clone()
    };
    let prompt = if behavior.sudo_prompt {
        let start = command
            .find("SHELLY-META-SUDO-")
            .expect("sudo metadata command");
        let end = start + command[start..].find(':').unwrap() + 1;
        Some(command[start..end].to_owned())
    } else {
        None
    };
    tokio::spawn(async move {
        if behavior.hang {
            while let Some(message) = channel.wait().await {
                if matches!(message, ChannelMsg::Close) {
                    break;
                }
            }
            behavior.closed.store(true, Ordering::SeqCst);
            return;
        }
        if let Some(prompt) = prompt {
            channel
                .extended_data(1, &prompt.as_bytes()[..12])
                .await
                .unwrap();
            channel
                .extended_data(1, &prompt.as_bytes()[12..])
                .await
                .unwrap();
            let mut password = Vec::new();
            while let Some(message) = channel.wait().await {
                if let ChannelMsg::Data { data } = message {
                    password.extend_from_slice(&data);
                    if password.ends_with(b"\n") {
                        break;
                    }
                }
            }
            assert_eq!(password, b"sudo-test\n");
        }
        channel.data(response.as_slice()).await.unwrap();
        if let Some(status) = behavior.status {
            channel.exit_status(status).await.unwrap();
        }
        channel.eof().await.unwrap();
        channel.close().await.unwrap();
    });
    Ok(())
}

#[tokio::test]
async fn metadata_failure_after_commit_reports_published_state_and_cancel_closes_exec() {
    let behavior = Arc::new(Server {
        fail_verify: true,
        ..Default::default()
    });
    let mut f = fixture(
        Shared {
            metadata: Some(behavior),
            ..Default::default()
        },
        false,
    )
    .await;
    f.sftp.preserve_metadata = true;
    let doc = f.sftp.read_document("/home/a '中.sh").await.unwrap();
    let error = f
        .sftp
        .save_document(&doc, b"already published")
        .await
        .unwrap_err();
    assert!(
        !error.is::<SaveConflict>(),
        "must not report the published save as refused"
    );
    assert!(error.to_string().contains("已替换文件"));
    assert_eq!(
        f.shared.nodes.lock().unwrap()["/home/a '中.sh"].bytes,
        b"already published"
    );
    let behavior = Arc::new(Server {
        hang: true,
        ..Default::default()
    });
    let mut f = fixture(
        Shared {
            metadata: Some(behavior.clone()),
            ..Default::default()
        },
        false,
    )
    .await;
    f.sftp.preserve_metadata = true;
    assert!(
        tokio::time::timeout(
            Duration::from_millis(150),
            f.sftp.read_document("/home/a '中.sh")
        )
        .await
        .is_err()
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        while !behavior.closed.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(behavior.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        f.shared.nodes.lock().unwrap()["/home/a '中.sh"].bytes,
        b"echo hello\n"
    );
}

#[tokio::test]
async fn metadata_protocol_checks_before_publish_and_never_replays_failed_checks() {
    let behavior = Arc::new(Server::default());
    let mut f = fixture(
        Shared {
            metadata: Some(behavior.clone()),
            ..Default::default()
        },
        false,
    )
    .await;
    f.sftp.preserve_metadata = true;
    let original = f.sftp.read_document("/home/a '中.sh").await.unwrap();
    assert!(original.metadata.is_some());
    let saved = f.sftp.save_document(&original, b"updated").await.unwrap();
    assert_eq!(saved.bytes, b"updated");
    assert_eq!(
        behavior.calls.load(Ordering::SeqCst),
        3,
        "open, prepare, verify"
    );
    behavior.fail_prepare.store(true, Ordering::SeqCst);
    let error = f
        .sftp
        .save_document(&saved, b"must not publish")
        .await
        .unwrap_err();
    assert!(error.is::<SaveConflict>(), "{error:#}");
    assert_eq!(behavior.calls.load(Ordering::SeqCst), 4);
    assert_eq!(
        f.shared.nodes.lock().unwrap()["/home/a '中.sh"].bytes,
        b"updated"
    );
    tokio::time::timeout(Duration::from_secs(2), async {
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
    let mut shell = f.session.open_shell(80, 24).await.unwrap();
    shell.channel.data(&b"still alive"[..]).await.unwrap();
    let reply = tokio::time::timeout(Duration::from_secs(2), shell.channel.wait())
        .await
        .unwrap();
    assert!(matches!(reply, Some(ChannelMsg::Data { .. })));
}

#[tokio::test]
async fn metadata_protocol_rejects_unconfirmed_oversized_or_malformed_replies() {
    for behavior in [
        Server {
            status: None,
            ..Default::default()
        },
        Server {
            status: Some(127),
            ..Default::default()
        },
        Server {
            response: b"not json".to_vec(),
            ..Default::default()
        },
        Server {
            response: vec![b'x'; 20 * 1024],
            ..Default::default()
        },
        Server {
            response:
                br#"{"ok":true,"stamp":{"fingerprint":"abc","attributes":"def","hard_links":1}}"#
                    .to_vec(),
            ..Default::default()
        },
    ] {
        let behavior = Arc::new(behavior);
        let mut f = fixture(
            Shared {
                metadata: Some(behavior.clone()),
                ..Default::default()
            },
            false,
        )
        .await;
        f.sftp.preserve_metadata = true;
        assert!(f.sftp.read_document("/home/a '中.sh").await.is_err());
        assert_eq!(behavior.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            f.shared.nodes.lock().unwrap()["/home/a '中.sh"].bytes,
            b"echo hello\n"
        );
    }
}

#[tokio::test]
async fn metadata_sudo_supports_fragmented_prompts_and_missing_snapshots_block_saves() {
    let behavior = Arc::new(Server {
        sudo_prompt: true,
        ..Default::default()
    });
    let mut f = fixture(
        Shared {
            metadata: Some(behavior),
            ..Default::default()
        },
        true,
    )
    .await;
    let original = f.sftp.read_document("/home/a '中.sh").await.unwrap();
    f.sftp.preserve_metadata = true;
    assert!(f.sftp.save_document(&original, b"no stamp").await.is_err());
    let mut original = f.sftp.read_document("/home/a '中.sh").await.unwrap();
    let saved = f
        .sftp
        .save_document(&original, b"sudo update")
        .await
        .unwrap();
    assert_eq!(saved.bytes, b"sudo update");
    original.metadata.as_mut().unwrap().hard_links = 2;
    assert!(f.sftp.save_document(&original, b"hard link").await.is_err());
    assert_eq!(
        f.shared.nodes.lock().unwrap()["/home/a '中.sh"].bytes,
        b"sudo update"
    );
}
