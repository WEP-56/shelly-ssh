//! Phase-one MCP: newline-delimited stdio JSON-RPC with application-level jobs.
//! No listener or remote service is opened. Credentials remain inside Vault/SSH.
mod protocol;
#[cfg(test)]
mod tests;
pub use protocol::{PendingSupervisor, serve, wait_for_supervisor};

use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use shelly_domain::HostProfile;
use shelly_ssh::{connection::SshSession, interaction::Interaction};
use shelly_terminal::{
    ConnectionState,
    engine::{GridSize, SharedTerminal},
};
use shelly_vault::VaultStore;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

const OUTPUT_LIMIT: usize = 1024 * 1024;
const JOB_LIMIT: usize = 128;
const ACTIVE_LIMIT: usize = 16;
const CONNECTION_LIMIT: usize = 32;

struct Job {
    connection_id: String,
    status: &'static str,
    output: Vec<u8>,
    truncated: bool,
    exit_code: Option<u32>,
    error: Option<String>,
}
struct Connection {
    view: ConnectionView,
    session: Option<SshSession>,
    cancel: CancellationToken,
    active_job: Option<String>,
    last_cr: bool,
}
#[derive(Clone)]
pub struct ConnectionView {
    pub id: String,
    pub host: HostProfile,
    pub state: ConnectionState,
    pub terminal: SharedTerminal,
}
#[derive(Default)]
struct Registry {
    connections: BTreeMap<String, Connection>,
    jobs: BTreeMap<String, Job>,
    order: VecDeque<String>,
    stopped: bool,
}
type Wake = Arc<dyn Fn() + Send + Sync>;
#[derive(Clone)]
pub struct Server {
    registry: Arc<Mutex<Registry>>,
    vault: VaultStore,
    interaction: Interaction,
    wake: Arc<Mutex<Option<Wake>>>,
}
impl Server {
    pub fn new(vault: VaultStore, interaction: Interaction) -> Self {
        Self {
            registry: Default::default(),
            vault,
            interaction,
            wake: Default::default(),
        }
    }
    pub fn set_waker(&self, wake: impl Fn() + Send + Sync + 'static) {
        *self.wake.lock().unwrap() = Some(Arc::new(wake));
    }
    fn notify(&self) {
        let wake = self.wake.lock().unwrap().clone();
        if let Some(wake) = wake {
            wake();
        }
    }
    pub fn views(&self) -> Vec<ConnectionView> {
        self.registry
            .lock()
            .unwrap()
            .connections
            .values()
            .map(|c| {
                let mut view = c.view.clone();
                if c.session.as_ref().is_some_and(|s| s.handle.is_closed()) {
                    view.state = ConnectionState::Disconnected;
                }
                view
            })
            .collect()
    }
    pub fn has_running_jobs(&self) -> bool {
        self.registry
            .lock()
            .unwrap()
            .jobs
            .values()
            .any(|j| j.status == "running")
    }
    pub fn is_stopped(&self) -> bool {
        self.registry.lock().unwrap().stopped
    }
    pub fn shutdown(&self) {
        let ids = {
            let mut registry = self.registry.lock().unwrap();
            registry.stopped = true;
            registry.connections.keys().cloned().collect::<Vec<_>>()
        };
        for id in ids {
            let _ = self.disconnect(&id);
        }
        self.notify();
    }
    fn new_job(registry: &mut Registry, connection_id: &str) -> Result<String> {
        ensure!(!registry.stopped, "MCP session is shutting down");
        ensure!(
            registry
                .jobs
                .values()
                .filter(|j| j.status == "running")
                .count()
                < ACTIVE_LIMIT,
            "Too many running jobs (maximum 16)"
        );
        while registry.jobs.len() >= JOB_LIMIT {
            let Some(index) = registry
                .order
                .iter()
                .position(|id| registry.jobs[id].status != "running")
            else {
                bail!("Job registry is full");
            };
            let id = registry.order.remove(index).unwrap();
            registry.jobs.remove(&id);
        }
        let id = uuid::Uuid::new_v4().to_string();
        registry.order.push_back(id.clone());
        registry.jobs.insert(
            id.clone(),
            Job {
                connection_id: connection_id.into(),
                status: "running",
                output: Vec::new(),
                truncated: false,
                exit_code: None,
                error: None,
            },
        );
        Ok(id)
    }
    fn finish(&self, id: &str, result: Result<Option<u32>>) {
        {
            let mut registry = self.registry.lock().unwrap();
            let Some(job) = registry.jobs.get_mut(id) else {
                return;
            };
            if job.status != "running" {
                return;
            }
            match result {
                Ok(code) => {
                    job.exit_code = code;
                    job.status = if code.is_none_or(|c| c == 0) {
                        "completed"
                    } else {
                        "failed"
                    };
                }
                Err(error) => {
                    job.status = "failed";
                    job.error = Some(format!("{error:#}"));
                }
            }
            let host_id = job.connection_id.clone();
            let message = format!(
                "\r\n[MCP job {id}: {}{}]\r\n",
                job.status,
                job.error
                    .as_ref()
                    .map(|e| format!(" — {e}"))
                    .unwrap_or_default()
            );
            if let Some(connection) = registry.connections.get_mut(&host_id)
                && connection.active_job.as_deref() == Some(id)
            {
                connection.active_job = None;
                connection.view.terminal.feed(message.as_bytes());
            }
        }
        self.notify();
    }
    fn output(&self, id: &str, bytes: &[u8]) {
        let display = {
            let mut registry = self.registry.lock().unwrap();
            let Some(job) = registry.jobs.get_mut(id) else {
                return;
            };
            if job.status != "running" {
                return;
            }
            let take = bytes
                .len()
                .min(OUTPUT_LIMIT.saturating_sub(job.output.len()));
            job.output.extend_from_slice(&bytes[..take]);
            job.truncated |= take < bytes.len();
            let host_id = job.connection_id.clone();
            registry.connections.get_mut(&host_id).and_then(|c| {
                if c.active_job.as_deref() != Some(id) {
                    return None;
                }
                let mut display = Vec::with_capacity(bytes.len());
                for &byte in bytes {
                    if byte == b'\n' && !c.last_cr {
                        display.push(b'\r');
                    }
                    display.push(byte);
                    c.last_cr = byte == b'\r';
                }
                Some((c.view.terminal.clone(), display))
            })
        };
        if let Some((terminal, display)) = display {
            terminal.feed(&display);
        }
        self.notify();
    }
    pub fn list_connections(&self) -> Value {
        Self::describe_profiles(&self.vault.load().hosts, &self.registry.lock().unwrap())
    }
    fn describe_profiles(hosts: &[HostProfile], registry: &Registry) -> Value {
        let connections: Vec<Value> = hosts.iter().map(|host| {
            let status = match registry.connections.get(&host.id) {
                Some(c) if c.session.as_ref().is_some_and(|s| !s.handle.is_closed()) => "connected",
                Some(c) if c.view.state == ConnectionState::Connecting => "connecting",
                _ => "disconnected",
            };
            json!({"id":host.id,"name":host.alias,"host":host.hostname,"port":host.port,"username":host.username,"status":status})
        }).collect();
        json!({"connections":connections})
    }
    pub fn connect(&self, connection_id: &str) -> Result<Value> {
        let snapshot = self.vault.load();
        let host = snapshot
            .hosts
            .iter()
            .find(|h| h.id == connection_id)
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Unknown connection_id"))?;
        let cancel = CancellationToken::new();
        let job_id;
        {
            let mut registry = self.registry.lock().unwrap();
            if let Some(c) = registry.connections.get(connection_id) {
                ensure!(
                    c.active_job.is_none()
                        && c.session.as_ref().is_none_or(|s| s.handle.is_closed()),
                    "Connection is already active"
                );
            }
            ensure!(
                registry.connections.contains_key(connection_id)
                    || registry.connections.len() < CONNECTION_LIMIT,
                "Too many connections (maximum 32)"
            );
            job_id = Self::new_job(&mut registry, connection_id)?;
            let view = ConnectionView {
                id: format!("mcp-{}", uuid::Uuid::new_v4()),
                host: host.clone(),
                state: ConnectionState::Connecting,
                terminal: SharedTerminal::new(GridSize::new(80, 24)),
            };
            registry.connections.insert(
                connection_id.into(),
                Connection {
                    view,
                    session: None,
                    cancel: cancel.clone(),
                    active_job: Some(job_id.clone()),
                    last_cr: false,
                },
            );
        }
        let server = self.clone();
        let id = job_id.clone();
        let connection_id = connection_id.to_owned();
        shelly_ssh::runtime().spawn(async move {
            let result = tokio::select! {
                biased;
                _ = cancel.cancelled() => Err(anyhow::anyhow!("Connection cancelled")),
                result = SshSession::connect(&host, &snapshot.hosts, server.vault.clone(), server.interaction.clone()) => result,
            };
            let result = match result {
                Ok(session) => {
                    let accepted = {
                        let mut registry = server.registry.lock().unwrap();
                        if let Some(c) = registry.connections.get_mut(&connection_id).filter(|c| c.active_job.as_deref() == Some(&id) && !c.cancel.is_cancelled()) {
                            c.session = Some(session.clone()); c.view.state = ConnectionState::Connected; true
                        } else { false }
                    };
                    if !accepted { let _ = tokio::time::timeout(Duration::from_secs(2), session.disconnect()).await; }
                    Ok(None)
                }
                Err(error) => {
                    if let Some(c) = server.registry.lock().unwrap().connections.get_mut(&connection_id).filter(|c| c.active_job.as_deref() == Some(&id)) { c.view.state = ConnectionState::Disconnected; }
                    Err(error)
                }
            };
            server.finish(&id, result);
        });
        self.notify();
        Ok(json!({"job_id":job_id}))
    }
    pub fn execute(&self, connection_id: &str, command: &str) -> Result<Value> {
        ensure!(
            !command.trim().is_empty() && command.len() <= 65536 && !command.contains('\0'),
            "command must contain 1–65536 bytes and no NUL"
        );
        let (job_id, session, cancel) = {
            let mut registry = self.registry.lock().unwrap();
            let c = registry
                .connections
                .get(connection_id)
                .ok_or_else(|| anyhow::anyhow!("Connect first"))?;
            ensure!(
                c.active_job.is_none(),
                "A job is already running on this connection"
            );
            let session = c
                .session
                .clone()
                .filter(|s| !s.handle.is_closed())
                .ok_or_else(|| anyhow::anyhow!("Connection is not ready"))?;
            let cancel = c.cancel.clone();
            let job_id = Self::new_job(&mut registry, connection_id)?;
            let c = registry.connections.get_mut(connection_id).unwrap();
            c.active_job = Some(job_id.clone());
            c.last_cr = false;
            c.view
                .terminal
                .feed(format!("\r\n[MCP job {job_id}] $ {command}\r\n").as_bytes());
            (job_id, session, cancel)
        };
        let server = self.clone();
        let id = job_id.clone();
        let command = command.to_owned();
        shelly_ssh::runtime().spawn(async move {
            let result = run_command(&session, &command, &cancel, |bytes| {
                server.output(&id, bytes)
            })
            .await;
            server.finish(&id, result);
        });
        self.notify();
        Ok(json!({"job_id":job_id}))
    }
    pub fn job_status(&self, id: &str) -> Result<Value> {
        let registry = self.registry.lock().unwrap();
        let j = registry
            .jobs
            .get(id)
            .ok_or_else(|| anyhow::anyhow!("Unknown or expired job_id"))?;
        Ok(
            json!({"status":j.status,"output":String::from_utf8_lossy(&j.output),"output_truncated":j.truncated,"exit_code":j.exit_code,"error":j.error}),
        )
    }
    pub fn disconnect(&self, connection_id: &str) -> Result<Value> {
        let c = self
            .registry
            .lock()
            .unwrap()
            .connections
            .remove(connection_id);
        if let Some(c) = c {
            c.cancel.cancel();
            if let Some(id) = &c.active_job {
                self.finish(
                    id,
                    Err(anyhow::anyhow!(
                        "Disconnected; remote command outcome may be unknown"
                    )),
                );
            }
            if let Some(session) = c.session {
                shelly_ssh::runtime().spawn(async move {
                    let _ =
                        tokio::time::timeout(Duration::from_secs(2), session.disconnect()).await;
                });
            }
        } else {
            ensure!(
                self.vault
                    .load()
                    .hosts
                    .iter()
                    .any(|h| h.id == connection_id),
                "Unknown connection_id"
            );
        }
        self.notify();
        Ok(json!({"status":"success"}))
    }
}

async fn run_command(
    session: &SshSession,
    command: &str,
    cancel: &CancellationToken,
    mut output: impl FnMut(&[u8]),
) -> Result<Option<u32>> {
    use russh::ChannelMsg;
    // PendingChannel sends Close even when channel-open confirmation arrives late.
    let mut pending = tokio::select! {
        biased;
        _ = cancel.cancelled() => bail!("Command cancelled before execution"),
        result = tokio::time::timeout(Duration::from_secs(20), shelly_ssh::connection::PendingChannel::open(session.handle.clone())) => result??,
    };
    let channel = pending.channel_mut();
    let work = async {
        channel.exec(true, command).await?;
        channel.eof().await?;
        let mut exit = None;
        let mut accepted = false;
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Success => accepted = true,
                ChannelMsg::Failure => bail!("Server rejected exec"),
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => output(&data),
                ChannelMsg::ExitStatus { exit_status } => exit = Some(exit_status),
                ChannelMsg::ExitSignal { signal_name, .. } => {
                    bail!("Command terminated by {signal_name:?}")
                }
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        ensure!(
            accepted && exit.is_some(),
            "Command ended without confirmed exit status; remote outcome is unknown"
        );
        Ok(exit)
    };
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(anyhow::anyhow!("Command cancelled; remote outcome may be unknown")),
        result = tokio::time::timeout(Duration::from_secs(24*60*60), work) => result.map_err(|_| anyhow::anyhow!("Command exceeded 24 hours; remote outcome may be unknown"))?,
    }
}
