//! 后台只投递问题；UI 回复通过 oneshot 返回，任何取消都终止认证。

use anyhow::{Context, Result, bail};
use shelly_domain::HostKey;
use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

pub enum UserPrompt {
    TrustHost {
        host_alias: String,
        key: HostKey,
        reply: oneshot::Sender<bool>,
    },
    Secret {
        host_alias: String,
        label: String,
        reply: oneshot::Sender<Option<Zeroizing<String>>>,
    },
    Keyboard {
        host_alias: String,
        name: String,
        instructions: String,
        fields: Vec<(String, bool)>,
        reply: oneshot::Sender<Option<Vec<Zeroizing<String>>>>,
    },
}

#[derive(Clone)]
pub struct Interaction {
    dispatch: Arc<dyn Fn(UserPrompt) + Send + Sync>,
    waiting: Arc<AtomicUsize>,
}

struct Waiting(Arc<AtomicUsize>);
impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Interaction {
    pub fn new(dispatch: impl Fn(UserPrompt) + Send + Sync + 'static) -> Self {
        Self {
            dispatch: Arc::new(dispatch),
            waiting: Arc::new(AtomicUsize::new(0)),
        }
    }
    fn wait(&self) -> Waiting {
        self.waiting.fetch_add(1, Ordering::SeqCst);
        Waiting(self.waiting.clone())
    }

    pub async fn trust(&self, alias: &str, key: HostKey) -> Result<bool> {
        let _waiting = self.wait();
        let (reply, rx) = oneshot::channel();
        (self.dispatch)(UserPrompt::TrustHost {
            host_alias: alias.into(),
            key,
            reply,
        });
        Ok(rx.await.unwrap_or(false))
    }
    pub async fn secret(&self, alias: &str, label: &str) -> Result<Zeroizing<String>> {
        let _waiting = self.wait();
        let (reply, rx) = oneshot::channel();
        (self.dispatch)(UserPrompt::Secret {
            host_alias: alias.into(),
            label: label.into(),
            reply,
        });
        rx.await.ok().flatten().context("用户取消了认证")
    }
    pub async fn keyboard(
        &self,
        alias: &str,
        name: String,
        instructions: String,
        fields: Vec<(String, bool)>,
    ) -> Result<Vec<Zeroizing<String>>> {
        let _waiting = self.wait();
        let (reply, rx) = oneshot::channel();
        (self.dispatch)(UserPrompt::Keyboard {
            host_alias: alias.into(),
            name,
            instructions,
            fields,
            reply,
        });
        rx.await.ok().flatten().context("用户取消了认证")
    }

    /// 网络超时不包含用户阅读指纹或输入密码的时间。
    pub async fn with_timeout<T>(
        &self,
        duration: Duration,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        tokio::pin!(work);
        let mut remaining = duration;
        loop {
            let started = std::time::Instant::now();
            let waiting_before = self.waiting.load(Ordering::SeqCst) > 0;
            tokio::select! {
                result = &mut work => return result,
                _ = tokio::time::sleep(Duration::from_millis(100)) => {
                    if !waiting_before && self.waiting.load(Ordering::SeqCst) == 0 {
                        remaining = remaining.saturating_sub(started.elapsed());
                        if remaining.is_zero() { bail!("SSH 操作超时"); }
                    }
                }
            }
        }
    }
}
