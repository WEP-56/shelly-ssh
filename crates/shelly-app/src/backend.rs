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
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tokio::sync::mpsc as async_mpsc;
use tokio_util::sync::CancellationToken;

pub enum Event {
    Files(crate::files::FileEvent),
    Prompt(UserPrompt),
    State {
        secondary: bool,
        state: ConnectionState,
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

enum Command {
    Pane {
        secondary: bool,
        request: TerminalRequest,
    },
    Split(bool),
}
pub struct SessionControl {
    pub generation: u64,
    tx: async_mpsc::Sender<Command>,
    files: async_mpsc::Sender<crate::files::FileCommand>,
    cancel: CancellationToken,
    pub primary: SharedTerminal,
    pub secondary: SharedTerminal,
}
impl Drop for SessionControl {
    fn drop(&mut self) {
        self.cancel.cancel();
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
        let (tx, rx) = async_mpsc::channel(128);
        let (files, file_rx) = async_mpsc::channel(64);
        let cancel = CancellationToken::new();
        let primary = SharedTerminal::new(GridSize::new(80, 24));
        let secondary = SharedTerminal::new(GridSize::new(80, 24));
        let task_cancel = cancel.clone();
        let engines = [primary.clone(), secondary.clone()];
        shelly_ssh::runtime().spawn(async move {
            let result = run(
                &id,
                generation,
                host,
                hosts,
                vault,
                events.clone(),
                engines,
                rx,
                file_rx,
                task_cancel.clone(),
            )
            .await;
            if !task_cancel.is_cancelled() {
                if let Err(error) = result {
                    events.send(&id, generation, Event::Error(format!("{error:#}")));
                }
            }
            events.send(
                &id,
                generation,
                Event::State {
                    secondary: false,
                    state: ConnectionState::Disconnected,
                },
            );
            events.send(
                &id,
                generation,
                Event::State {
                    secondary: true,
                    state: ConnectionState::Disconnected,
                },
            );
        });
        Self {
            generation,
            tx,
            files,
            cancel,
            primary,
            secondary,
        }
    }
    pub fn terminal(&self, secondary: bool) -> LiveTerminal {
        let tx = self.tx.clone();
        let engine = if secondary {
            self.secondary.clone()
        } else {
            self.primary.clone()
        };
        LiveTerminal::new(engine, move |request| {
            tx.try_send(Command::Pane { secondary, request }).is_ok()
        })
    }
    pub fn split(&self, enabled: bool) -> bool {
        self.tx.try_send(Command::Split(enabled)).is_ok()
    }
    pub fn files(&self, command: crate::files::FileCommand) -> bool {
        self.files.try_send(command).is_ok()
    }
}

struct Pane {
    bridge: SshBridge,
    cancel: CancellationToken,
}
impl Drop for Pane {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

async fn open_pane(
    session: &SshSession,
    engine: SharedTerminal,
    id: String,
    generation: u64,
    secondary: bool,
    events: Events,
    parent: &CancellationToken,
) -> Result<Pane> {
    events.send(
        &id,
        generation,
        Event::State {
            secondary,
            state: ConnectionState::Connecting,
        },
    );
    let size = engine.snapshot().size;
    let shell = session.open_shell(size.cols, size.rows).await?;
    let (bridge, mut output) =
        SshBridge::spawn(session.handle.clone(), shell, size.cols, size.rows);
    let cancel = parent.child_token();
    let task_cancel = cancel.clone();
    let input = bridge.input.clone();
    events.send(
        &id,
        generation,
        Event::State {
            secondary,
            state: ConnectionState::Connected,
        },
    );
    shelly_ssh::runtime().spawn(async move {
        let work = async {
            while let Some(output) = output.recv().await {
                match output {
                    ShellOutput::Data(data) => {
                        for chunk in data.chunks(16 * 1024) {
                            for reply in engine.feed(chunk) {
                                if input.send(reply).await.is_err() {
                                    return;
                                }
                            }
                        }
                        events.wake();
                    }
                    ShellOutput::Exit(code) => {
                        if code != 0 {
                            events.send(
                                &id,
                                generation,
                                Event::Error(format!("远端 Shell 退出码 {code}")),
                            );
                        }
                    }
                    ShellOutput::Error(error) => events.send(&id, generation, Event::Error(error)),
                    ShellOutput::Closed => break,
                }
            }
        };
        tokio::select! {_=task_cancel.cancelled()=>{},_=work=>{}}
        if !task_cancel.is_cancelled() {
            events.send(
                &id,
                generation,
                Event::State {
                    secondary,
                    state: ConnectionState::Disconnected,
                },
            );
        }
    });
    Ok(Pane { bridge, cancel })
}

async fn run(
    id: &str,
    generation: u64,
    host: HostProfile,
    hosts: Vec<HostProfile>,
    vault: VaultStore,
    events: Events,
    engines: [SharedTerminal; 2],
    mut rx: async_mpsc::Receiver<Command>,
    file_rx: async_mpsc::Receiver<crate::files::FileCommand>,
    cancel: CancellationToken,
) -> Result<()> {
    let prompt_events = events.clone();
    let prompt_id = id.to_owned();
    let interaction = Interaction::new(move |prompt| {
        prompt_events.send(&prompt_id, generation, Event::Prompt(prompt))
    });
    let session = tokio::select! {
        _=cancel.cancelled()=>return Ok(()),
        result=SshSession::connect(&host,&hosts,vault,interaction.clone())=>result?,
    };
    let file_cancel = cancel.child_token();
    let file_task = tokio::spawn(crate::files::run(
        file_rx,
        shelly_ssh::sftp::Sftp::new(&session, host.sftp_sudo, host.alias.clone(), interaction),
        id.into(),
        host.id.clone(),
        generation,
        events.clone(),
        file_cancel.clone(),
    ));
    let mut panes = HashMap::new();
    let work = async {
        let primary = open_pane(
            &session,
            engines[0].clone(),
            id.into(),
            generation,
            false,
            events.clone(),
            &cancel,
        )
        .await?;
        panes.insert(false, primary);
        let mut ping = tokio::time::interval(Duration::from_secs(15));
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                command=rx.recv()=>match command {
                    Some(Command::Pane{secondary,request})=>{
                        if let Some(pane)=panes.get(&secondary){match request{
                            TerminalRequest::Input(bytes)=>{if pane.bridge.input.send(bytes).await.is_err(){events.send(id,generation,Event::State{secondary,state:ConnectionState::Disconnected});}}
                            TerminalRequest::Resize(size)=>{let _=pane.bridge.size.send((size.cols,size.rows));}
                        }}
                    }
                    Some(Command::Split(true))=>{
                        if let std::collections::hash_map::Entry::Vacant(entry)=panes.entry(true){
                            match open_pane(&session,engines[1].clone(),id.into(),generation,true,events.clone(),&cancel).await{
                                Ok(pane)=>{entry.insert(pane);},
                                Err(error)=>{events.send(id,generation,Event::State{secondary:true,state:ConnectionState::Disconnected});events.send(id,generation,Event::Error(format!("{error:#}")));}
                            }
                        }
                    }
                    Some(Command::Split(false))=>{panes.remove(&true);}
                    None=>break,
                },
                _=ping.tick()=>{
                    if session.handle.is_closed(){break;}
                    // 独立任务测 RTT，等待应答时输入和 resize 仍可处理。
                    let handle=session.handle.clone();let events=events.clone();let id=id.to_owned();let stop=cancel.clone();
                    tokio::spawn(async move{
                        let now=Instant::now();
                        tokio::select!{
                            _=stop.cancelled()=>{},
                            reply=tokio::time::timeout(Duration::from_secs(10),handle.send_ping())=>{
                                if matches!(reply,Ok(Ok(())))&&!handle.is_closed(){events.send(&id,generation,Event::Latency(now.elapsed().as_millis().min(u32::MAX as u128) as u32));}
                            }
                        }
                    });
                }
            }
        }
        Ok(())
    };
    let result = tokio::select! {_=cancel.cancelled()=>Ok(()),result=work=>result};
    panes.clear();
    file_cancel.cancel();
    let _ = file_task.await;
    let _ = tokio::time::timeout(Duration::from_secs(2), session.disconnect()).await;
    result
}
