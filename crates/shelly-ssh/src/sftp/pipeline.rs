//! Bounded request windows for high-latency links. Futures stay inside the caller:
//! cancellation drops them before RemoteHandle queues CLOSE and temporary-file cleanup.
use super::{CHUNK, SftpError, StatusCode, Wire};
use anyhow::{Result, ensure};
use futures_util::{StreamExt, stream::FuturesOrdered};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

// Bound replies waiting for an earlier offset as well as requests on the wire.
// Keep upload data at 256 KiB and download replies at 128 KiB to leave room for
// interactive SSH messages. Larger windows queued seconds of latency on the WAN.
const WRITE_DEPTH: usize = 8;
const READ_DEPTH: usize = 4;

pub(super) async fn write(
    wire: &Wire,
    handle: &str,
    source: &mut (impl AsyncRead + Unpin),
    size: u64,
    progress: &impl Fn(u64),
) -> Result<u64> {
    let mut pending = FuturesOrdered::new();
    let mut offset = 0;
    let mut confirmed = 0;
    let mut buffer = vec![0; CHUNK as usize];
    loop {
        let n = source.read(&mut buffer).await?;
        if n == 0 {
            break;
        }
        ensure!(
            n as u64 <= size.saturating_sub(offset),
            "上传过程中本地文件变大，未发布目标文件"
        );
        pending.push_back(write_chunk(wire, handle, offset, buffer[..n].to_vec()));
        offset += n as u64;
        if pending.len() == WRITE_DEPTH {
            confirmed += pending.next().await.unwrap()?;
            progress(confirmed);
        }
    }
    while let Some(result) = pending.next().await {
        confirmed += result?;
        progress(confirmed);
    }
    ensure!(confirmed == size, "上传过程中本地文件变短，未发布目标文件");
    Ok(confirmed)
}

async fn write_chunk(wire: &Wire, handle: &str, offset: u64, bytes: Vec<u8>) -> Result<u64> {
    let size = bytes.len() as u64;
    wire.raw.write(handle, offset, bytes).await?;
    Ok(size)
}

pub(super) async fn read(
    wire: &Wire,
    handle: &str,
    output: &mut (impl AsyncWrite + Unpin),
    size: Option<u64>,
    limit: u64,
    progress: &impl Fn(u64),
) -> Result<u64> {
    // Include one byte beyond the advertised size/limit to detect growth without
    // speculating an entire window past a small file's end. Unknown sizes stream to EOF.
    let end = size.unwrap_or(limit).min(limit).saturating_add(1);
    let mut pending = FuturesOrdered::new();
    let mut requested = 0;
    let mut received = 0;
    loop {
        while pending.len() < READ_DEPTH && requested < end {
            let len = (end - requested).min(CHUNK as u64) as u32;
            pending.push_back(read_chunk(wire, handle, requested, len));
            requested += len as u64;
        }
        let Some(chunk) = pending.next().await else {
            break;
        };
        let (bytes, eof) = chunk?;
        received += bytes.len() as u64;
        ensure!(received <= limit, "文件超过 10 MiB，请下载后编辑");
        ensure!(
            size.is_none_or(|size| received <= size),
            "读取期间远端文件变大，请重试"
        );
        output.write_all(&bytes).await?;
        if !bytes.is_empty() {
            progress(received);
        }
        if eof {
            break;
        }
    }
    ensure!(
        size.is_none_or(|size| received == size),
        "读取期间远端文件变短，请重试"
    );
    Ok(received)
}

async fn read_chunk(wire: &Wire, handle: &str, offset: u64, len: u32) -> Result<(Vec<u8>, bool)> {
    let mut bytes = Vec::with_capacity(len as usize);
    while bytes.len() < len as usize {
        let remaining = len - bytes.len() as u32;
        match wire
            .raw
            .read(handle, offset + bytes.len() as u64, remaining)
            .await
        {
            Ok(data) => {
                ensure!(!data.data.is_empty(), "服务器返回了空的 SFTP 数据块");
                ensure!(
                    data.data.len() <= remaining as usize,
                    "服务器返回的 SFTP 数据超出请求长度"
                );
                bytes.extend_from_slice(&data.data);
            }
            Err(SftpError::Status(s)) if s.status_code == StatusCode::Eof => {
                return Ok((bytes, true));
            }
            Err(error) => return Err(error.into()),
        }
        // A short DATA packet is not EOF. Fill the gap within this range; do not
        // skip to the next prefetched offset or silently truncate the file.
    }
    Ok((bytes, false))
}
