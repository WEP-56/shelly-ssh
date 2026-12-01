use super::*;
use russh::{
    Channel, ChannelId,
    keys::{Algorithm, PrivateKey},
    server::{self, Auth, Server as _},
};
use russh_sftp::protocol::{File, Handle, Name, Status, StatusCode};
use std::{
    collections::{HashMap, HashSet},
    sync::atomic::AtomicUsize,
};

mod network;

#[derive(Clone, Default)]
struct Seen {
    connections: Arc<AtomicUsize>,
    ptys: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
    subsystems: Arc<AtomicUsize>,
    hold: Arc<AtomicBool>,
    release: Arc<tokio::sync::Notify>,
    handles: Arc<std::sync::Mutex<Vec<server::Handle>>>,
    opens: Arc<AtomicUsize>,
    hold_open: Arc<AtomicBool>,
    release_open: Arc<tokio::sync::Notify>,
}
struct Sshd {
    seen: Seen,
    channels: HashMap<ChannelId, Channel<server::Msg>>,
    shells: HashSet<ChannelId>,
}
impl server::Server for Sshd {
    type Handler = Self;
    fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Self {
        self.seen.connections.fetch_add(1, Ordering::SeqCst);
        Self {
            seen: self.seen.clone(),
            channels: Default::default(),
            shells: Default::default(),
        }
    }
}
impl server::Handler for Sshd {
    type Error = anyhow::Error;
    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth> {
        Ok(Auth::Accept)
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<server::Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut server::Session,
    ) -> Result<()> {
        self.channels.insert(channel.id(), channel);
        self.seen.opens.fetch_add(1, Ordering::SeqCst);
        if self.seen.hold_open.load(Ordering::SeqCst) {
            let release = self.seen.release_open.clone();
            tokio::spawn(async move {
                release.notified().await;
                reply.accept().await;
            });
        } else {
            reply.accept().await;
        }
        Ok(())
    }
    async fn pty_request(
        &mut self,
        id: ChannelId,
        _: &str,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: &[(russh::Pty, u32)],
        session: &mut server::Session,
    ) -> Result<()> {
        self.seen.ptys.fetch_add(1, Ordering::SeqCst);
        if self.seen.hold.load(Ordering::SeqCst) {
            let handle = session.handle();
            let release = self.seen.release.clone();
            tokio::spawn(async move {
                release.notified().await;
                let _ = handle.channel_success(id).await;
            });
        } else {
            session.channel_success(id)?;
        }
        Ok(())
    }
    async fn shell_request(&mut self, id: ChannelId, session: &mut server::Session) -> Result<()> {
        self.shells.insert(id);
        self.seen.handles.lock().unwrap().push(session.handle());
        session.channel_success(id)?;
        Ok(())
    }
    async fn data(
        &mut self,
        id: ChannelId,
        data: &[u8],
        session: &mut server::Session,
    ) -> Result<()> {
        if self.shells.contains(&id) {
            session.data(id, data.to_vec())?;
        }
        Ok(())
    }
    async fn channel_close(&mut self, id: ChannelId, _: &mut server::Session) -> Result<()> {
        self.channels.remove(&id);
        self.shells.remove(&id);
        self.seen.closed.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        _: &str,
        session: &mut server::Session,
    ) -> Result<()> {
        self.seen.subsystems.fetch_add(1, Ordering::SeqCst);
        session.channel_success(id)?;
        let channel = self.channels.remove(&id).unwrap();
        tokio::spawn(russh_sftp::server::run(
            channel.into_stream(),
            EmptyDirectory,
        ));
        Ok(())
    }
}
struct EmptyDirectory;
impl russh_sftp::server::Handler for EmptyDirectory {
    type Error = StatusCode;
    fn unimplemented(&self) -> StatusCode {
        StatusCode::OpUnsupported
    }
    async fn realpath(&mut self, id: u32, _: String) -> Result<Name, StatusCode> {
        Ok(Name {
            id,
            files: vec![File::dummy("/")],
        })
    }
    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, StatusCode> {
        Ok(Handle { id, handle: path })
    }
    async fn readdir(&mut self, _: u32, _: String) -> Result<Name, StatusCode> {
        Err(StatusCode::Eof)
    }
    async fn close(&mut self, id: u32, _: String) -> Result<Status, StatusCode> {
        Ok(Status {
            id,
            status_code: StatusCode::Ok,
            error_message: String::new(),
            language_tag: String::new(),
        })
    }
}
struct Fixture {
    task: tokio::task::JoinHandle<()>,
    seen: Seen,
    control: SessionControl,
    rx: mpsc::Receiver<Envelope>,
    host: HostProfile,
    vault: VaultStore,
    events: Events,
    proxy: Option<network::Proxy>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}
async fn fixture() -> Fixture {
    fixture_configured(false).await
}

async fn fixture_configured(with_proxy: bool) -> Fixture {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy = if with_proxy {
        Some(network::Proxy::new(listener.local_addr().unwrap()).await)
    } else {
        None
    };
    let mut host = HostProfile {
        alias: "test".into(),
        hostname: "127.0.0.1".into(),
        port: proxy
            .as_ref()
            .map_or(listener.local_addr().unwrap().port(), |p| p.port),
        username: "test".into(),
        auth_method: shelly_domain::AuthMethod::Password,
        ..Default::default()
    };
    if with_proxy {
        host.options.keepalive_interval_secs = 1;
        host.options.keepalive_max = 2;
    }
    let seen = Seen::default();
    let mut server = Sshd {
        seen: seen.clone(),
        channels: Default::default(),
        shells: Default::default(),
    };
    let config = Arc::new(server::Config {
        keys: vec![PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()],
        ..Default::default()
    });
    let task = tokio::spawn(async move {
        let _ = server.run_on_socket(config, &listener).await;
    });
    let (sender, rx) = mpsc::channel();
    let events = Events {
        sender,
        pending: Arc::new(AtomicBool::new(false)),
        wake: cpui::Waker::new(|| {}),
    };
    let vault = VaultStore::new_ephemeral();
    let control = SessionControl::start(
        "test".into(),
        7,
        host.clone(),
        vec![],
        vault.clone(),
        events.clone(),
    );
    let fixture = Fixture {
        task,
        seen,
        control,
        rx,
        host,
        vault,
        events,
        proxy,
    };
    fixture
        .wait_state(false, 1, ConnectionState::Connected)
        .await;
    fixture
}
impl Fixture {
    async fn wait_event(&self, mut predicate: impl FnMut(&Event) -> bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                while let Ok(envelope) = self.rx.try_recv() {
                    if envelope.generation != self.control.generation {
                        continue;
                    }
                    if predicate(&envelope.event) {
                        return;
                    }
                    match envelope.event {
                        Event::Prompt(UserPrompt::TrustHost { reply, .. }) => {
                            let _ = reply.send(true);
                        }
                        Event::Prompt(UserPrompt::Secret { reply, .. }) => {
                            let _ = reply.send(Some(zeroize::Zeroizing::new("test".into())));
                        }
                        Event::Error(error) | Event::PaneError { message: error, .. } => {
                            panic!("{error}")
                        }
                        _ => {}
                    }
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("backend event timeout");
    }
    async fn wait_state(&self, secondary: bool, epoch: u64, state: ConnectionState) {
        self.wait_event(|event|matches!(event,Event::State{secondary:s,epoch:e,state:t} if *s==secondary&&*e==epoch&&*t==state)).await;
    }
    async fn echo(&self, secondary: bool, text: &str) {
        assert!(
            self.control
                .terminal(secondary)
                .input(text.as_bytes().to_vec())
        );
        wait_until(|| {
            let engine = if secondary {
                &self.control.secondary
            } else {
                &self.control.primary
            };
            engine
                .snapshot()
                .cells
                .iter()
                .map(|c| c.cell.c)
                .collect::<String>()
                .contains(text)
        })
        .await;
    }
}
async fn wait_until(mut predicate: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !predicate() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn slow_split_cancellation_and_restart_keep_primary_and_sftp_alive() {
    let fixture = fixture().await;
    fixture.seen.hold.store(true, Ordering::SeqCst);
    assert!(fixture.control.split(true));
    wait_until(|| fixture.seen.ptys.load(Ordering::SeqCst) == 2).await;
    fixture.echo(false, "primary-during-handshake").await;
    assert!(
        fixture
            .control
            .files(crate::files::FileCommand::List(".".into()))
    );
    fixture
        .wait_event(|e| {
            matches!(
                e,
                Event::Files(crate::files::FileEvent::Listed { result: Ok(_), .. })
            )
        })
        .await;
    fixture.control.split(false);
    wait_until(|| fixture.seen.closed.load(Ordering::SeqCst) >= 1).await;
    fixture.seen.hold.store(false, Ordering::SeqCst);
    fixture.seen.release.notify_waiters();
    fixture.control.split(true);
    let epoch = fixture.control.pane_epoch(true);
    fixture
        .wait_state(true, epoch, ConnectionState::Connected)
        .await;
    fixture.echo(true, "secondary-one").await;
    assert!(fixture.control.restart(true));
    let epoch = fixture.control.pane_epoch(true);
    fixture
        .wait_state(true, epoch, ConnectionState::Connected)
        .await;
    fixture.echo(false, "primary-after-restart").await;
    fixture.echo(true, "secondary-two").await;
    fixture
        .control
        .files(crate::files::FileCommand::List(".".into()));
    fixture
        .wait_event(|e| {
            matches!(
                e,
                Event::Files(crate::files::FileEvent::Listed { result: Ok(_), .. })
            )
        })
        .await;
    assert_eq!(fixture.seen.connections.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.seen.subsystems.load(Ordering::SeqCst), 1);
    assert_eq!(fixture.seen.ptys.load(Ordering::SeqCst), 4);
}

#[tokio::test]
async fn transport_loss_closes_commands_and_reports_disconnection() {
    let fixture = fixture().await;
    let handle = fixture.seen.handles.lock().unwrap()[0].clone();
    handle
        .disconnect(
            russh::Disconnect::ByApplication,
            "fixture disconnect".into(),
            "en".into(),
        )
        .await
        .unwrap();
    fixture
        .wait_event(|event| matches!(event, Event::Disconnected))
        .await;
    assert!(!fixture.control.restart(false));
    assert!(
        !fixture
            .control
            .terminal(false)
            .input(b"after disconnect".to_vec())
    );
    assert!(
        !fixture
            .control
            .files(crate::files::FileCommand::List(".".into()))
    );
}

#[tokio::test]
async fn canceled_open_closes_the_channel_when_peer_confirms_late() {
    let fixture = fixture().await;
    fixture.seen.hold_open.store(true, Ordering::SeqCst);
    fixture.control.split(true);
    wait_until(|| fixture.seen.opens.load(Ordering::SeqCst) == 2).await;
    fixture.control.split(false);
    // Let the pane worker observe cancellation before the delayed peer response.
    tokio::time::sleep(Duration::from_millis(30)).await;
    fixture.echo(false, "primary-while-open-pending").await;
    fixture.seen.release_open.notify_waiters();
    wait_until(|| fixture.seen.closed.load(Ordering::SeqCst) == 1).await;
    assert_eq!(fixture.seen.ptys.load(Ordering::SeqCst), 1);
    fixture.echo(false, "primary-after-late-close").await;
    assert_eq!(fixture.seen.connections.load(Ordering::SeqCst), 1);
}
