use crate::engine::{GridSize, SharedTerminal, TerminalSnapshot};
use std::sync::Arc;

#[derive(Debug)]
pub enum TerminalRequest {
    Input(Vec<u8>),
    Resize(GridSize),
}

#[derive(Clone)]
pub struct LiveTerminal {
    pub identity: u64,
    pub engine: SharedTerminal,
    pub snapshot: Arc<TerminalSnapshot>,
    send: Arc<dyn Fn(TerminalRequest) -> bool + Send + Sync>,
    /// Zero means that command suggestions are disabled.
    pub history_rows: usize,
    pub find_open: bool,
    pub find_query: String,
    pub last_mouse: Option<(usize, usize)>,
    /// Buttons whose presses were sent to this PTY (left, middle, right).
    pub mouse_buttons: [bool; 3],
    pub mouse_position: Option<(usize, usize)>,
    pub mouse_mode: crate::engine::Mode,
}
impl std::fmt::Debug for LiveTerminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveTerminal")
            .field("revision", &self.engine.revision())
            .finish()
    }
}
impl LiveTerminal {
    pub fn new(
        engine: SharedTerminal,
        send: impl Fn(TerminalRequest) -> bool + Send + Sync + 'static,
    ) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let identity = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let snapshot = Arc::new(engine.snapshot());
        Self {
            identity,
            engine,
            snapshot,
            send: Arc::new(send),
            history_rows: 0,
            find_open: false,
            find_query: String::new(),
            last_mouse: None,
            mouse_buttons: [false; 3],
            mouse_position: None,
            mouse_mode: crate::engine::Mode::empty(),
        }
    }
    pub fn refresh(&mut self) {
        if self.engine.revision() != self.snapshot.revision {
            self.snapshot = Arc::new(self.engine.snapshot());
        }
    }
    pub fn input(&self, bytes: Vec<u8>) -> bool {
        self.engine.bottom();
        (self.send)(TerminalRequest::Input(bytes))
    }
    pub fn mouse_input(&self, bytes: Vec<u8>) -> bool {
        (self.send)(TerminalRequest::Input(bytes))
    }
    pub fn resize(&self, size: GridSize) -> bool {
        if self.engine.resize(size) {
            (self.send)(TerminalRequest::Resize(size))
        } else {
            true
        }
    }
}
