//! UI 拥有会话控制句柄；网络与解析在 Tokio，稀疏事件和合并唤醒回到 CPUI。
use anyhow::Result;
use shelly_domain::HostProfile;
use shelly_ssh::{
    bridge::{ShellOutput, SshBridge},
    connection::SshSession,
    interaction::{Interaction, UserPrompt},
};
use shelly_terminal::{
    ConnectionState,
    engine::{GridSize, SharedTerminal},
    live::{LiveTerminal, TerminalRequest},
};
use shelly_vault::VaultStore;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc as async_mpsc;
use tokio_util::sync::CancellationToken;

pub enum Event {
    StartupResult(Result<bool, String>),
    Files(crate::files::FileEvent),
    Prompt(UserPrompt),
    State {
        secondary: bool,
        epoch: u64,
        state: ConnectionState,
    },
    Disconnected,
    PaneError {
        secondary: bool,
        epoch: u64,
        message: String,
    },
    Error(String),
    Latency(u32),
    Imported(shelly_vault::ssh_config::ImportReport),
    HostPrepared(Box<HostProfile>),
    Notice(String),
}
pub struct Envelope {
    pub session_id: String,
    pub generation: u64,
    pub event: Event,
}

#[derive(Clone)]
pub struct Events {
    pub sender: mpsc::Sender<Envelope>,
    pub pending: Arc<AtomicBool>,
    pub wake: cpui::Waker,
}
impl Events {
    pub fn wake(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            self.wake.wake();
        }
    }
    pub fn send(&self, id: &str, generation: u64, event: Event) {
        let _ = self.sender.send(Envelope {
            session_id: id.into(),
            generation,
            event,
        });
        self.wake();
    }
}

#[derive(Clone, Copy)]
struct PaneIntent {
    enabled: bool,
    epoch: u64,
}
struct Input {
    epoch: u64,
    bytes: Vec<u8>,
}
struct PaneControl {
    intent: tokio::sync::watch::Sender<PaneIntent>,
    input: async_mpsc::Sender<Input>,
    size: tokio::sync::watch::Sender<GridSize>,
    ready: Arc<AtomicU64>,
}
struct PaneInbox {
    intent: tokio::sync::watch::Receiver<PaneIntent>,
    input: async_mpsc::Receiver<Input>,
    size: tokio::sync::watch::Receiver<GridSize>,
    ready: Arc<AtomicU64>,
}
impl PaneControl {
    fn new(enabled: bool) -> (Self, PaneInbox) {
        let (intent, intent_rx) = tokio::sync::watch::channel(PaneIntent { enabled, epoch: 1 });
        let (input, input_rx) = async_mpsc::channel(32);
        let (size, size_rx) = tokio::sync::watch::channel(GridSize::new(80, 24));
        let ready = Arc::new(AtomicU64::new(0));
        (
            Self {
                intent,
                input,
                size,
                ready: ready.clone(),
            },
            PaneInbox {
                intent: intent_rx,
                input: input_rx,
                size: size_rx,
                ready,
            },
        )
    }
    fn request(&self, enabled: bool) {
        self.ready.store(0, Ordering::Release);
        self.intent.send_modify(|state| {
            state.enabled = enabled;
            state.epoch += 1;
        });
    }
}

pub struct SessionControl {
    pub generation: u64,
    panes: [PaneControl; 2],
    files: async_mpsc::Sender<crate::files::FileCommand>,
    cancel: CancellationToken,
    connected: Arc<AtomicBool>,
    pub primary: SharedTerminal,
    pub secondary: SharedTerminal,
}
impl Drop for SessionControl {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
struct ResetFlag(Arc<AtomicBool>);
impl Drop for ResetFlag {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
struct ResetPane(Arc<AtomicU64>);
impl Drop for ResetPane {
    fn drop(&mut self) {
        self.0.store(0, Ordering::Release);
    }
}

impl SessionControl {
    pub fn start(
        id: String,
        generation: u64,
        host: HostProfile,
        hosts: Vec<HostProfile>,
        vault: VaultStore,
        events: Events,
    ) -> Self {
        let (primary_control, primary_inbox) = PaneControl::new(true);
        let (secondary_control, secondary_inbox) = PaneControl::new(false);
        let (files, file_rx) = async_mpsc::channel(64);
        let cancel = CancellationToken::new();
        let connected = Arc::new(AtomicBool::new(false));
        let primary = SharedTerminal::new(GridSize::new(80, 24));
        let secondary = SharedTerminal::new(GridSize::new(80, 24));
        let task_cancel = cancel.clone();
        let active = connected.clone();
        let engines = [primary.clone(), secondary.clone()];
        shelly_ssh::runtime().spawn(async move {
            let _reset = ResetFlag(active.clone());
            let result = run(
                &id,
                generation,
                host,
                hosts,
                vault,
                events.clone(),
                engines,
                [primary_inbox, secondary_inbox],
                file_rx,
                task_cancel.clone(),
                active,
            )
            .await;
            if !task_cancel.is_cancelled()
                && let Err(error) = result
            {
                events.send(&id, generation, Event::Error(format!("{error:#}")));
            }
            events.send(&id, generation, Event::Disconnected);
        });
        Self {
            generation,
            panes: [primary_control, secondary_control],
            files,
            cancel,
            connected,
            primary,
            secondary,
        }
    }
    pub fn terminal(&self, secondary: bool) -> LiveTerminal {
        let pane = &self.panes[usize::from(secondary)];
        let input = pane.input.clone();
        let size = pane.size.clone();
        let intent = pane.intent.clone();
        let ready = pane.ready.clone();
        let engine = if secondary {
            self.secondary.clone()
        } else {
            self.primary.clone()
        };
        LiveTerminal::new(engine, move |request| match request {
            TerminalRequest::Input(bytes) => {
                let epoch = intent.borrow().epoch;
                if ready.load(Ordering::Acquire) != epoch || bytes.len() > 8 * 1024 * 1024 {
                    return false;
                }
                input.try_send(Input { epoch, bytes }).is_ok()
            }
            TerminalRequest::Resize(value) => size.send(value).is_ok(),
        })
    }
    pub fn split(&self, enabled: bool) -> bool {
        if self.panes[1].intent.is_closed() {
            return false;
        }
        self.panes[1].request(enabled);
        true
    }
    /// Return false only when the SSH transport itself needs reconnecting.
    pub fn restart(&self, secondary: bool) -> bool {
        if !self.connected.load(Ordering::Acquire) {
            return false;
        }
        self.panes[usize::from(secondary)].request(true);
        true
    }
    pub fn pane_epoch(&self, secondary: bool) -> u64 {
        self.panes[usize::from(secondary)].intent.borrow().epoch
    }
    pub fn files(&self, command: crate::files::FileCommand) -> bool {
        self.files.try_send(command).is_ok()
    }
}

#[derive(Clone)]
struct PaneContext {
    id: String,
    generation: u64,
    secondary: bool,
    events: Events,
}
impl PaneContext {
    fn state(&self, epoch: u64, state: ConnectionState) {
        self.events.send(
            &self.id,
            self.generation,
            Event::State {
                secondary: self.secondary,
                epoch,
                state,
            },
        );
    }
    fn error(&self, epoch: u64, message: String) {
        self.events.send(
            &self.id,
            self.generation,
            Event::PaneError {
                secondary: self.secondary,
                epoch,
                message,
            },
        );
    }
}
async fn pane_worker(
    session: SshSession,
    engine: SharedTerminal,
    mut inbox: PaneInbox,
    ctx: PaneContext,
    cancel: CancellationToken,
) {
    let _reset = ResetPane(inbox.ready.clone());
    loop {
        let intent = *inbox.intent.borrow_and_update();
        if intent.enabled {
            ctx.state(intent.epoch, ConnectionState::Connecting);
            let result = tokio::select! {
                biased;
                _=cancel.cancelled()=>return,
                changed=inbox.intent.changed()=>{ if changed.is_err(){return;} continue; },
                result=pane_connection(&session,&engine,&mut inbox.input,&mut inbox.size,&inbox.ready,&ctx,intent.epoch)=>result,
            };
            inbox.ready.store(0, Ordering::Release);
            if let Err(error) = result {
                ctx.error(intent.epoch, format!("{error:#}"));
            }
            ctx.state(intent.epoch, ConnectionState::Disconnected);
        } else {
            inbox.ready.store(0, Ordering::Release);
        }
        tokio::select! {_=cancel.cancelled()=>return,changed=inbox.intent.changed()=>if changed.is_err(){return;}}
    }
}

async fn pane_connection(
    session: &SshSession,
    engine: &SharedTerminal,
    input: &mut async_mpsc::Receiver<Input>,
    size: &mut tokio::sync::watch::Receiver<GridSize>,
    ready: &Arc<AtomicU64>,
    ctx: &PaneContext,
    epoch: u64,
) -> Result<()> {
    let _reset = ResetPane(ready.clone());
    let initial = *size.borrow_and_update();
    let shell = session.open_shell(initial.cols, initial.rows).await?;
    engine.reset_shell();
    let (bridge, mut output) =
        SshBridge::spawn(session.handle.clone(), shell, initial.cols, initial.rows);
    // Resize can arrive while authentication or PTY setup is waiting. Always use the newest size.
    let current = *size.borrow_and_update();
    let _ = bridge.size.send((current.cols, current.rows));
    ready.store(epoch, Ordering::Release);
    ctx.state(epoch, ConnectionState::Connected);
    let send = async {
        loop {
            tokio::select! {
                packet=input.recv()=>match packet {
                    Some(packet) if packet.epoch==epoch=>bridge.input.send(packet.bytes).await.map_err(|_|anyhow::anyhow!("终端写入通道已关闭"))?,
                    Some(_)=>{},None=>return Ok::<(),anyhow::Error>(()),
                },
                changed=size.changed()=>{if changed.is_err(){return Ok(());}let current=*size.borrow_and_update();let _=bridge.size.send((current.cols,current.rows));}
            }
        }
    };
    let receive = async {
        while let Some(output) = output.recv().await {
            match output {
                ShellOutput::Data(data) => {
                    for chunk in data.chunks(16 * 1024) {
                        for reply in engine.feed(chunk) {
                            bridge
                                .input
                                .send(reply)
                                .await
                                .map_err(|_| anyhow::anyhow!("终端响应通道已关闭"))?;
                        }
                    }
                    ctx.events.wake();
                }
                ShellOutput::Exit(code) => {
                    if code != 0 {
                        ctx.error(epoch, format!("远端 Shell 退出码 {code}"));
                    }
                }
                ShellOutput::Error(message) => return Err(anyhow::anyhow!(message)),
                ShellOutput::Closed => break,
            }
        }
        Ok(())
    };
    tokio::select! {result=send=>result,result=receive=>result}
}

async fn run(
    id: &str,
    generation: u64,
    host: HostProfile,
    hosts: Vec<HostProfile>,
    vault: VaultStore,
    events: Events,
    engines: [SharedTerminal; 2],
    inboxes: [PaneInbox; 2],
    file_rx: async_mpsc::Receiver<crate::files::FileCommand>,
    cancel: CancellationToken,
    connected: Arc<AtomicBool>,
) -> Result<()> {
    let notify = events.clone();
    let prompt_id = id.to_owned();
    let interaction =
        Interaction::new(move |prompt| notify.send(&prompt_id, generation, Event::Prompt(prompt)));
    let session = tokio::select! {_=cancel.cancelled()=>return Ok(()),result=SshSession::connect(&host,&hosts,vault,interaction.clone())=>result?};
    connected.store(true, Ordering::Release);
    let children = cancel.child_token();
    let mut tasks = tokio::task::JoinSet::new();
    tasks.spawn(crate::files::run(
        file_rx,
        shelly_ssh::sftp::Sftp::new(&session, host.sftp_sudo, host.alias, interaction)
            .with_metadata_preservation(host.preserve_remote_metadata),
        id.into(),
        host.id,
        generation,
        events.clone(),
        children.clone(),
    ));
    for (index, (inbox, engine)) in inboxes.into_iter().zip(engines).enumerate() {
        tasks.spawn(pane_worker(
            session.clone(),
            engine,
            inbox,
            PaneContext {
                id: id.into(),
                generation,
                secondary: index == 1,
                events: events.clone(),
            },
            children.clone(),
        ));
    }
    let work = async {
        let mut connection_check = tokio::time::interval(Duration::from_millis(500));
        let mut ping = tokio::time::interval(Duration::from_secs(15));
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut pings = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                _=connection_check.tick()=>{if session.handle.is_closed(){return Ok::<(),anyhow::Error>(());}},
                done=tasks.join_next()=>{match done {Some(Err(e))=>return Err(e.into()),_=>return Ok(())}},
                _=ping.tick()=>{
                    while pings.try_join_next().is_some(){}
                    let handle=session.handle.clone();let notify=events.clone();let id=id.to_owned();
                    pings.spawn(async move{let start=Instant::now();if matches!(tokio::time::timeout(Duration::from_secs(10),handle.send_ping()).await,Ok(Ok(())))&&!handle.is_closed(){notify.send(&id,generation,Event::Latency(start.elapsed().as_millis().min(u32::MAX as u128)as u32));}});
                }
            }
        }
    };
    let result = tokio::select! {_=cancel.cancelled()=>Ok(()),result=work=>result};
    connected.store(false, Ordering::Release);
    children.cancel();
    while tasks.join_next().await.is_some() {}
    let _ = tokio::time::timeout(Duration::from_secs(2), session.disconnect()).await;
    result
}

#[cfg(test)]
mod tests;
