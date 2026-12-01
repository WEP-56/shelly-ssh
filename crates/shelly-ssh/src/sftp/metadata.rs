//! Opt-in Linux metadata preservation using the remote host's Python standard
//! library. Only the private SFTP temporary file is modified by this command.
use super::{SaveConflict, Sftp};
use crate::connection::PendingChannel;
use anyhow::{Context, Result, bail, ensure};
use russh::ChannelMsg;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use shelly_domain::{RemoteDocument, RemoteMetadata, shell_quote};
use std::time::Duration;
use zeroize::Zeroizing;

const SCRIPT: &str = include_str!("metadata.py");
const OUTPUT_LIMIT: usize = 16 * 1024;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    ok: bool,
    stamp: Option<RemoteMetadata>,
    reason: Option<String>,
    errno: Option<i32>,
}

fn parse_reply(bytes: &[u8]) -> Result<RemoteMetadata> {
    let reply: Reply = serde_json::from_slice(bytes).context("远端元数据检查返回无效结果")?;
    if !reply.ok {
        if reply.reason.as_deref() == Some("conflict") {
            return Err(SaveConflict.into());
        }
        let message = match reply.reason.as_deref() {
            Some("hard_links") => "文件有多个硬链接，原子替换会断开链接关系；请在远端原位编辑",
            Some("content_signature") => "文件含 IMA/EVM 内容签名，不能直接复制到新内容",
            Some("unsupported") => "远端不支持此元数据检查，需要 Linux 与 Python 3 扩展属性支持",
            Some("metadata_limit") => "远端扩展属性超过 1 MiB 或 1,024 项",
            Some("filesystem") => "无法读取或保留远端 ACL/扩展属性，请检查账号权限",
            Some("verification") => "复制后的远端权限或扩展属性不一致",
            _ => "远端元数据检查失败",
        };
        if let Some(code) = reply.errno {
            bail!("{message}（系统错误 {code}）");
        }
        bail!("{message}");
    }
    let stamp = reply.stamp.context("远端元数据结果缺少版本")?;
    ensure!(
        [&stamp.fingerprint, &stamp.attributes]
            .into_iter()
            .all(|hash| { hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()) })
            && stamp.hard_links > 0,
        "远端元数据版本无效"
    );
    Ok(stamp)
}

pub(super) async fn snapshot(sftp: &Sftp, doc: &RemoteDocument) -> Result<RemoteMetadata> {
    execute(
        sftp,
        json!({
            "op": "snapshot", "path": hex(doc.resolved_path.as_bytes()),
            "hash": hex(&doc.version.hash),
        }),
    )
    .await
}

pub(super) async fn prepare(
    sftp: &Sftp,
    doc: &RemoteDocument,
    temp: &str,
    bytes: &[u8],
) -> Result<()> {
    let expected = doc
        .metadata
        .as_ref()
        .context("此文档未读取扩展属性，请重新载入后保存")?;
    ensure!(
        expected.hard_links == 1,
        "文件有多个硬链接，未替换原文件；请在远端原位编辑"
    );
    let stamp = execute(
        sftp,
        json!({
            "op": "prepare", "path": hex(doc.resolved_path.as_bytes()),
            "hash": hex(&doc.version.hash), "expected": expected,
            "temp": hex(temp.as_bytes()), "new_hash": hex(&Sha256::digest(bytes)),
        }),
    )
    .await?;
    ensure!(&stamp == expected, "远端元数据复制结果不一致，原文件未修改");
    Ok(())
}

async fn execute(sftp: &Sftp, request: serde_json::Value) -> Result<RemoteMetadata> {
    sftp.interaction
        .with_timeout(Duration::from_secs(30), async {
            let prompt = format!("SHELLY-META-SUDO-{}:", uuid::Uuid::new_v4().simple());
            let command = format!(
                "exec {}python3 -I -c {} {}",
                if sftp.elevated {
                    format!("sudo -S -p {} -- ", shell_quote(&prompt))
                } else {
                    String::new()
                },
                shell_quote(SCRIPT),
                shell_quote(&request.to_string())
            );
            let mut guard = PendingChannel::open(sftp.handle.clone()).await?;
            let channel = guard.0.as_mut().unwrap();
            channel.exec(true, command).await?;
            let (mut output, mut errors) = (Vec::new(), Vec::new());
            let (mut accepted, mut status, mut attempts) = (false, None, 0);
            while let Some(message) = channel.wait().await {
                match message {
                    ChannelMsg::Success => accepted = true,
                    ChannelMsg::Failure => bail!("服务器拒绝元数据检查命令"),
                    ChannelMsg::Data { data } => {
                        ensure!(
                            output.len() + data.len() <= OUTPUT_LIMIT,
                            "元数据检查输出超限"
                        );
                        output.extend_from_slice(&data);
                    }
                    ChannelMsg::ExtendedData { data, ext: 1 } => {
                        ensure!(
                            errors.len() + data.len() <= OUTPUT_LIMIT,
                            "元数据检查错误输出超限"
                        );
                        errors.extend_from_slice(&data);
                        if sftp.elevated
                            && let Some(at) = errors
                                .windows(prompt.len())
                                .position(|w| w == prompt.as_bytes())
                        {
                            attempts += 1;
                            ensure!(attempts <= 3, "元数据检查 sudo 密码重试次数已用尽");
                            let password = sftp
                                .interaction
                                .secret(&sftp.alias, "保留文件元数据：sudo 密码")
                                .await?;
                            ensure!(
                                !password.contains(['\r', '\n', '\0']),
                                "sudo 密码不能含换行或 NUL"
                            );
                            let mut line = Zeroizing::new(password.to_string());
                            line.push('\n');
                            channel.data(line.as_bytes()).await?;
                            errors.drain(..at + prompt.len());
                        }
                    }
                    ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                    ChannelMsg::Close => break,
                    _ => {}
                }
            }
            ensure!(
                accepted && status == Some(0),
                "元数据检查未成功完成，需要 Linux、Python 3 及 SSH 命令权限：{}",
                String::from_utf8_lossy(&errors).trim()
            );
            parse_reply(&output)
        })
        .await
}
