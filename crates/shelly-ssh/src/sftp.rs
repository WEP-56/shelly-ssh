//! Shared lazy SFTP channel, separate from PTY traffic. Paths always use POSIX syntax.
use crate::{
    connection::{PendingChannel, SshHandler, SshSession},
    interaction::Interaction,
};
use anyhow::{Context, Result, bail, ensure};
use russh::{ChannelMsg, client::Handle};
use russh_sftp::{
    client::{RawSftpSession, error::Error as SftpError},
    protocol::{FileAttributes, OpenFlags, Packet, StatusCode},
};
use sha2::{Digest, Sha256};
use shelly_domain::{
    FileVersion, RemoteDocument, RemoteFile, RemoteFileKind, remote_join, remote_parent,
};
use std::{future::Future, sync::Arc, time::Duration};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

mod sudo;
#[cfg(test)]
mod tests;
const CHUNK: u32 = 32 * 1024;
pub const EDIT_LIMIT: u64 = 10 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
#[error("远端文件已变化，未覆盖；可保留本地副本后重新载入远端内容")]
pub struct SaveConflict;

#[derive(Debug)]
pub struct Directory {
    pub path: String,
    pub files: Vec<RemoteFile>,
}

struct Wire {
    raw: RawSftpSession,
    atomic_rename: bool,
    fsync: bool,
}

/// One per SSH connection. Concurrent operations share the same initialized channel.
pub struct Sftp {
    handle: Arc<Handle<SshHandler>>,
    elevated: bool,
    alias: String,
    interaction: Interaction,
    wire: Mutex<Option<Arc<Wire>>>,
}

impl Sftp {
    pub fn new(
        session: &SshSession,
        elevated: bool,
        alias: String,
        interaction: Interaction,
    ) -> Self {
        Self {
            handle: session.handle.clone(),
            elevated,
            alias,
            interaction,
            wire: Mutex::new(None),
        }
    }

    async fn wire(&self) -> Result<Arc<Wire>> {
        let mut cached = self.wire.lock().await;
        if let Some(wire) = &*cached {
            return Ok(wire.clone());
        }
        ensure!(!self.handle.is_closed(), "SSH 已断开，请重连会话");
        let wire = self
            .interaction
            .with_timeout(Duration::from_secs(30), async {
                let mut guard = PendingChannel::open(self.handle.clone()).await?;
                let channel = guard.0.as_mut().unwrap();
                if self.elevated {
                    sudo::start(channel, &self.alias, &self.interaction).await?;
                } else {
                    channel.request_subsystem(true, "sftp").await?;
                    loop {
                        match channel.wait().await {
                            Some(ChannelMsg::Success) => break,
                            Some(ChannelMsg::Failure) => bail!("服务器拒绝 SFTP 子系统"),
                            Some(ChannelMsg::Close) | None => bail!("SFTP 握手时连接关闭"),
                            Some(ChannelMsg::Data { .. }) => bail!("SFTP 握手前收到非协议输出"),
                            _ => {}
                        }
                    }
                }
                let raw = RawSftpSession::new(guard.0.take().unwrap().into_stream());
                raw.set_timeout(20);
                let version = raw.init().await.context("SFTP 协议握手失败")?;
                Ok(Arc::new(Wire {
                    atomic_rename: version
                        .extensions
                        .get("posix-rename@openssh.com")
                        .is_some_and(|v| v == "1"),
                    fsync: version
                        .extensions
                        .get("fsync@openssh.com")
                        .is_some_and(|v| v == "1"),
                    raw,
                }))
            })
            .await?;
        *cached = Some(wire.clone());
        Ok(wire)
    }

    /// Only pure reads retry after a broken channel. Never replay a write after an uncertain reply.
    async fn perform<T, F, Fut>(&self, retry_read: bool, f: F) -> Result<T>
    where
        F: Fn(Arc<Wire>) -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        for attempt in 0..2 {
            let wire = self.wire().await?;
            match f(wire.clone()).await {
                Ok(value) => return Ok(value),
                Err(error) => {
                    let broken = error
                        .chain()
                        .filter_map(|e| e.downcast_ref::<SftpError>())
                        .any(|e| match e {
                            SftpError::Status(s) => matches!(
                                s.status_code,
                                StatusCode::NoConnection | StatusCode::ConnectionLost
                            ),
                            SftpError::Limited(_) => false,
                            _ => true,
                        });
                    if broken {
                        let mut cache = self.wire.lock().await;
                        if cache.as_ref().is_some_and(|w| Arc::ptr_eq(w, &wire)) {
                            cache.take();
                            let _ = wire.raw.close_session();
                        }
                    }
                    if !broken || !retry_read || attempt == 1 {
                        return Err(error);
                    }
                }
            }
        }
        unreachable!()
    }

    pub async fn list(&self, path: &str) -> Result<Directory> {
        self.perform(true, |wire| async move {
            let requested = path;
            let path = resolve(&wire, path).await?;
            let mut guard = RemoteHandle::open(
                wire.clone(),
                path.clone(),
                None,
                FileAttributes::default(),
                None,
            )
            .await?;
            let mut files = Vec::new();
            loop {
                match wire.raw.readdir(guard.id()).await {
                    Ok(batch) => {
                        for entry in batch.files {
                            let name = entry.filename;
                            if name == "." || name == ".." {
                                continue;
                            }
                            ensure!(
                                !name.contains('/') && !name.contains('\0'),
                                "服务器返回了无效文件名"
                            );
                            let full = remote_join(
                                if requested.starts_with('/') {
                                    requested
                                } else {
                                    &path
                                },
                                &name,
                            );
                            let mut attrs = entry.attrs;
                            // A symlink may point to a directory; display that directory, without recursing here.
                            if attrs.file_type().is_symlink() {
                                if let Ok(target) = wire.raw.stat(&full).await {
                                    attrs = target.attrs;
                                }
                            }
                            files.push(RemoteFile {
                                id: full,
                                name,
                                kind: if attrs.file_type().is_dir() {
                                    RemoteFileKind::Dir
                                } else {
                                    RemoteFileKind::File
                                },
                                size: attrs.size.map(shelly_domain::format_size),
                                modified: attrs
                                    .mtime
                                    .and_then(|n| {
                                        time::OffsetDateTime::from_unix_timestamp(n as i64).ok()
                                    })
                                    .map(|date| {
                                        format!(
                                            "{:04}-{:02}-{:02} {:02}:{:02} UTC",
                                            date.year(),
                                            date.month() as u8,
                                            date.day(),
                                            date.hour(),
                                            date.minute()
                                        )
                                    })
                                    .unwrap_or_default(),
                                permissions: attrs.permissions().to_string(),
                                content: None,
                                children: Vec::new(),
                            });
                            ensure!(
                                files.len() <= 100_000,
                                "目录超过 100,000 项，请选择更小的子目录"
                            );
                        }
                    }
                    Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => break,
                    Err(error) => return Err(error.into()),
                }
            }
            guard.close().await?;
            files.sort_by(|a, b| (!a.is_dir(), &a.name).cmp(&(!b.is_dir(), &b.name)));
            Ok(Directory { path, files })
        })
        .await
    }

    pub async fn read_document(&self, path: &str) -> Result<RemoteDocument> {
        self.perform(true, |wire| async move { read_document(&wire, path).await })
            .await
    }

    /// Upload to a private sibling, preserve owner/mode, recheck the source, then atomic rename.
    /// SFTP v3 has no compare-and-swap; an external writer can still race the final check.
    pub async fn save_document(
        &self,
        original: &RemoteDocument,
        bytes: &[u8],
    ) -> Result<RemoteDocument> {
        ensure!(bytes.len() as u64 <= EDIT_LIMIT, "编辑器保存上限为 10 MiB");
        self.perform(false, |wire| async move {
            ensure!(
                wire.atomic_rename,
                "服务器不支持原子替换，原文件未修改；请先导出本地副本"
            );
            let current = read_document(&wire, &original.path).await?;
            if current.resolved_path != original.resolved_path
                || current.version != original.version
            {
                return Err(SaveConflict.into());
            }
            let target = &original.resolved_path;
            let temp = remote_join(
                remote_parent(target),
                &format!(".shelly-{}.tmp", uuid::Uuid::new_v4()),
            );
            let mut guard = RemoteHandle::open(
                wire.clone(),
                temp.clone(),
                Some(OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE),
                FileAttributes {
                    permissions: Some(0o600),
                    ..Default::default()
                },
                Some(temp.clone()),
            )
            .await?;
            for (i, chunk) in bytes.chunks(CHUNK as usize).enumerate() {
                wire.raw
                    .write(guard.id(), i as u64 * CHUNK as u64, chunk.to_vec())
                    .await?;
            }
            // Chown can clear setuid/setgid: restore ownership before permissions.
            let temp_attrs = wire.raw.fstat(guard.id()).await?.attrs;
            if temp_attrs.uid != original.version.uid || temp_attrs.gid != original.version.gid {
                wire.raw
                    .fsetstat(
                        guard.id(),
                        FileAttributes {
                            uid: original.version.uid,
                            gid: original.version.gid,
                            ..Default::default()
                        },
                    )
                    .await
                    .context("无法保留远端所有者，原文件未修改")?;
            }
            wire.raw
                .fsetstat(
                    guard.id(),
                    FileAttributes {
                        permissions: original.version.permissions.map(|p| p & 0o7777),
                        ..Default::default()
                    },
                )
                .await
                .context("无法保留远端权限，原文件未修改")?;
            if wire.fsync {
                wire.raw.fsync(guard.id()).await?;
            }
            guard.close().await?;
            let check = read_document(&wire, &original.path).await?;
            if check.resolved_path != original.resolved_path || check.version != original.version {
                return Err(SaveConflict.into());
            }
            let mut data = Vec::new();
            for path in [&temp, target] {
                data.extend_from_slice(&(path.len() as u32).to_be_bytes());
                data.extend_from_slice(path.as_bytes());
            }
            match wire.raw.extended("posix-rename@openssh.com", data).await? {
                Packet::Status(s) if s.status_code == StatusCode::Ok => {}
                Packet::Status(s) => return Err(SftpError::Status(s).into()),
                _ => bail!("服务器未确认原子替换"),
            }
            guard.cleanup = None;
            let saved = read_document(&wire, &original.path)
                .await
                .context("已替换文件，但重新读取失败；请刷新后核对")?;
            ensure!(
                saved.bytes == bytes,
                "保存后远端内容再次发生变化，请重新读取核对"
            );
            Ok(saved)
        })
        .await
    }

    pub async fn create_file(&self, path: &str) -> Result<()> {
        self.perform(false, |wire| async move {
            RemoteHandle::open(
                wire,
                path.into(),
                Some(OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE),
                FileAttributes {
                    permissions: Some(0o600),
                    ..Default::default()
                },
                None,
            )
            .await?
            .close()
            .await
        })
        .await
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        self.perform(false, |wire| async move {
            wire.raw
                .mkdir(
                    path,
                    FileAttributes {
                        permissions: Some(0o755),
                        ..Default::default()
                    },
                )
                .await?;
            Ok(())
        })
        .await
    }
    pub async fn rename(&self, from: &str, to: &str) -> Result<()> {
        self.perform(false, |wire| async move {
            absent(&wire, to).await?;
            wire.raw.rename(from, to).await?;
            Ok(())
        })
        .await
    }
    pub async fn remove(&self, path: &str) -> Result<()> {
        self.perform(false, |wire| async move {
            let attrs = wire.raw.lstat(path).await?.attrs;
            if attrs.file_type().is_dir() {
                wire.raw.rmdir(path).await?;
            } else {
                wire.raw.remove(path).await?;
            }
            Ok(())
        })
        .await
    }

    pub async fn upload(
        &self,
        local: &std::path::Path,
        remote: &str,
        progress: impl Fn(u64, u64),
    ) -> Result<()> {
        let progress = &progress;
        self.perform(false, |wire| async move {
            absent(&wire, remote).await?;
            let mut source = tokio::fs::File::open(local).await?;
            let before = source.metadata().await?;
            ensure!(before.is_file(), "只能上传普通文件");
            let temp = remote_join(
                remote_parent(remote),
                &format!(".shelly-{}.upload", uuid::Uuid::new_v4()),
            );
            let mut guard = RemoteHandle::open(
                wire.clone(),
                temp.clone(),
                Some(OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE),
                FileAttributes {
                    permissions: Some(0o600),
                    ..Default::default()
                },
                Some(temp.clone()),
            )
            .await?;
            let mut buffer = vec![0u8; CHUNK as usize];
            let mut offset = 0;
            progress(0, before.len());
            loop {
                let n = source.read(&mut buffer).await?;
                if n == 0 {
                    break;
                }
                wire.raw
                    .write(guard.id(), offset, buffer[..n].to_vec())
                    .await?;
                offset += n as u64;
                progress(offset, before.len());
            }
            let after = source.metadata().await?;
            ensure!(
                offset == before.len()
                    && after.len() == before.len()
                    && after.modified().ok() == before.modified().ok(),
                "上传过程中本地文件变化，未发布目标文件"
            );
            if wire.fsync {
                wire.raw.fsync(guard.id()).await?;
            }
            guard.close().await?;
            absent(&wire, remote).await?;
            // SFTP v3 RENAME must fail when newpath already exists.
            wire.raw.rename(&temp, remote).await?;
            guard.cleanup = None;
            Ok(())
        })
        .await
    }

    pub async fn download(
        &self,
        remote: &str,
        local: &std::path::Path,
        progress: impl Fn(u64, u64),
    ) -> Result<()> {
        let progress = &progress;
        self.perform(false, |wire| async move {
            let attrs = wire.raw.stat(remote).await?.attrs;
            ensure!(attrs.file_type().is_file(), "只能下载普通文件");
            ensure!(
                !tokio::fs::try_exists(local).await?,
                "本地目标已存在，请选择新文件名"
            );
            let directory = local.parent().context("本地目标缺少目录")?.to_owned();
            let temp =
                tokio::task::spawn_blocking(move || tempfile::NamedTempFile::new_in(directory))
                    .await??;
            let mut output = tokio::fs::File::from_std(temp.reopen()?);
            let mut guard = RemoteHandle::open(
                wire.clone(),
                remote.into(),
                Some(OpenFlags::READ),
                FileAttributes::default(),
                None,
            )
            .await?;
            let mut offset = 0;
            progress(0, attrs.size.unwrap_or(0));
            loop {
                match wire.raw.read(guard.id(), offset, CHUNK).await {
                    Ok(data) if !data.data.is_empty() => {
                        output.write_all(&data.data).await?;
                        offset += data.data.len() as u64;
                        progress(offset, attrs.size.unwrap_or(offset));
                    }
                    Ok(_) => break,
                    Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => break,
                    Err(e) => return Err(e.into()),
                }
            }
            let after = wire.raw.fstat(guard.id()).await?.attrs;
            ensure!(
                after.size == attrs.size
                    && after.mtime == attrs.mtime
                    && attrs.size.is_none_or(|n| n == offset),
                "下载期间远端文件变化，未发布本地文件"
            );
            guard.close().await?;
            output.sync_all().await?;
            drop(output);
            let target = local.to_owned();
            tokio::task::spawn_blocking(move || temp.persist_noclobber(target)).await??;
            Ok(())
        })
        .await
    }
}

async fn absent(wire: &Wire, path: &str) -> Result<()> {
    match wire.raw.lstat(path).await {
        Err(SftpError::Status(s)) if s.status_code == StatusCode::NoSuchFile => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => bail!("目标文件已存在，请选择新文件名"),
    }
}

async fn resolve(wire: &Wire, path: &str) -> Result<String> {
    ensure!(!path.contains('\0'), "路径不能包含 NUL");
    let name = wire.raw.realpath(path).await?;
    let path = name
        .files
        .into_iter()
        .next()
        .context("服务器未返回路径")?
        .filename;
    ensure!(
        path.starts_with('/') && !path.contains('\0'),
        "服务器未返回有效的 POSIX 绝对路径"
    );
    Ok(path)
}

async fn read_document(wire: &Arc<Wire>, path: &str) -> Result<RemoteDocument> {
    let resolved_path = resolve(wire, path).await?;
    let before = wire.raw.stat(&resolved_path).await?.attrs;
    ensure!(before.file_type().is_file(), "仅支持编辑普通文件");
    ensure!(
        before.size.unwrap_or(0) <= EDIT_LIMIT,
        "文件超过 10 MiB，请下载后编辑"
    );
    let mut guard = RemoteHandle::open(
        wire.clone(),
        resolved_path.clone(),
        Some(OpenFlags::READ),
        FileAttributes::default(),
        None,
    )
    .await?;
    let mut bytes = Vec::new();
    loop {
        match wire.raw.read(guard.id(), bytes.len() as u64, CHUNK).await {
            Ok(data) if !data.data.is_empty() => {
                ensure!(
                    bytes.len() + data.data.len() <= EDIT_LIMIT as usize,
                    "文件超过 10 MiB，请下载后编辑"
                );
                bytes.extend_from_slice(&data.data);
            }
            Ok(_) => break,
            Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => break,
            Err(error) => return Err(error.into()),
        }
    }
    let after = wire.raw.fstat(guard.id()).await?.attrs;
    guard.close().await?;
    let version = stamp(&before, &bytes);
    ensure!(
        version == stamp(&after, &bytes) && after.size.is_none_or(|n| n == bytes.len() as u64),
        "读取期间远端文件发生变化，请重试"
    );
    Ok(RemoteDocument {
        path: path.into(),
        resolved_path,
        bytes,
        version,
    })
}

fn stamp(attrs: &FileAttributes, bytes: &[u8]) -> FileVersion {
    FileVersion {
        hash: Sha256::digest(bytes).into(),
        size: attrs.size.unwrap_or(bytes.len() as u64),
        mtime: attrs.mtime,
        permissions: attrs.permissions,
        uid: attrs.uid,
        gid: attrs.gid,
    }
}

/// Drop also handles task cancellation, cleaning temporary uploads after the handle closes.
struct RemoteHandle {
    wire: Arc<Wire>,
    handle: Option<String>,
    cleanup: Option<String>,
}
impl RemoteHandle {
    /// A cancelled open still consumes the reply and closes its handle. Dropping an open
    /// future directly would lose the server's opaque handle and leak it until disconnect.
    async fn open(
        wire: Arc<Wire>,
        path: String,
        flags: Option<OpenFlags>,
        attrs: FileAttributes,
        cleanup: Option<String>,
    ) -> Result<Self> {
        tokio::spawn(async move {
            let result = if let Some(flags) = flags {
                wire.raw.open(path, flags, attrs).await
            } else {
                wire.raw.opendir(path).await
            };
            match result {
                Ok(handle) => Ok(Self::new(wire, handle.handle, cleanup)),
                Err(error) => {
                    if !matches!(error, SftpError::Status(_) | SftpError::Limited(_)) {
                        let _ = wire.raw.close_session();
                    }
                    Err(error.into())
                }
            }
        })
        .await?
    }
    fn new(wire: Arc<Wire>, handle: String, cleanup: Option<String>) -> Self {
        Self {
            wire,
            handle: Some(handle),
            cleanup,
        }
    }
    fn id(&self) -> &str {
        self.handle.as_deref().expect("open SFTP handle")
    }
    async fn close(&mut self) -> Result<()> {
        if let Some(handle) = &self.handle {
            self.wire.raw.close(handle).await?;
            self.handle = None;
        }
        Ok(())
    }
}
impl Drop for RemoteHandle {
    fn drop(&mut self) {
        let handle = self.handle.take();
        let path = self.cleanup.take();
        let wire = self.wire.clone();
        if handle.is_none() && path.is_none() {
            return;
        }
        crate::runtime().spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(25), async {
                if let Some(handle) = handle {
                    let _ = wire.raw.close(handle).await;
                }
                if let Some(path) = path {
                    let _ = wire.raw.remove(path).await;
                }
            })
            .await;
        });
    }
}
