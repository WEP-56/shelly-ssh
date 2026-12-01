//! Exercise local agent discovery, stream failure and real SSH signature verification.
use super::*;
use crate::connection_tests::{Fixture, fixture};
use russh::keys::{Algorithm, PrivateKey, agent::server::serve};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

struct TestAgent {
    incoming: tokio::sync::mpsc::Sender<std::io::Result<DuplexStream>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for TestAgent {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl TestAgent {
    async fn new(keys: &[&PrivateKey], locked: bool) -> Self {
        Self::with_policy(keys, locked, ()).await
    }

    async fn with_policy(
        keys: &[&PrivateKey],
        locked: bool,
        policy: impl russh::keys::agent::server::Agent + Sync,
    ) -> Self {
        let (incoming, rx) = tokio::sync::mpsc::channel(8);
        let agent = Self {
            incoming,
            task: tokio::spawn(async move {
                serve(tokio_stream::wrappers::ReceiverStream::new(rx), policy)
                    .await
                    .unwrap();
            }),
        };
        let mut admin = agent.connect().await;
        for key in keys {
            admin.add_identity(key, &[]).await.unwrap();
        }
        if locked {
            admin.lock(b"test-only-lock").await.unwrap();
        }
        agent
    }

    async fn connect(&self) -> DynamicAgent {
        let (client, server) = tokio::io::duplex(256 * 1024);
        self.incoming.send(Ok(server)).await.unwrap();
        AgentClient::connect(client).dynamic()
    }
}

#[derive(Clone)]
struct RefuseSigning;
impl russh::keys::agent::server::Agent for RefuseSigning {
    async fn confirm_request(&self, msg: russh::keys::agent::server::MessageType) -> bool {
        !matches!(msg, russh::keys::agent::server::MessageType::Sign)
    }
}

#[tokio::test]
async fn refused_signature_does_not_stick_ssh_authentication_before_next_agent() {
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let server = fixture(Some(key.public_key().clone()), false).await;
    let refusing = TestAgent::with_policy(&[&key], false, RefuseSigning).await;
    let working = TestAgent::new(&[&key], false).await;
    let mut handle = before_auth(&server).await;
    let error = authenticate_agent_candidates(
        &mut handle,
        &server.host,
        None,
        vec![("refusing", refusing.connect().await)],
        vec![],
    )
    .await
    .unwrap_err();
    assert!(format!("{error:#}").contains("签名失败"));
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 0);
    tokio::time::timeout(
        Duration::from_secs(3),
        authenticate_agent_candidates(
            &mut handle,
            &server.host,
            None,
            vec![
                ("refusing", refusing.connect().await),
                ("working", working.connect().await),
            ],
            vec![],
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 1);
    handle
        .disconnect(russh::Disconnect::ByApplication, "", "en")
        .await
        .unwrap();
}

async fn before_auth(server: &Fixture) -> Handle<SshHandler> {
    let interaction = Interaction::new(|prompt| match prompt {
        crate::interaction::UserPrompt::TrustHost { reply, .. } => {
            reply.send(true).unwrap();
        }
        _ => panic!("agent authentication must not ask for a password"),
    });
    client::connect(
        Arc::new(client::Config::default()),
        (server.host.hostname.as_str(), server.host.port),
        SshHandler {
            host: server.host.clone(),
            vault: VaultStore::new_ephemeral(),
            interaction,
        },
    )
    .await
    .unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Failure {
    BindTimeout,
    IdentitiesTimeout,
    PartialBind,
    OversizedIdentities,
}

struct BrokenAgent {
    agent: Option<DynamicAgent>,
    requests: Arc<Mutex<Vec<u8>>>,
    ended: Arc<AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for BrokenAgent {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn packet(stream: &mut DuplexStream) -> std::io::Result<Vec<u8>> {
    let len = stream.read_u32().await? as usize;
    assert!(len <= 256 * 1024);
    let mut bytes = vec![0; len];
    stream.read_exact(&mut bytes).await?;
    Ok(bytes)
}

fn broken(failure: Failure) -> BrokenAgent {
    let (client, mut peer) = tokio::io::duplex(256 * 1024);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorded = requests.clone();
    let ended = Arc::new(AtomicBool::new(false));
    let stopped = ended.clone();
    let task = tokio::spawn(async move {
        let bind = packet(&mut peer).await.unwrap();
        assert_eq!(bind[0], 27); // SSH_AGENTC_EXTENSION / session-bind
        recorded.lock().unwrap().push(bind[0]);
        match failure {
            Failure::BindTimeout => {}
            Failure::PartialBind => {
                peer.write_all(&[0, 0, 0, 5, 6]).await.unwrap();
                peer.shutdown().await.unwrap();
            }
            Failure::IdentitiesTimeout | Failure::OversizedIdentities => {
                // Legacy agents can reject the session-bind extension and still sign.
                peer.write_all(&[0, 0, 0, 1, 5]).await.unwrap();
                let identities = packet(&mut peer).await.unwrap();
                assert_eq!(identities, [11]);
                recorded.lock().unwrap().push(identities[0]);
                if matches!(failure, Failure::OversizedIdentities) {
                    peer.write_u32(256 * 1024 + 1).await.unwrap();
                }
            }
        }
        // Any further byte means a failed stream was reused; EOF proves it was discarded.
        let mut byte = [0];
        assert_eq!(
            peer.read(&mut byte).await.unwrap(),
            0,
            "failed agent received another request"
        );
        stopped.store(true, Ordering::SeqCst);
    });
    BrokenAgent {
        agent: Some(AgentClient::connect(client).dynamic()),
        requests,
        ended,
        task,
    }
}

#[tokio::test]
async fn failed_discovery_discards_stream_then_authenticates_with_next_agent() {
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let good = TestAgent::new(&[&key], false).await;
    let server = fixture(Some(key.public_key().clone()), false).await;
    for failure in [
        Failure::BindTimeout,
        Failure::IdentitiesTimeout,
        Failure::PartialBind,
        Failure::OversizedIdentities,
    ] {
        let mut handle = before_auth(&server).await;
        let mut bad = broken(failure);
        let started = tokio::time::Instant::now();
        tokio::time::timeout(
            Duration::from_secs(5),
            authenticate_agent_candidates(
                &mut handle,
                &server.host,
                None,
                vec![
                    ("broken", bad.agent.take().unwrap()),
                    ("working", good.connect().await),
                ],
                vec![],
            ),
        )
        .await
        .expect("agent fallback exceeded discovery bound")
        .unwrap();
        if matches!(failure, Failure::BindTimeout | Failure::IdentitiesTimeout) {
            assert!(started.elapsed() >= Duration::from_secs(2));
        }
        tokio::time::timeout(Duration::from_secs(1), async {
            while !bad.ended.load(Ordering::SeqCst) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            *bad.requests.lock().unwrap(),
            if matches!(failure, Failure::BindTimeout | Failure::PartialBind) {
                vec![27]
            } else {
                vec![27, 11]
            }
        );
        handle
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await
            .unwrap();
    }
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn empty_locked_and_filtered_agents_report_distinct_failures_without_authenticating() {
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let other = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let server = fixture(Some(key.public_key().clone()), false).await;
    for (keys, locked, allowed, expected) in [
        (Vec::new(), false, None, "未提供可用密钥"),
        (vec![&key], true, None, "未提供可用密钥"),
        (
            vec![&key],
            false,
            Some(vec![other.public_key().clone()]),
            "IdentityFile",
        ),
    ] {
        let agent = TestAgent::new(&keys, locked).await;
        let mut handle = before_auth(&server).await;
        let error = authenticate_agent_candidates(
            &mut handle,
            &server.host,
            allowed.as_deref(),
            vec![("fixture", agent.connect().await)],
            vec![],
        )
        .await
        .unwrap_err();
        assert!(format!("{error:#}").contains(expected), "{error:#}");
        handle
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await
            .unwrap();
    }
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn agent_signature_authentication_supports_ed25519_ecdsa_and_rsa() {
    use russh::keys::ssh_key::EcdsaCurve;
    for algorithm in [
        Algorithm::Ed25519,
        Algorithm::Ecdsa {
            curve: EcdsaCurve::NistP256,
        },
        Algorithm::Rsa { hash: None },
    ] {
        let key = PrivateKey::random(&mut rand::rng(), algorithm).unwrap();
        let server = fixture(Some(key.public_key().clone()), false).await;
        let agent = TestAgent::new(&[&key], false).await;
        let mut handle = before_auth(&server).await;
        authenticate_agent_candidates(
            &mut handle,
            &server.host,
            Some(std::slice::from_ref(key.public_key())),
            vec![("fixture", agent.connect().await)],
            vec![],
        )
        .await
        .unwrap();
        assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 1);
        let session = SshSession {
            handle: Arc::new(handle),
            jumps: Vec::new(),
        };
        let mut shell = session.open_shell(80, 24).await.unwrap();
        shell
            .channel
            .data(b"agent-signed\r".as_slice())
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            let mut data = Vec::new();
            while let Some(message) = shell.channel.wait().await {
                if let ChannelMsg::Data { data: bytes } = message {
                    data.extend_from_slice(&bytes);
                    if data.windows(12).any(|v| v == b"agent-signed") {
                        return;
                    }
                }
            }
            panic!("authenticated shell closed before echo");
        })
        .await
        .unwrap();
        shell.channel.close().await.unwrap();
        session.disconnect().await;
    }
}

#[cfg(windows)]
#[tokio::test]
async fn explicit_unresponsive_named_pipe_reports_agent_error_before_ssh_timeout() {
    use tokio::net::windows::named_pipe::ServerOptions;
    let pipe = format!(r"\\.\pipe\shelly-stalled-agent-{}", uuid::Uuid::new_v4());
    let listener = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&pipe)
        .unwrap();
    let accepted = Arc::new(AtomicBool::new(false));
    let seen = accepted.clone();
    let task = tokio::spawn(async move {
        listener.connect().await.unwrap();
        seen.store(true, Ordering::SeqCst);
        let mut reader = listener;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.unwrap();
    });
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let mut server = fixture(Some(key.public_key().clone()), false).await;
    server.host.auth_method = AuthMethod::SshAgent;
    server.host.options.agent_socket = Some(pipe);
    server.host.options.connect_timeout_secs = 10;
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        SshSession::connect(
            &server.host,
            &[],
            VaultStore::new_ephemeral(),
            Interaction::new(|prompt| {
                if let crate::interaction::UserPrompt::TrustHost { reply, .. } = prompt {
                    let _ = reply.send(true);
                } else {
                    panic!("unexpected secret prompt")
                }
            }),
        ),
    )
    .await
    .expect("local agent should fail before the overall SSH timeout");
    let error = result.err().expect("silent agent cannot authenticate");
    assert!(format!("{error:#}").contains("Agent 密钥读取超时"));
    assert!(accepted.load(Ordering::SeqCst));
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 0);
    tokio::time::timeout(Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap();
}
