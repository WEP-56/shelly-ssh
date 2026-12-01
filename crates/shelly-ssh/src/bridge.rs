//! 每个 PTY 独立读写与关闭；关闭分屏不调用共享连接的 disconnect。

use crate::connection::{Shell, SshHandler};
use russh::{
    ChannelMsg, ChannelWriteHalf,
    client::{Handle, Msg},
};
use std::{sync::Arc, time::Duration};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub enum ShellOutput {
    Data(Vec<u8>),
    Exit(u32),
    Closed,
    Error(String),
}

pub struct SshBridge {
    pub input: mpsc::Sender<Vec<u8>>,
    pub size: watch::Sender<(u16, u16)>,
    cancel: CancellationToken,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl SshBridge {
    pub fn spawn(
        handle: Arc<Handle<SshHandler>>,
        shell: Shell,
        cols: u16,
        rows: u16,
    ) -> (Self, mpsc::Receiver<ShellOutput>) {
        let (input, input_rx) = mpsc::channel(64);
        let (size, size_rx) = watch::channel((cols, rows));
        let (output, receiver) = mpsc::channel(64);
        let cancel = CancellationToken::new();
        let task = crate::runtime().spawn(run(
            handle,
            shell,
            input_rx,
            size_rx,
            output,
            cancel.clone(),
        ));
        (
            Self {
                input,
                size,
                cancel,
                task: Some(task),
            },
            receiver,
        )
    }
    pub fn close(&self) {
        self.cancel.cancel();
    }
}

impl Drop for SshBridge {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(task) = self.task.take() {
            let abort = task.abort_handle();
            crate::runtime().spawn(async move {
                if tokio::time::timeout(Duration::from_secs(2), task)
                    .await
                    .is_err()
                {
                    abort.abort();
                }
            });
        }
    }
}

async fn run(
    _handle: Arc<Handle<SshHandler>>,
    shell: Shell,
    mut input: mpsc::Receiver<Vec<u8>>,
    mut size: watch::Receiver<(u16, u16)>,
    output: mpsc::Sender<ShellOutput>,
    cancel: CancellationToken,
) {
    let Shell {
        channel,
        initial_output,
    } = shell;
    let (mut reader, writer) = channel.split();
    let send = async {
        while let Some(data) = input.recv().await {
            for chunk in data.chunks(16 * 1024) {
                writer.data_bytes(chunk.to_vec()).await?;
                // Give transport reads and other channels a scheduling turn during large pastes.
                tokio::task::yield_now().await;
            }
        }
        Ok::<(), russh::Error>(())
    };
    let resize = async {
        while size.changed().await.is_ok() {
            let (cols, rows) = *size.borrow_and_update();
            writer
                .window_change(cols.max(1) as u32, rows.max(1) as u32, 0, 0)
                .await?;
        }
        Ok::<(), russh::Error>(())
    };
    let receive = async {
        if !initial_output.is_empty() {
            output.send(ShellOutput::Data(initial_output)).await.ok();
        }
        while let Some(message) = reader.wait().await {
            match message {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    if output.send(ShellOutput::Data(data.to_vec())).await.is_err() {
                        break;
                    }
                }
                ChannelMsg::ExitStatus { exit_status } => {
                    output.send(ShellOutput::Exit(exit_status)).await.ok();
                }
                ChannelMsg::Close => break,
                ChannelMsg::ExitSignal { signal_name, .. } => {
                    output
                        .send(ShellOutput::Error(format!(
                            "远端进程因 {signal_name:?} 退出"
                        )))
                        .await
                        .ok();
                }
                _ => {}
            }
        }
        Ok::<(), russh::Error>(())
    };
    let result = tokio::select! {
        biased;
        _=cancel.cancelled()=>Ok(()),
        result=receive=>result,
        result=send=>result,
        result=resize=>result,
    };
    if let Err(error) = result {
        let _ = output.try_send(ShellOutput::Error(error.to_string()));
    }
    close_channel(&writer).await;
    let _ = output.try_send(ShellOutput::Closed);
}

async fn close_channel(channel: &ChannelWriteHalf<Msg>) {
    let _ = tokio::time::timeout(Duration::from_millis(500), async {
        let _ = channel.eof().await;
        let _ = channel.close().await;
    })
    .await;
}
