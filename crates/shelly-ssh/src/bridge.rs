//! 每个 PTY 独立读写与关闭；关闭分屏不调用共享连接的 disconnect。

use crate::connection::{Shell, SshHandler};
use russh::{
    Channel, ChannelMsg,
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
        mut channel,
        initial_output,
    } = shell;
    let work = async {
        if !initial_output.is_empty() {
            output.send(ShellOutput::Data(initial_output)).await.ok();
        }
        loop {
            tokio::select! {
                data=input.recv() => {
                    let Some(data)=data else {break;};
                    for chunk in data.chunks(16*1024) {channel.data(chunk).await?;}
                }
                change=size.changed() => {
                    if change.is_err(){break;}
                    let (cols,rows)=*size.borrow_and_update();
                    channel.window_change(cols.max(1) as u32,rows.max(1) as u32,0,0).await?;
                }
                message=channel.wait() => match message {
                    Some(ChannelMsg::Data{data}) | Some(ChannelMsg::ExtendedData{data,..}) => {
                        if output.send(ShellOutput::Data(data.to_vec())).await.is_err(){break;}
                    }
                    Some(ChannelMsg::ExitStatus{exit_status}) => {output.send(ShellOutput::Exit(exit_status)).await.ok();}
                    Some(ChannelMsg::Close) | None => break,
                    Some(ChannelMsg::ExitSignal{signal_name,..}) => {output.send(ShellOutput::Error(format!("远端进程因 {signal_name:?} 退出"))).await.ok();}
                    _=>{}
                },
            }
        }
        Ok::<(), russh::Error>(())
    };
    tokio::select! {
        _=cancel.cancelled()=>{},
        result=work=>if let Err(error)=result {let _=output.try_send(ShellOutput::Error(error.to_string()));}
    }
    close_channel(&mut channel).await;
    let _ = output.try_send(ShellOutput::Closed);
}

async fn close_channel(channel: &mut Channel<Msg>) {
    let _ = tokio::time::timeout(Duration::from_millis(500), async {
        let _ = channel.eof().await;
        let _ = channel.close().await;
    })
    .await;
}
