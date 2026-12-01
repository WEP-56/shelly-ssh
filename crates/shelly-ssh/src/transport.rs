//! Keep socket reads progressing while russh flushes a batch of outbound packets.
//! Its protocol loop awaits that flush before polling its next read; two peers
//! simultaneously filling their socket send buffers would otherwise wait on each other.
use std::{
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, DuplexStream, ReadBuf, WriteHalf};

// Shelly opens two PTYs and one shared SFTP channel, each advertising a 2 MiB
// receive window. This bounded buffer can drain those windows plus control packets.
// DuplexStream allocates storage as bytes arrive, rather than eagerly allocating 8 MiB.
const READ_AHEAD_LIMIT: usize = 8 * 1024 * 1024;

pub(crate) struct ReadAhead<T: AsyncRead + AsyncWrite + Unpin> {
    reader: DuplexStream,
    writer: WriteHalf<T>,
    pump: tokio::task::JoinHandle<()>,
}
impl<T: AsyncRead + AsyncWrite + Unpin + Send + 'static> ReadAhead<T> {
    pub(crate) fn new(stream: T) -> Self {
        let (mut source, writer) = tokio::io::split(stream);
        let (reader, mut sink) = tokio::io::duplex(READ_AHEAD_LIMIT);
        let pump = crate::runtime().spawn(async move {
            let _ = tokio::io::copy(&mut source, &mut sink).await;
        });
        Self {
            reader,
            writer,
            pump,
        }
    }
}
impl<T: AsyncRead + AsyncWrite + Unpin> Drop for ReadAhead<T> {
    fn drop(&mut self) {
        self.pump.abort();
    }
}
impl<T: AsyncRead + AsyncWrite + Unpin> AsyncRead for ReadAhead<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.reader).poll_read(cx, buf)
    }
}
impl<T: AsyncRead + AsyncWrite + Unpin> AsyncWrite for ReadAhead<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.writer).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.writer).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.writer).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn simultaneous_batches_larger_than_socket_buffers_make_progress() {
        let (client, mut peer) = tokio::io::duplex(64);
        let mut client = ReadAhead::new(client);
        let exchange = async {
            let client_exchange = async {
                client.write_all(&vec![1; 8192]).await.unwrap();
                let mut reply = vec![0; 8192];
                client.read_exact(&mut reply).await.unwrap();
                assert_eq!(reply, vec![2; 8192]);
            };
            let peer_exchange = async {
                peer.write_all(&vec![2; 8192]).await.unwrap();
                let mut request = vec![0; 8192];
                peer.read_exact(&mut request).await.unwrap();
                assert_eq!(request, vec![1; 8192]);
            };
            tokio::join!(client_exchange, peer_exchange);
        };
        tokio::time::timeout(std::time::Duration::from_secs(3), exchange)
            .await
            .unwrap();
        drop(client);
        tokio::task::yield_now().await;
        let mut byte = [0];
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(1), peer.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
    }
}
