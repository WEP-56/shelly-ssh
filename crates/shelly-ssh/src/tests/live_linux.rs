//! Opt-in real-server acceptance. Credentials stay in a caller-supplied local file;
//! host keys must match a separate known_hosts extract. Only a UUID-named /tmp
//! directory is modified; cleanup runs even when the checks fail.
use crate::{
    connection::{PendingChannel, SshSession, await_success},
    interaction::{Interaction, UserPrompt},
    sftp::{SaveConflict, Sftp},
};
use anyhow::{Context, Result, ensure};
use russh::{
    ChannelMsg,
    keys::{HashAlg, PublicKey},
};
use shelly_domain::{AuthMethod, HostProfile};
use shelly_vault::{VaultStore, Zeroizing};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

fn live_settings() -> Result<(HostProfile, Zeroizing<String>, Vec<String>)> {
    let path = std::env::var("SHELLY_TEST_SSH_CONFIG")
        .context("set SHELLY_TEST_SSH_CONFIG to the local ip/port/user/key file")?;
    let raw = Zeroizing::new(std::fs::read_to_string(path)?);
    let values: HashMap<_, _> = raw
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once([':', '=', '：'])?;
            Some((key.trim(), value.trim()))
        })
        .collect();
    let host = HostProfile {
        alias: "manual-linux-acceptance".into(),
        hostname: values.get("ip").context("missing ip")?.to_string(),
        port: values.get("port").context("missing port")?.parse()?,
        username: values.get("user").context("missing user")?.to_string(),
        auth_method: AuthMethod::Password,
        ..Default::default()
    };
    let secret = if let Ok(path) = std::env::var("SHELLY_TEST_PASSWORD_FILE") {
        read_password_file(&path)?
    } else {
        Zeroizing::new(
            values
                .get("key")
                .context("set SHELLY_TEST_PASSWORD_FILE or provide an inline key")?
                .to_string(),
        )
    };
    let known = std::fs::read_to_string(
        std::env::var("SHELLY_TEST_KNOWN_HOSTS")
            .context("set SHELLY_TEST_KNOWN_HOSTS to a trusted host-only key extract")?,
    )?;
    let fingerprints: Vec<_> = known
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            fields.next()?;
            let algorithm = fields.next()?;
            let encoded = fields.next()?;
            PublicKey::from_openssh(&format!("{algorithm} {encoded}"))
                .ok()
                .map(|key| key.fingerprint(HashAlg::Sha256).to_string())
        })
        .collect();
    ensure!(
        !fingerprints.is_empty(),
        "the known-host extract contains no valid public keys"
    );
    Ok((host, secret, fingerprints))
}

fn read_password_file(path: impl AsRef<std::path::Path>) -> Result<Zeroizing<String>> {
    let raw = Zeroizing::new(std::fs::read_to_string(path)?);
    let password = raw
        .strip_prefix('\u{feff}')
        .unwrap_or(&raw)
        .trim_end_matches(['\r', '\n']);
    ensure!(
        !password.contains(['\r', '\n']),
        "password file must contain exactly one line"
    );
    ensure!(!password.is_empty(), "password file is empty");
    Ok(Zeroizing::new(password.to_owned()))
}

#[test]
fn separate_password_file_preserves_spaces_and_strips_only_bom_and_line_ending() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("password.txt");
    std::fs::write(&path, "\u{feff} leading and trailing \r\n").unwrap();
    assert_eq!(
        read_password_file(&path).unwrap().as_str(),
        " leading and trailing "
    );
    std::fs::write(&path, "first\nsecond").unwrap();
    assert!(read_password_file(&path).is_err());
}

async fn command(session: &SshSession, command: &str) -> Result<String> {
    tokio::time::timeout(Duration::from_secs(45), async {
        let mut guard = PendingChannel::open(session.handle.clone()).await?;
        let channel = guard.0.as_mut().unwrap();
        let mut output = Vec::new();
        channel.exec(true, command).await?;
        await_success(channel, &mut output, "exec rejected").await?;
        let mut status = None;
        while let Some(message) = channel.wait().await {
            match message {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    ensure!(
                        output.len() + data.len() <= 128 * 1024,
                        "test output exceeded limit"
                    );
                    output.extend_from_slice(&data);
                }
                ChannelMsg::ExitStatus { exit_status } => status = Some(exit_status),
                ChannelMsg::Close => break,
                _ => {}
            }
        }
        ensure!(
            status == Some(0),
            "test command failed: {}",
            String::from_utf8_lossy(&output)
        );
        Ok(String::from_utf8_lossy(&output).into_owned())
    })
    .await
    .context("test command timed out")?
}

#[tokio::test]
#[ignore = "requires explicit Linux test host credentials and pinned known-host keys"]
async fn live_linux_remote_files_and_concurrent_terminal() -> Result<()> {
    let (host, secret, fingerprints) = live_settings()?;
    let secret = Arc::new(secret);
    let interaction = Interaction::new(move |prompt| match prompt {
        UserPrompt::TrustHost { key, reply, .. } => {
            let trusted = fingerprints.contains(&key.fingerprint);
            eprintln!("Host key matches trusted known_hosts: {trusted}");
            let _ = reply.send(trusted);
        }
        UserPrompt::Secret { reply, .. } => {
            let _ = reply.send(Some((*secret).clone()));
        }
        UserPrompt::Keyboard { reply, .. } => {
            let _ = reply.send(None);
        }
    });
    let session =
        SshSession::connect(&host, &[], VaultStore::new_ephemeral(), interaction.clone()).await?;
    let environment = command(&session, "uname -s; printf 'uid='; id -u; for tool in vim htop btop tmux python3 sudo; do command -v \"$tool\" || true; done").await?;
    ensure!(
        environment.starts_with("Linux"),
        "the supplied host is not Linux"
    );
    eprintln!("{environment}");
    let sftp = Sftp::new(&session, false, host.alias.clone(), interaction.clone());
    let root = format!("/tmp/shelly-qa-{}", uuid::Uuid::new_v4());
    sftp.mkdir(&root).await?;
    let file = format!("{root}/deploy '中文.sh");
    let transfer = format!("{root}/payload.bin");
    let renamed = format!("{root}/renamed.sh");
    let checks: Result<()> = async {
        sftp.create_file(&file).await?;
        let original = sftp.read_document(&file).await?;
        let bytes = "#!/bin/sh\nprintf '你好 Shelly\\n'\n".as_bytes();
        let start = Instant::now();
        let saved = sftp.save_document(&original, bytes).await?;
        eprintln!("Atomic save round trip: {} ms", start.elapsed().as_millis());
        ensure!(saved.bytes == bytes, "remote bytes changed");
        ensure!(saved.version.permissions == original.version.permissions && saved.version.uid == original.version.uid && saved.version.gid == original.version.gid, "mode or owner changed");
        let stale = sftp.save_document(&original, b"stale overwrite").await.unwrap_err();
        ensure!(stale.is::<SaveConflict>(), "stale save was not rejected as a conflict");
        let quoted = shelly_domain::shell_quote(&file);
        let output = command(&session, &format!("sh {quoted}")).await?;
        ensure!(output.contains("你好 Shelly"), "script output mismatch");
        let elevated = Sftp::new(&session, true, host.alias.clone(), interaction.clone());
        ensure!(!elevated.list(&root).await?.files.is_empty(), "sudo SFTP directory is empty");
        eprintln!("SFTP list, UTF-8/LF save, mode/owner, stale conflict, script execution and sudo subsystem passed");

        let local = tempfile::tempdir()?;
        let source = local.path().join("source.bin");
        let destination = local.path().join("download.bin");
        let chunk: Vec<u8> = (0..65536).map(|i| (i % 251) as u8).collect();
        {
            use std::io::Write;
            let mut output = std::fs::File::create(&source)?;
            for _ in 0..256 { output.write_all(&chunk)?; }
        }
        let start = Instant::now();
        let stream = async {
            sftp.upload(&source, &transfer, |done, total| {
                if done % (4 * 1024 * 1024) == 0 || done == total { eprintln!("Upload {done}/{total}"); }
            }).await?;
            sftp.download(&transfer, &destination, |done, total| {
                if done % (4 * 1024 * 1024) == 0 || done == total { eprintln!("Download {done}/{total}"); }
            }).await?;
            ensure!(std::fs::read(&source)? == std::fs::read(&destination)?, "transfer changed bytes");
            Ok::<_, anyhow::Error>(())
        };
        let input = async {
            for index in 0..6 {
                let output = command(&session, "printf interactive-ok").await?;
                ensure!(output == "interactive-ok", "concurrent terminal output mismatch");
                eprintln!("Interactive exec {index} passed while transferring");
            }
            Ok::<_, anyhow::Error>(())
        };
        tokio::try_join!(stream, input)?;
        eprintln!("16 MiB upload + download with concurrent shell commands: {} ms", start.elapsed().as_millis());
        sftp.rename(&file, &renamed).await?;
        ensure!(sftp.read_document(&renamed).await?.bytes == bytes, "rename changed content");
        Ok(())
    }.await;
    // This path was created above; remove individual files and then the empty directory.
    for path in [&file, &renamed, &transfer] {
        let _ = sftp.remove(path).await;
    }
    let cleanup = sftp.remove(&root).await;
    session.disconnect().await;
    checks?;
    cleanup.context("test directory cleanup failed")?;
    eprintln!("Remote test directory cleaned up");
    Ok(())
}
