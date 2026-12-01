use crate::{
    bridge::{ShellOutput, SshBridge},
    connection::{SshSession, connection_chain},
    interaction::{Interaction, UserPrompt},
};
use russh::{
    Channel, ChannelId, Pty,
    keys::{Algorithm, PrivateKey, PublicKey},
    server::{self, Auth, Server, Session},
};
use shelly_domain::{AuthMethod, CredentialRefs, HostKey, HostProfile, RouteConfig};
use shelly_vault::{SecretKind, VaultStore, Zeroizing};
use std::{
    collections::HashSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

#[derive(Clone, Default)]
pub(crate) struct Seen {
    connections: Arc<AtomicUsize>,
    pub(crate) authentications: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
    sizes: Arc<Mutex<Vec<(u32, u32)>>>,
}

#[derive(Clone)]
struct Sshd {
    seen: Seen,
    key: Option<PublicKey>,
    reject_pty: bool,
    channels: Arc<Mutex<HashSet<ChannelId>>>,
}

impl server::Server for Sshd {
    type Handler = Self;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
        self.seen.connections.fetch_add(1, Ordering::SeqCst);
        Self {
            channels: Arc::new(Mutex::new(HashSet::new())),
            ..self.clone()
        }
    }
}

impl server::Handler for Sshd {
    type Error = russh::Error;
    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.seen.authentications.fetch_add(1, Ordering::SeqCst);
        Ok(if user == "tester" && password == "test-password" {
            Auth::Accept
        } else {
            Auth::Reject {
                proceed_with_methods: None,
                partial_success: false,
            }
        })
    }
    async fn auth_publickey(
        &mut self,
        user: &str,
        key: server::VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        self.seen.authentications.fetch_add(1, Ordering::SeqCst);
        Ok(
            if user == "tester" && self.key.as_ref() == Some(key.public_key) {
                Auth::Accept
            } else {
                Auth::Reject {
                    proceed_with_methods: None,
                    partial_success: false,
                }
            },
        )
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.lock().unwrap().insert(channel.id());
        reply.accept().await;
        Ok(())
    }
    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &[(Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.reject_pty {
            session.channel_failure(id)?;
        } else {
            self.seen.sizes.lock().unwrap().push((cols, rows));
            session.channel_success(id)?;
        }
        Ok(())
    }
    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        session.data(id, b"ready\r\n".to_vec())?;
        Ok(())
    }
    async fn window_change_request(
        &mut self,
        _: ChannelId,
        cols: u32,
        rows: u32,
        _: u32,
        _: u32,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.seen.sizes.lock().unwrap().push((cols, rows));
        Ok(())
    }
    async fn data(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.channels.lock().unwrap().contains(&id) {
            session.data(id, data.to_vec())?;
        }
        Ok(())
    }
    async fn channel_close(&mut self, id: ChannelId, _: &mut Session) -> Result<(), Self::Error> {
        if self.channels.lock().unwrap().remove(&id) {
            self.seen.closed.fetch_add(1, Ordering::SeqCst);
        }
        Ok(())
    }
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: Channel<server::Msg>,
        host: &str,
        port: u32,
        _: &str,
        _: u32,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        let mut tcp = tokio::net::TcpStream::connect((host, port as u16)).await?;
        reply.accept().await;
        tokio::spawn(async move {
            let _ = tokio::io::copy_bidirectional(&mut channel.into_stream(), &mut tcp).await;
        });
        Ok(())
    }
}

pub(crate) struct Fixture {
    pub(crate) host: HostProfile,
    pub(crate) seen: Seen,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(crate) async fn fixture(key: Option<PublicKey>, reject_pty: bool) -> Fixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = HostProfile {
        alias: "local-test-server".into(),
        hostname: "127.0.0.1".into(),
        port: listener.local_addr().unwrap().port(),
        username: "tester".into(),
        auth_method: AuthMethod::Password,
        ..HostProfile::default()
    };
    let seen = Seen::default();
    let mut server = Sshd {
        seen: seen.clone(),
        key,
        reject_pty,
        channels: Default::default(),
    };
    let config = Arc::new(server::Config {
        keys: vec![PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()],
        auth_rejection_time: Duration::from_millis(1),
        ..Default::default()
    });
    let task = tokio::spawn(async move {
        let _ = server.run_on_socket(config, &listener).await;
    });
    Fixture { host, seen, task }
}

fn interactions(accept: bool, count: Arc<AtomicUsize>) -> Interaction {
    Interaction::new(move |prompt| match prompt {
        UserPrompt::TrustHost { reply, .. } => {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = reply.send(accept);
        }
        UserPrompt::Secret { reply, .. } => {
            let _ = reply.send(Some(Zeroizing::new("test-password".into())));
        }
        UserPrompt::Keyboard { reply, .. } => {
            let _ = reply.send(None);
        }
    })
}

async fn until(check: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

async fn receive(rx: &mut tokio::sync::mpsc::Receiver<ShellOutput>, expected: &[u8]) {
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut bytes = Vec::new();
        while let Some(output) = rx.recv().await {
            if let ShellOutput::Data(data) = output {
                bytes.extend(data);
                if bytes
                    .windows(expected.len())
                    .any(|window| window == expected)
                {
                    return;
                }
            }
        }
        panic!("closed before expected bytes");
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn password_split_resize_and_closing_one_channel_keep_the_other_alive() {
    let server = fixture(None, false).await;
    let count = Arc::new(AtomicUsize::new(0));
    let session = SshSession::connect(
        &server.host,
        &[],
        VaultStore::new_ephemeral(),
        interactions(true, count.clone()),
    )
    .await
    .unwrap();
    let (primary, mut out) = SshBridge::spawn(
        session.handle.clone(),
        session.open_shell(80, 24).await.unwrap(),
        80,
        24,
    );
    let (split, mut split_out) = SshBridge::spawn(
        session.handle.clone(),
        session.open_shell(40, 24).await.unwrap(),
        40,
        24,
    );
    receive(&mut out, b"ready").await;
    receive(&mut split_out, b"ready").await;
    primary
        .input
        .send("你好\r".as_bytes().to_vec())
        .await
        .unwrap();
    receive(&mut out, "你好\r".as_bytes()).await;
    primary.size.send((100, 30)).unwrap();
    until(|| server.seen.sizes.lock().unwrap().contains(&(100, 30))).await;
    drop(split);
    until(|| server.seen.closed.load(Ordering::SeqCst) == 1).await;
    primary.input.send(b"still-alive".to_vec()).await.unwrap();
    receive(&mut out, b"still-alive").await;
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 1);
    assert_eq!(server.seen.connections.load(Ordering::SeqCst), 1);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    drop(primary);
    session.disconnect().await;
}

#[tokio::test]
async fn paste_larger_than_ssh_window_is_echoed_in_full_without_blocking_another_shell() {
    let server = fixture(None, false).await;
    let session = SshSession::connect(
        &server.host,
        &[],
        VaultStore::new_ephemeral(),
        interactions(true, Arc::new(AtomicUsize::new(0))),
    )
    .await
    .unwrap();
    let (primary, mut output) = SshBridge::spawn(
        session.handle.clone(),
        session.open_shell(80, 24).await.unwrap(),
        80,
        24,
    );
    let (secondary, mut second_output) = SshBridge::spawn(
        session.handle.clone(),
        session.open_shell(80, 24).await.unwrap(),
        80,
        24,
    );
    receive(&mut output, b"ready\r\n").await;
    receive(&mut second_output, b"ready\r\n").await;
    let payload: Vec<u8> = (0..4 * 1024 * 1024)
        .map(|i| b'a' + (i % 26) as u8)
        .collect();
    primary.input.send(payload.clone()).await.unwrap();
    let large = async {
        let mut received = Vec::new();
        while received.len() < payload.len() {
            match output.recv().await {
                Some(ShellOutput::Data(data)) => received.extend(data),
                other => panic!("unexpected output: {other:?}"),
            }
        }
        assert_eq!(received, payload);
    };
    let other_shell = async {
        for _ in 0..8 {
            secondary.input.send(b"interactive".to_vec()).await.unwrap();
            receive(&mut second_output, b"interactive").await;
        }
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(large, other_shell);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn rejected_or_changed_host_keys_never_send_credentials() {
    let server = fixture(None, false).await;
    let vault = VaultStore::new_ephemeral();
    assert!(
        SshSession::connect(
            &server.host,
            &[],
            vault.clone(),
            interactions(false, Arc::default())
        )
        .await
        .is_err()
    );
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 0);
    vault
        .trust_host_key(HostKey {
            hostname: server.host.hostname.clone(),
            port: server.host.port,
            algorithm: "ssh-ed25519".into(),
            public_key: "wrong".into(),
            fingerprint: "SHA256:wrong".into(),
        })
        .await
        .unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let error = SshSession::connect(&server.host, &[], vault, interactions(true, count.clone()))
        .await
        .err()
        .unwrap();
    assert!(format!("{error:#}").contains("密钥已改变"));
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 0);
    assert_eq!(count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn private_key_from_vault_authenticates_and_known_host_does_not_prompt_again() {
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let mut server = fixture(Some(key.public_key().clone()), false).await;
    let vault = VaultStore::new_ephemeral();
    vault
        .put_secret(
            "private".into(),
            SecretKind::PrivateKey,
            Zeroizing::new(
                key.to_openssh(Default::default())
                    .unwrap()
                    .as_bytes()
                    .to_vec(),
            ),
        )
        .await
        .unwrap();
    server.host.auth_method = AuthMethod::PrivateKey;
    server.host.credentials = CredentialRefs {
        private_key: Some("private".into()),
        ..Default::default()
    };
    let count = Arc::new(AtomicUsize::new(0));
    for _ in 0..2 {
        let session = SshSession::connect(
            &server.host,
            &[],
            vault.clone(),
            interactions(true, count.clone()),
        )
        .await
        .unwrap();
        session.disconnect().await;
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn proxyjump_authenticates_each_hop_and_carries_the_target_shell() {
    let jump = fixture(None, false).await;
    let mut target = fixture(None, false).await;
    target.host.route = RouteConfig::ProxyJump {
        jump_host_id: jump.host.id.clone(),
    };
    let count = Arc::new(AtomicUsize::new(0));
    let session = SshSession::connect(
        &target.host,
        &[jump.host.clone()],
        VaultStore::new_ephemeral(),
        interactions(true, count.clone()),
    )
    .await
    .unwrap();
    let (bridge, mut output) = SshBridge::spawn(
        session.handle.clone(),
        session.open_shell(80, 24).await.unwrap(),
        80,
        24,
    );
    bridge.input.send(b"through-jump".to_vec()).await.unwrap();
    receive(&mut output, b"through-jump").await;
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(jump.seen.authentications.load(Ordering::SeqCst), 1);
    assert_eq!(target.seen.authentications.load(Ordering::SeqCst), 1);
    drop(bridge);
    session.disconnect().await;
}

#[tokio::test]
async fn rejected_pty_is_reported_before_shell_is_marked_connected() {
    let server = fixture(None, true).await;
    let session = SshSession::connect(
        &server.host,
        &[],
        VaultStore::new_ephemeral(),
        interactions(true, Arc::default()),
    )
    .await
    .unwrap();
    let error = session.open_shell(80, 24).await.err().unwrap();
    assert!(error.to_string().contains("PTY"));
    until(|| server.seen.closed.load(Ordering::SeqCst) == 1).await;
    session.disconnect().await;
}

#[test]
fn route_validation_rejects_cycles_and_missing_jumps_before_network_io() {
    let mut host = HostProfile::default();
    host.route = RouteConfig::ProxyJump {
        jump_host_id: host.id.clone(),
    };
    assert!(connection_chain(&host, &[host.clone()]).is_err());
    host.route = RouteConfig::ProxyJump {
        jump_host_id: "missing".into(),
    };
    assert!(connection_chain(&host, &[]).is_err());
}

#[tokio::test]
async fn encrypted_ecdsa_private_key_uses_the_stored_passphrase() {
    let key = PrivateKey::random(
        &mut rand::rng(),
        Algorithm::Ecdsa {
            curve: russh::keys::ssh_key::EcdsaCurve::NistP256,
        },
    )
    .unwrap();
    let mut server = fixture(Some(key.public_key().clone()), false).await;
    let encrypted = key.encrypt(&mut rand::rng(), "passphrase").unwrap();
    let vault = VaultStore::new_ephemeral();
    vault
        .put_secret(
            "key".into(),
            SecretKind::PrivateKey,
            Zeroizing::new(
                encrypted
                    .to_openssh(Default::default())
                    .unwrap()
                    .as_bytes()
                    .to_vec(),
            ),
        )
        .await
        .unwrap();
    vault
        .put_secret(
            "passphrase".into(),
            SecretKind::Passphrase,
            Zeroizing::new(b"passphrase".to_vec()),
        )
        .await
        .unwrap();
    server.host.auth_method = AuthMethod::PrivateKey;
    server.host.credentials = CredentialRefs {
        private_key: Some("key".into()),
        passphrase: Some("passphrase".into()),
        ..Default::default()
    };
    let session = SshSession::connect(&server.host, &[], vault, interactions(true, Arc::default()))
        .await
        .unwrap();
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 1);
    session.disconnect().await;
}

#[cfg(windows)]
#[tokio::test]
async fn windows_agent_named_pipe_signs_without_exporting_a_private_key_to_the_client() {
    use russh::keys::agent::{client::AgentClient, server::serve};
    use tokio::net::windows::named_pipe::ServerOptions;
    let pipe = format!(r"\\.\pipe\shelly-test-agent-{}", uuid::Uuid::new_v4());
    let mut listener = ServerOptions::new()
        .first_pipe_instance(true)
        .create(&pipe)
        .unwrap();
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    let task = tokio::spawn(serve(tokio_stream::wrappers::ReceiverStream::new(rx), ()));
    let listener_name = pipe.clone();
    let accept = tokio::spawn(async move {
        loop {
            listener.connect().await.unwrap();
            let next = ServerOptions::new().create(&listener_name).unwrap();
            if tx.send(Ok(listener)).await.is_err() {
                break;
            }
            listener = next;
        }
    });
    let key = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    let mut admin = AgentClient::connect_named_pipe(&pipe).await.unwrap();
    admin.add_identity(&key, &[]).await.unwrap();
    let mut server = fixture(Some(key.public_key().clone()), false).await;
    server.host.auth_method = AuthMethod::SshAgent;
    server.host.options.agent_socket = Some(pipe);
    let allowed_key = tempfile::tempdir().unwrap();
    let key_path = allowed_key.path().join("allowed.pub");
    std::fs::write(&key_path, key.public_key().to_openssh().unwrap()).unwrap();
    server.host.key_path = Some(key_path.to_string_lossy().into_owned());
    server.host.options.identities_only = true;
    let denied = PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap();
    std::fs::write(&key_path, denied.public_key().to_openssh().unwrap()).unwrap();
    assert!(
        SshSession::connect(
            &server.host,
            &[],
            VaultStore::new_ephemeral(),
            interactions(true, Arc::default())
        )
        .await
        .is_err()
    );
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 0);
    std::fs::write(&key_path, key.public_key().to_openssh().unwrap()).unwrap();
    let result = SshSession::connect(
        &server.host,
        &[],
        VaultStore::new_ephemeral(),
        interactions(true, Arc::default()),
    )
    .await;
    accept.abort();
    task.abort();
    let session = result.unwrap();
    assert_eq!(server.seen.authentications.load(Ordering::SeqCst), 1);
    session.disconnect().await;
}

#[tokio::test]
async fn socks5_routes_target_address_through_proxy() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut target = fixture(None, false).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let expected = target.host.port;
    let proxy = tokio::spawn(async move {
        let (mut client, _) = listener.accept().await.unwrap();
        let mut hello = [0; 2];
        client.read_exact(&mut hello).await.unwrap();
        assert_eq!(hello[0], 5);
        let mut methods = vec![0; hello[1] as usize];
        client.read_exact(&mut methods).await.unwrap();
        client.write_all(&[5, 0]).await.unwrap();
        let mut request = [0; 4];
        client.read_exact(&mut request).await.unwrap();
        assert_eq!(request[1], 1);
        match request[3] {
            1 => {
                let mut addr = [0; 4];
                client.read_exact(&mut addr).await.unwrap();
                assert_eq!(addr, [127, 0, 0, 1]);
            }
            3 => {
                let size = client.read_u8().await.unwrap();
                let mut addr = vec![0; size as usize];
                client.read_exact(&mut addr).await.unwrap();
                assert_eq!(addr, b"127.0.0.1");
            }
            _ => panic!("unexpected address"),
        }
        assert_eq!(client.read_u16().await.unwrap(), expected);
        let mut remote = tokio::net::TcpStream::connect(("127.0.0.1", expected))
            .await
            .unwrap();
        client
            .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
            .await
            .unwrap();
        let _ = tokio::io::copy_bidirectional(&mut client, &mut remote).await;
    });
    target.host.route = RouteConfig::Socks5 {
        host: "127.0.0.1".into(),
        port,
        username: None,
        password_secret_id: None,
    };
    let session = SshSession::connect(
        &target.host,
        &[],
        VaultStore::new_ephemeral(),
        interactions(true, Arc::default()),
    )
    .await
    .unwrap();
    let (bridge, mut output) = SshBridge::spawn(
        session.handle.clone(),
        session.open_shell(80, 24).await.unwrap(),
        80,
        24,
    );
    bridge.input.send(b"socks5".to_vec()).await.unwrap();
    receive(&mut output, b"socks5").await;
    drop(bridge);
    session.disconnect().await;
    proxy.abort();
}
