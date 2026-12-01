//! A loopback TCP relay injects transport loss without changing machine networking.
use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Forward,
    Blackhole,
    Cut,
}

struct Link {
    mode: tokio::sync::watch::Sender<Mode>,
    dropped: AtomicUsize,
    active: AtomicUsize,
}

pub(super) struct Proxy {
    pub port: u16,
    link: Arc<Link>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.task.abort(); // Its JoinSet also aborts the owned relay connections.
    }
}

impl Proxy {
    pub async fn new(server: std::net::SocketAddr) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (mode, _) = tokio::sync::watch::channel(Mode::Forward);
        let link = Arc::new(Link {
            mode,
            dropped: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
        });
        let state = link.clone();
        let task = tokio::spawn(async move {
            let mut connections = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let Ok((client, _)) = accepted else { break };
                        let state = state.clone();
                        connections.spawn(async move {
                            let Ok(server) = tokio::net::TcpStream::connect(server).await else { return };
                            client.set_nodelay(true).unwrap();
                            server.set_nodelay(true).unwrap();
                            state.active.fetch_add(1, Ordering::SeqCst);
                            let _active = Active(state.clone());
                            let (cr, cw) = client.into_split();
                            let (sr, sw) = server.into_split();
                            tokio::select! {
                                _ = pump(cr, sw, state.clone()) => {},
                                _ = pump(sr, cw, state) => {},
                            }
                        });
                    }
                    _ = connections.join_next(), if !connections.is_empty() => {}
                }
            }
        });
        Self { port, link, task }
    }

    fn set(&self, mode: Mode) {
        self.link.mode.send_replace(mode);
    }
}

struct Active(Arc<Link>);
impl Drop for Active {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

async fn pump(
    mut source: tokio::net::tcp::OwnedReadHalf,
    mut target: tokio::net::tcp::OwnedWriteHalf,
    link: Arc<Link>,
) {
    let mut mode = link.mode.subscribe();
    let mut bytes = [0; 16 * 1024];
    loop {
        if *mode.borrow_and_update() == Mode::Cut {
            return;
        }
        let read = tokio::select! {
            result = source.read(&mut bytes) => result,
            changed = mode.changed() => { if changed.is_err() { return; } continue; }
        };
        let Ok(n) = read else { return };
        if n == 0 {
            return;
        }
        if *mode.borrow() != Mode::Forward {
            link.dropped.fetch_add(n, Ordering::SeqCst);
        } else if target.write_all(&bytes[..n]).await.is_err() {
            return;
        }
    }
}

impl Fixture {
    async fn list(&self) {
        assert!(
            self.control
                .files(crate::files::FileCommand::List(".".into()))
        );
        self.wait_event(|event| {
            matches!(
                event,
                Event::Files(crate::files::FileEvent::Listed { result: Ok(_), .. })
            )
        })
        .await;
    }

    async fn reconnect(&mut self) {
        self.control = SessionControl::start(
            "test".into(),
            self.control.generation + 1,
            self.host.clone(),
            vec![],
            self.vault.clone(),
            self.events.clone(),
        );
        self.wait_state(false, 1, ConnectionState::Connected).await;
    }

    async fn disconnected(&self) {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                while let Ok(envelope) = self.rx.try_recv() {
                    if envelope.generation == self.control.generation
                        && matches!(envelope.event, Event::Disconnected)
                    {
                        return;
                    }
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("network loss must stop the session within the configured keepalive bound");
    }
}

#[tokio::test]
async fn cut_and_blackholed_connections_stop_work_and_reconnect_with_fresh_panes() {
    for mode in [Mode::Cut, Mode::Blackhole] {
        let mut fixture = fixture_configured(true).await;
        fixture.control.split(true);
        fixture
            .wait_state(true, 2, ConnectionState::Connected)
            .await;
        fixture.echo(false, "old-primary").await;
        fixture.echo(true, "old-secondary").await;
        fixture.list().await;
        fixture.proxy.as_ref().unwrap().set(mode);
        // These requests are now in flight on the failed link, not a clean
        // server-sent Disconnect. They must be cancelled when the transport ends.
        let input_accepted = fixture
            .control
            .terminal(false)
            .input(b"never-replay-me".to_vec());
        let request_accepted = fixture
            .control
            .files(crate::files::FileCommand::List(".".into()));
        if mode == Mode::Blackhole {
            assert!(
                input_accepted && request_accepted,
                "in-flight work must be queued before keepalive detects the silent peer"
            );
        }
        fixture.disconnected().await;
        assert!(!fixture.control.restart(false));
        assert!(!fixture.control.restart(true));
        assert!(
            !fixture
                .control
                .terminal(false)
                .input(b"stale-primary".to_vec())
        );
        assert!(
            !fixture
                .control
                .terminal(true)
                .input(b"stale-secondary".to_vec())
        );
        assert!(
            !fixture
                .control
                .files(crate::files::FileCommand::List(".".into()))
        );
        if mode == Mode::Blackhole {
            assert!(
                fixture
                    .proxy
                    .as_ref()
                    .unwrap()
                    .link
                    .dropped
                    .load(Ordering::SeqCst)
                    > 0
            );
        }
        wait_until(|| {
            fixture
                .proxy
                .as_ref()
                .unwrap()
                .link
                .active
                .load(Ordering::SeqCst)
                == 0
        })
        .await;
        fixture.proxy.as_ref().unwrap().set(Mode::Forward);
        fixture.reconnect().await;
        fixture.control.split(true);
        fixture
            .wait_state(true, 2, ConnectionState::Connected)
            .await;
        fixture.echo(false, "new-primary").await;
        fixture.echo(true, "new-secondary").await;
        fixture.list().await;
        for engine in [&fixture.control.primary, &fixture.control.secondary] {
            let text: String = engine
                .snapshot()
                .cells
                .iter()
                .map(|cell| cell.cell.c)
                .collect();
            for stale in [
                "old-primary",
                "old-secondary",
                "never-replay-me",
                "stale-primary",
                "stale-secondary",
            ] {
                assert!(
                    !text.contains(stale),
                    "reconnected PTYs must not receive old buffered input"
                );
            }
        }
        assert_eq!(fixture.seen.connections.load(Ordering::SeqCst), 2);
        assert_eq!(fixture.seen.subsystems.load(Ordering::SeqCst), 2);
    }
}
