//! Adapted from WinSSH Pro's Apache-2.0 sudo SFTP handshake (see NOTICE).
use crate::interaction::Interaction;
use anyhow::{Result, bail, ensure};
use russh::{Channel, ChannelMsg, client::Msg};
use zeroize::Zeroizing;

const SERVERS: &str = "/usr/lib/openssh/sftp-server /usr/libexec/openssh/sftp-server /usr/lib/ssh/sftp-server /usr/libexec/sftp-server /usr/lib/sftp-server /usr/local/libexec/sftp-server /usr/sbin/sftp-server";

pub(super) async fn start(
    channel: &mut Channel<Msg>,
    alias: &str,
    interaction: &Interaction,
) -> Result<()> {
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let prompt = format!("SHELLY-SUDO-{nonce}:");
    let ready = format!("SHELLY-READY-{nonce}");
    let command = format!(
        "/bin/sh -c 'LC_ALL=C; export LC_ALL; for p in {SERVERS}; do if [ -x \"$p\" ]; then exec sudo -S -p {prompt} -- /bin/sh -c \"printf {ready}; exec \\\"\\$0\\\"\" \"$p\"; fi; done; echo SHELLY-NO-SFTP-SERVER >&2; exit 127'"
    );
    channel.exec(true, command).await?;
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut attempts = 0;
    loop {
        match channel.wait().await {
            Some(ChannelMsg::Data { data }) => {
                out.extend_from_slice(&data);
                if let Some(at) = out.windows(ready.len()).position(|w| w == ready.as_bytes()) {
                    ensure!(out.len() == at + ready.len(), "sudo 就绪后收到非 SFTP 数据");
                    return Ok(());
                }
                ensure!(out.len() <= 64 * 1024, "sudo 握手输出过大");
            }
            Some(ChannelMsg::ExtendedData { data, ext: 1 }) => {
                err.extend_from_slice(&data);
                if let Some(at) = err
                    .windows(prompt.len())
                    .position(|w| w == prompt.as_bytes())
                {
                    attempts += 1;
                    ensure!(attempts <= 3, "sudo 密码重试次数已用尽");
                    let password = interaction
                        .secret(
                            alias,
                            if attempts == 1 {
                                "sudo 密码"
                            } else {
                                "sudo 密码被拒绝，请重试"
                            },
                        )
                        .await?;
                    ensure!(
                        !password.contains(['\r', '\n', '\0']),
                        "sudo 密码不能包含换行或 NUL"
                    );
                    let mut line = Zeroizing::new(password.to_string());
                    line.push('\n');
                    channel.data(line.as_bytes()).await?;
                    err.drain(..at + prompt.len());
                }
                ensure!(err.len() <= 64 * 1024, "sudo 握手输出过大");
            }
            Some(ChannelMsg::Failure) => bail!("服务器拒绝 sudo exec 请求"),
            Some(ChannelMsg::Close) | None => {
                bail!("sudo SFTP 未就绪：{}", String::from_utf8_lossy(&err).trim());
            }
            _ => {}
        }
    }
}
