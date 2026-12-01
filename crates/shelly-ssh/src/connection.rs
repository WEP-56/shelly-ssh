//! 参考 WinSSH Pro 的共享 Handle、分屏 Shell 与信任检查，适配 Shelly 领域及 Vault。

use crate::interaction::Interaction;
use anyhow::{Context, Result, bail, ensure};
use russh::{
    Channel, ChannelMsg,
    client::{self, Handle, Msg},
    keys::{
        HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate,
        agent::{
            AgentIdentity, AgentSessionBinding,
            client::{AgentClient, AgentStream},
        },
    },
};
use shelly_domain::{AuthMethod, HostKey, HostKeyStatus, HostProfile, RouteConfig};
use shelly_vault::{SecretKind, VaultStore};
use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};
use tokio::io::{AsyncRead, AsyncWrite};
use zeroize::Zeroizing;

pub struct SshHandler {
    host: HostProfile,
    vault: VaultStore,
    interaction: Interaction,
}

impl client::Handler for SshHandler {
    type Error = anyhow::Error;
    async fn check_server_key(&mut self, public_key: &PublicKeyOrCertificate) -> Result<bool> {
        let public = public_key.public_key();
        let key = HostKey {
            hostname: self.host.hostname.clone(),
            port: self.host.port,
            algorithm: public.algorithm().as_str().to_owned(),
            public_key: public
                .to_openssh()?
                .split_whitespace()
                .nth(1)
                .context("服务器公钥格式无效")?
                .to_owned(),
            fingerprint: public.fingerprint(HashAlg::Sha256).to_string(),
        };
        match self.vault.host_key_status(key.clone()).await? {
            HostKeyStatus::Trusted => Ok(true),
            HostKeyStatus::Changed { previous } => bail!(
                "{} 的主机密钥已改变，连接已阻止。原指纹 {}，当前 {}",
                self.host.alias,
                previous.fingerprint,
                key.fingerprint
            ),
            HostKeyStatus::Unknown => {
                ensure!(
                    self.interaction
                        .trust(&self.host.alias, key.clone())
                        .await?,
                    "未信任服务器主机密钥"
                );
                self.vault.trust_host_key(key).await?;
                Ok(true)
            }
        }
    }
}

#[derive(Clone)]
pub struct SshSession {
    pub handle: Arc<Handle<SshHandler>>,
    // 跳板句柄必须活到最终会话结束，否则 direct-tcpip 链会提前断开。
    jumps: Vec<Arc<Handle<SshHandler>>>,
}

pub struct Shell {
    pub channel: Channel<Msg>,
    pub initial_output: Vec<u8>,
}

impl SshSession {
    pub async fn connect(
        host: &HostProfile,
        hosts: &[HostProfile],
        vault: VaultStore,
        interaction: Interaction,
    ) -> Result<Self> {
        let chain = connection_chain(host, hosts)?;
        let mut handles: Vec<Arc<Handle<SshHandler>>> = Vec::new();
        for hop in chain {
            let timeout = Duration::from_secs(hop.options.connect_timeout_secs.max(1));
            let stream: Box<dyn Transport> = if let Some(previous) = handles.last() {
                let channel = interaction
                    .with_timeout(timeout, async {
                        Ok(previous
                            .channel_open_direct_tcpip(
                                &hop.hostname,
                                hop.port as u32,
                                "127.0.0.1",
                                0,
                            )
                            .await?)
                    })
                    .await?;
                Box::new(channel.into_stream())
            } else {
                dial(&hop, &vault, &interaction).await?
            };
            let config = client::Config {
                inactivity_timeout: None,
                keepalive_interval: (hop.options.keepalive_interval_secs > 0)
                    .then(|| Duration::from_secs(hop.options.keepalive_interval_secs)),
                keepalive_max: hop.options.keepalive_max,
                nodelay: true,
                ..Default::default()
            };
            let handler = SshHandler {
                host: hop.clone(),
                vault: vault.clone(),
                interaction: interaction.clone(),
            };
            let mut handle = interaction
                .with_timeout(timeout, async {
                    Ok(client::connect_stream(
                        Arc::new(config),
                        crate::transport::ReadAhead::new(stream),
                        handler,
                    )
                    .await?)
                })
                .await
                .with_context(|| format!("无法连接 {}:{}", hop.hostname, hop.port))?;
            interaction
                .with_timeout(
                    timeout,
                    authenticate(&mut handle, &hop, &vault, &interaction),
                )
                .await?;
            handles.push(Arc::new(handle));
        }
        let handle = handles.pop().context("SSH 连接链为空")?;
        Ok(Self {
            handle,
            jumps: handles,
        })
    }

    pub async fn open_shell(&self, cols: u16, rows: u16) -> Result<Shell> {
        tokio::time::timeout(Duration::from_secs(20), async {
            let mut guard = PendingChannel::open(self.handle.clone()).await?;
            let channel = guard.0.as_mut().expect("pending channel");
            let mut initial_output = Vec::new();
            channel
                .request_pty(
                    true,
                    "xterm-256color",
                    cols.max(1) as u32,
                    rows.max(1) as u32,
                    0,
                    0,
                    &[],
                )
                .await?;
            await_success(channel, &mut initial_output, "服务器拒绝 PTY").await?;
            channel.request_shell(true).await?;
            await_success(channel, &mut initial_output, "服务器拒绝 Shell").await?;
            Ok(Shell {
                channel: guard.0.take().expect("opened channel"),
                initial_output,
            })
        })
        .await
        .context("建立终端通道超时")?
    }

    pub async fn disconnect(&self) {
        let _ = self
            .handle
            .disconnect(russh::Disconnect::ByApplication, "", "en")
            .await;
        for jump in self.jumps.iter().rev() {
            let _ = jump
                .disconnect(russh::Disconnect::ByApplication, "", "en")
                .await;
        }
    }
}

/// russh Channel 本身不在 Drop 时发 Close；握手失败或被取消也要显式收尾。
pub struct PendingChannel(pub(crate) Option<Channel<Msg>>);
impl PendingChannel {
    pub fn channel_mut(&mut self) -> &mut Channel<Msg> {
        self.0.as_mut().expect("pending channel")
    }
    pub async fn open(handle: Arc<Handle<SshHandler>>) -> Result<Self> {
        // russh allocates the channel before waiting for the peer's confirmation.
        // Keep that wait alive if the caller cancels: a late successful result must
        // still own a guard, so dropping the detached task's result sends Close.
        crate::runtime()
            .spawn(async move {
                handle
                    .channel_open_session()
                    .await
                    .map(|channel| Self(Some(channel)))
            })
            .await
            .context("SSH 通道创建任务失败")?
            .map_err(Into::into)
    }
}
impl Drop for PendingChannel {
    fn drop(&mut self) {
        if let Some(channel) = self.0.take() {
            crate::runtime().spawn(async move {
                let _ = tokio::time::timeout(Duration::from_millis(500), channel.close()).await;
            });
        }
    }
}

pub(crate) async fn await_success(
    channel: &mut Channel<Msg>,
    buffered: &mut Vec<u8>,
    failure: &str,
) -> Result<()> {
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Success => return Ok(()),
            ChannelMsg::Failure | ChannelMsg::Close => bail!("{failure}"),
            ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                ensure!(buffered.len() + data.len() <= 64 * 1024, "通道握手输出过大");
                buffered.extend_from_slice(&data);
            }
            _ => {}
        }
    }
    bail!("{failure}：连接已关闭")
}

trait Transport: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Transport for T {}

async fn dial(
    host: &HostProfile,
    vault: &VaultStore,
    interaction: &Interaction,
) -> Result<Box<dyn Transport>> {
    let timeout = Duration::from_secs(host.options.connect_timeout_secs.max(1));
    interaction
        .with_timeout(timeout, async {
            if let RouteConfig::Socks5 {
                host: proxy,
                port,
                username,
                password_secret_id,
            } = &host.route
            {
                let stream = if let Some(user) = username {
                    let password = match password_secret_id {
                        Some(id) => {
                            secret_text(vault, id, SecretKind::ProxyPassword, host, interaction)
                                .await?
                        }
                        None => interaction.secret(&host.alias, "SOCKS5 代理密码").await?,
                    };
                    tokio_socks::tcp::Socks5Stream::connect_with_password(
                        (proxy.as_str(), *port),
                        (host.hostname.as_str(), host.port),
                        user,
                        &password,
                    )
                    .await?
                } else {
                    tokio_socks::tcp::Socks5Stream::connect(
                        (proxy.as_str(), *port),
                        (host.hostname.as_str(), host.port),
                    )
                    .await?
                };
                stream.set_nodelay(true)?;
                Ok(Box::new(stream) as Box<dyn Transport>)
            } else {
                let stream =
                    tokio::net::TcpStream::connect((host.hostname.as_str(), host.port)).await?;
                stream.set_nodelay(true)?;
                Ok(Box::new(stream) as Box<dyn Transport>)
            }
        })
        .await
}

pub fn connection_chain(host: &HostProfile, hosts: &[HostProfile]) -> Result<Vec<HostProfile>> {
    fn append(
        host: &HostProfile,
        hosts: &[HostProfile],
        chain: &mut Vec<HostProfile>,
        visiting: &mut HashSet<String>,
    ) -> Result<()> {
        ensure!(
            visiting.insert(host.id.clone()),
            "ProxyJump 循环引用: {}",
            host.alias
        );
        ensure!(visiting.len() + chain.len() <= 16, "跳板链超过 16 层");
        let lookup = |id: &str| {
            hosts
                .iter()
                .find(|host| host.id == id)
                .with_context(|| format!("跳板主机不存在: {id}"))
        };
        match &host.route {
            RouteConfig::ProxyJump { jump_host_id } => {
                append(lookup(jump_host_id)?, hosts, chain, visiting)?
            }
            RouteConfig::ProxyJumpChain { jump_host_ids } => {
                for (index, id) in jump_host_ids.iter().enumerate() {
                    let jump = lookup(id)?;
                    if index == 0 {
                        append(jump, hosts, chain, visiting)?;
                    } else {
                        ensure!(
                            !visiting.contains(id) && !chain.iter().any(|hop| hop.id == *id),
                            "ProxyJump 循环引用: {}",
                            jump.alias
                        );
                        ensure!(chain.len() < 15, "跳板链超过 16 层");
                        chain.push(jump.clone());
                    }
                }
            }
            _ => {}
        }
        ensure!(
            !chain.iter().any(|hop| hop.id == host.id),
            "ProxyJump 重复主机: {}",
            host.alias
        );
        chain.push(host.clone());
        visiting.remove(&host.id);
        Ok(())
    }
    let mut chain = Vec::new();
    append(host, hosts, &mut chain, &mut HashSet::new())?;
    Ok(chain)
}

async fn secret_text(
    vault: &VaultStore,
    id: &str,
    kind: SecretKind,
    host: &HostProfile,
    interaction: &Interaction,
) -> Result<Zeroizing<String>> {
    if vault.status().await?.locked {
        let password = interaction
            .secret(&host.alias, "解锁凭据库的主密码")
            .await?;
        vault.unlock(password).await?;
    }
    let bytes = vault.secret(id.into(), kind).await?;
    Ok(Zeroizing::new(
        std::str::from_utf8(&bytes)
            .context("凭据不是 UTF-8 文本")?
            .to_string(),
    ))
}

async fn authenticate(
    handle: &mut Handle<SshHandler>,
    host: &HostProfile,
    vault: &VaultStore,
    interaction: &Interaction,
) -> Result<()> {
    match host.auth_method {
        AuthMethod::Password => {
            let password = match &host.credentials.password {
                Some(id) => secret_text(vault, id, SecretKind::Password, host, interaction).await?,
                None => interaction.secret(&host.alias, "SSH 登录密码").await?,
            };
            if handle
                .authenticate_password(&host.username, password.as_str())
                .await?
                .success()
            {
                return Ok(());
            }
            keyboard_auth(handle, host, interaction).await
        }
        AuthMethod::SshAgent => authenticate_agent(handle, host).await,
        AuthMethod::PrivateKey => authenticate_keys(handle, host, vault, interaction).await,
    }
}

async fn keyboard_auth(
    handle: &mut Handle<SshHandler>,
    host: &HostProfile,
    interaction: &Interaction,
) -> Result<()> {
    use client::KeyboardInteractiveAuthResponse as Response;
    let mut response = handle
        .authenticate_keyboard_interactive_start(&host.username, None)
        .await?;
    for _ in 0..16 {
        response = match response {
            Response::Success => return Ok(()),
            Response::Failure { .. } => bail!("SSH 认证失败"),
            Response::InfoRequest {
                name,
                instructions,
                prompts,
            } => {
                ensure!(prompts.len() <= 16, "服务器请求了过多认证字段");
                let count = prompts.len();
                let answers = if prompts.is_empty() {
                    Vec::new()
                } else {
                    interaction
                        .keyboard(
                            &host.alias,
                            name,
                            instructions,
                            prompts.into_iter().map(|p| (p.prompt, p.echo)).collect(),
                        )
                        .await?
                };
                ensure!(answers.len() == count, "认证响应数量无效");
                handle
                    .authenticate_keyboard_interactive_respond(
                        answers.iter().map(|answer| answer.to_string()).collect(),
                    )
                    .await?
            }
        };
    }
    bail!("服务器请求了过多轮认证")
}

async fn authenticate_keys(
    handle: &mut Handle<SshHandler>,
    host: &HostProfile,
    vault: &VaultStore,
    interaction: &Interaction,
) -> Result<()> {
    let mut sources: Vec<(String, Zeroizing<String>)> = Vec::new();
    if let Some(id) = &host.credentials.private_key {
        sources.push((
            "Vault 私钥".into(),
            secret_text(vault, id, SecretKind::PrivateKey, host, interaction).await?,
        ));
    } else {
        let mut paths: Vec<String> = host
            .key_path
            .iter()
            .cloned()
            .chain(host.options.additional_key_paths.iter().cloned())
            .collect();
        if paths.is_empty() {
            paths = ["id_ed25519", "id_ecdsa", "id_rsa"]
                .map(|name| format!("~/.ssh/{name}"))
                .into();
        }
        for path in paths {
            let full = expand_home(&path)?;
            match tokio::fs::read_to_string(&full).await {
                Ok(raw) => sources.push((path, Zeroizing::new(raw))),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("无法读取私钥 {}", full.display()));
                }
            }
        }
    }
    ensure!(
        !sources.is_empty(),
        "找不到私钥，请选择密钥文件或使用 SSH Agent"
    );
    for (label, content) in sources {
        let mut passphrase = match &host.credentials.passphrase {
            Some(id) => {
                Some(secret_text(vault, id, SecretKind::Passphrase, host, interaction).await?)
            }
            None => None,
        };
        let mut key = None;
        for attempt in 0..3 {
            let raw = content.clone();
            let password = passphrase.clone();
            let parsed = tokio::task::spawn_blocking(move || {
                russh::keys::decode_secret_key(&raw, password.as_deref().map(String::as_str))
            })
            .await?;
            match parsed {
                Ok(decoded) => {
                    key = Some(decoded);
                    break;
                }
                Err(russh::keys::Error::KeyIsEncrypted) if attempt < 2 => {}
                Err(_) if passphrase.is_some() && attempt < 2 => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("无法解密或解析私钥 {label}"));
                }
            }
            passphrase = Some(
                interaction
                    .secret(&host.alias, &format!("私钥口令：{label}"))
                    .await?,
            );
        }
        let key = key.context("无法解密私钥")?;
        let hash = handle.best_supported_rsa_hash().await?.flatten();
        if handle
            .authenticate_publickey(
                &host.username,
                PrivateKeyWithHashAlg::new(Arc::new(key), hash),
            )
            .await?
            .success()
        {
            return Ok(());
        }
    }
    bail!("服务器未接受所选私钥")
}

type DynamicAgent = AgentClient<Box<dyn AgentStream + Send + Unpin>>;
async fn authenticate_agent(handle: &mut Handle<SshHandler>, host: &HostProfile) -> Result<()> {
    ensure!(
        host.options.agent_socket.as_deref() != Some("none"),
        "此主机已禁用 SSH Agent"
    );
    let allowed = if host.options.identities_only {
        let paths: Vec<_> = host
            .key_path
            .iter()
            .chain(host.options.additional_key_paths.iter())
            .cloned()
            .collect();
        Some(tokio::task::spawn_blocking(move || -> Result<Vec<russh::keys::PublicKey>> {
            let mut keys=Vec::new();
            for path in paths {
                let path=expand_home(&path)?;
                let public=if path.extension().is_some_and(|e|e=="pub") {path.clone()} else {PathBuf::from(format!("{}.pub",path.display()))};
                if let Ok(key)=russh::keys::load_public_key(&public){keys.push(key);}
                else if let Ok(key)=russh::keys::load_secret_key(&path,None){keys.push(key.public_key().clone());}
            }
            ensure!(!keys.is_empty(),"IdentitiesOnly=yes 需要可读取的 IdentityFile 公钥（.pub）；未发送 Agent 中的其他密钥");
            Ok(keys)
        }).await??)
    } else {
        None
    };
    let explicit = host
        .options
        .agent_socket
        .as_deref()
        .filter(|value| *value != "SSH_AUTH_SOCK");
    let from_env = std::env::var("SSH_AUTH_SOCK").ok();
    let endpoint = explicit.or(from_env.as_deref());
    let mut agents: Vec<(&str, DynamicAgent)> = Vec::new();
    let mut unavailable = Vec::new();
    #[cfg(windows)]
    {
        let pipe = endpoint.unwrap_or(r"\\.\pipe\openssh-ssh-agent");
        match tokio::time::timeout(
            Duration::from_secs(2),
            AgentClient::connect_named_pipe(pipe),
        )
        .await
        {
            Ok(Ok(agent)) => agents.push(("OpenSSH Agent", agent.dynamic())),
            Ok(Err(error)) => unavailable.push(format!("OpenSSH Agent 连接失败：{error}")),
            Err(_) => unavailable.push("OpenSSH Agent 连接超时".into()),
        }
        if explicit.is_none() {
            match tokio::time::timeout(Duration::from_secs(2), AgentClient::connect_pageant()).await
            {
                Ok(Ok(agent)) => agents.push(("Pageant", agent.dynamic())),
                Ok(Err(error)) => unavailable.push(format!("Pageant 连接失败：{error}")),
                Err(_) => unavailable.push("Pageant 连接超时".into()),
            }
        }
    }
    #[cfg(unix)]
    {
        let endpoint = endpoint.context("未配置 SSH_AUTH_SOCK")?;
        agents.push((
            "SSH Agent",
            tokio::time::timeout(Duration::from_secs(2), AgentClient::connect_uds(endpoint))
                .await??
                .dynamic(),
        ));
    }
    authenticate_agent_candidates(handle, host, allowed.as_deref(), agents, unavailable).await
}

/// Discovery is local and should not consume the entire SSH authentication timeout.
/// After a timeout or partial protocol failure, discard this agent stream before
/// moving to the next candidate; its late reply must never become another request's reply.
async fn agent_identities(
    agent: &mut DynamicAgent,
    binding: Option<&AgentSessionBinding>,
) -> Result<Vec<AgentIdentity>> {
    tokio::time::timeout(Duration::from_secs(2), async {
        if let Some(binding) = binding {
            match agent.bind_session(binding, false).await {
                Ok(()) | Err(russh::keys::Error::AgentFailure) => {} // Unsupported extension.
                Err(error) => return Err(error.into()),
            }
        }
        Ok(agent.request_identities().await?)
    })
    .await
    .context("Agent 密钥读取超时")?
}

async fn authenticate_agent_candidates(
    handle: &mut Handle<SshHandler>,
    host: &HostProfile,
    allowed: Option<&[russh::keys::PublicKey]>,
    agents: Vec<(&str, DynamicAgent)>,
    mut failures: Vec<String>,
) -> Result<()> {
    let hash = handle.best_supported_rsa_hash().await?.flatten();
    for (label, mut agent) in agents {
        let identities = match agent_identities(&mut agent, handle.agent_session_binding()).await {
            Ok(identities) => identities,
            Err(error) => {
                failures.push(format!("{label}：{error:#}"));
                continue;
            }
        };
        if identities.is_empty() {
            failures.push(format!(
                "{label} 未提供可用密钥，请检查是否已加载密钥并解锁"
            ));
            continue;
        }
        let mut tried = false;
        for identity in identities {
            if let AgentIdentity::PublicKey { key, .. } = identity {
                if allowed.is_some_and(|keys| !keys.contains(&key)) {
                    continue;
                }
                tried = true;
                match handle
                    .authenticate_publickey_with(&host.username, key, hash, &mut agent)
                    .await
                {
                    Ok(auth) if auth.success() => return Ok(()),
                    Ok(_) => {}
                    Err(error) => {
                        failures.push(format!("{label} 签名失败：{error}"));
                        // An explicit refusal leaves the framing valid. Other errors
                        // may have consumed only part of a reply; do not reuse it.
                        if !matches!(
                            error,
                            russh::AgentAuthError::Key(russh::keys::Error::AgentFailure)
                        ) {
                            break;
                        }
                    }
                }
            }
        }
        failures.push(if tried {
            format!("{label} 中的密钥未获服务器接受")
        } else {
            format!("{label} 没有与当前 IdentityFile 匹配的普通公钥")
        });
    }
    bail!("SSH Agent 认证失败：{}", failures.join("；"))
}

pub fn expand_home(path: &str) -> Result<PathBuf> {
    if let Some(tail) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .context("找不到用户主目录")?;
        Ok(PathBuf::from(home).join(tail))
    } else {
        Ok(PathBuf::from(path))
    }
}

#[cfg(test)]
#[path = "tests/agent.rs"]
mod agent_tests;
