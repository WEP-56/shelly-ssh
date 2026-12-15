//! Shelly 原生桌面应用主体（基于 CPUI CPU 光栅化引擎）。
//!
//! 本模块完整落地了 M1 的全部核心交互基座：
//! 1. Windows 无边框一体化顶栏 (`NativeTitlebar` + `shelly-win32::WindowInput` `WM_NCHITTEST` 原生拖拽/边缘缩放)；
//! 2. `Paper`（暖白宣纸）与 `Obsidian`（曜石深黑）双主题及 `Sumi Ink` / `Archival Paper` 终端表面；
//! 3. `Classic Shell` 经典终端视图 ↔ `Remote IDE` 类 VS Code 远程开发工作区的一键无缝变幻；
//! 4. 基于 `Ui::custom` + `Frame::cell_char` + `Canvas::ime()` 的自绘等宽终端与词法高亮远程编辑器；
//! 5. 完整离线单元测试覆盖（`Offscreen` 头模式渲染校验）。

mod backend;
mod desktop;
mod files;
pub mod i18n;
pub mod theme;
pub mod ui;
mod updates;
mod window_state;

use shelly_terminal::ConnectionState;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use ui::auth::{AuthPrompt, DIALOG_AUTH};

use cpui::{App, Bitmap, Edges, Frame, Locale, Options, Rect, Shortcut, ToastPosition, Ui, t};
use shelly_domain::{
    AppLanguage, AppearanceMode, AuthMethod, HostProfile, HostStatus, RemoteFile, RemoteFileKind,
    RouteConfig, SnippetItem, UserPreferences, demo_host_files, find_remote_file,
};
use shelly_editor::EditorDocument;
use shelly_terminal::{PaneSlot, SessionTab};
use shelly_vault::{VaultSnapshot, VaultStore};
use shelly_win32::{WindowHitTest, WindowInput};

use crate::i18n::install_translations;
use crate::theme::{appearance_theme, terminal_palette, to_cpui_appearance};
use crate::ui::editor_area::{
    EditorActions, TAG_REMOTE_EDITOR, paint_remote_editor, render_remote_editor_area,
};
use crate::ui::host_rail::render_host_rail;
use crate::ui::modals::{
    DIALOG_HOST_EDITOR, DIALOG_PALETTE, DIALOG_PREFERENCES, DIALOG_REMOVE_HOST,
    DIALOG_REMOVE_SNIPPET, HostFormState, PrefsTab, SnippetFormState, render_modals,
};
use crate::ui::sftp_box::{SftpActions, render_sftp_box};
use crate::ui::terminal_stage::{
    TAG_TERM_PRIMARY, TAG_TERM_SECONDARY, TerminalActions, paint_terminal_pane,
    render_bottom_terminal_drawer, render_terminal_stage,
};
use crate::ui::titlebar::{TITLEBAR_HEIGHT, TitlebarProps, render_titlebar};

const APP_ICON_PNG: &[u8] = include_bytes!("../../../icon.png");

fn responsive_split_minimum(width: f32) -> f32 {
    ((width - 5.0).max(0.0) / 2.0).min(180.0)
}

/// 启动 Shelly 桌面主窗口。
pub fn run() -> anyhow::Result<()> {
    run_with_options(LaunchOptions::default())
}

#[derive(Default)]
pub struct LaunchOptions {
    pub data_dir: Option<std::path::PathBuf>,
    pub background: bool,
    pub mcp: bool,
    pub headless: bool,
}

pub fn run_with_options(launch: LaunchOptions) -> anyhow::Result<()> {
    let data_dir = launch
        .data_dir
        .clone()
        .unwrap_or_else(VaultStore::default_data_dir);
    // Idle MCP clients should not take the profile lock, start a window,
    // install tray hooks or start any of the desktop background services.
    let pending = if launch.mcp && !launch.headless {
        let request = shelly_mcp::wait_for_supervisor(
            std::io::stdin().lock(),
            std::io::stdout().lock(),
            || {
                let _lock = desktop::lock_profile(&data_dir)?;
                Ok(VaultStore::open(&data_dir)?.load().hosts)
            },
        )?;
        let Some(request) = request else {
            return Ok(());
        };
        Some(request)
    } else {
        None
    };
    let _profile_lock = desktop::lock_profile(&data_dir)?;
    let vault = VaultStore::open(&data_dir)?;
    if launch.mcp && launch.headless {
        let interaction = shelly_ssh::interaction::Interaction::new(|_| {});
        let server = shelly_mcp::Server::new(vault.clone(), interaction);
        let result = shelly_mcp::serve(server, std::io::stdin().lock(), std::io::stdout().lock());
        shelly_ssh::runtime().block_on(vault.flush())?;
        return result.map_err(Into::into);
    }
    let snapshot = vault.load();
    let prefs = snapshot.preferences.clone();

    install_translations(prefs.language);

    let light = appearance_theme(prefs.light_theme, prefs.compact);
    let dark = appearance_theme(prefs.dark_theme, prefs.compact);
    let locale = match prefs.language {
        AppLanguage::ZhCn => Locale::zh_cn(),
        AppLanguage::EnUs => Locale::en(),
    };
    let icon = Bitmap::from_png(APP_ICON_PNG).ok();

    let mut options = Options::new("Shelly")
        .size(
            prefs.window.width.clamp(720, 4096),
            prefs.window.height.clamp(460, 2160),
        )
        .min_size(720, 460)
        .decorations(false)
        .themes(light, dark)
        .appearance(to_cpui_appearance(prefs.appearance_setting))
        .locale(locale);
    if let Some(bmp) = icon.clone() {
        options = options.icon(bmp);
    }

    let shutdown_vault = vault.clone();
    let mut app = ShellyApp::from_snapshot(vault, snapshot, icon, false);
    // A deferred supervisor opens in the foreground even with --background.
    app.start_background = launch.background && !launch.mcp;
    app.pending_mcp = pending;
    app.mcp_mode = launch.mcp;
    let result = cpui::run(options, app).map_err(|error| anyhow::anyhow!("{error}"));
    // The UI is closed now. Network tasks may still own Vault clones, so waiting
    // for the worker's final Arc alone does not guarantee settings reach disk.
    shelly_ssh::runtime().block_on(shutdown_vault.flush())?;
    let errors = shutdown_vault.take_errors();
    anyhow::ensure!(errors.is_empty(), "配置写入失败：{}", errors.join("; "));
    result
}

pub struct ShellyApp {
    demo: bool,
    backend_events: Option<backend::Events>,
    backend_tx: mpsc::Sender<backend::Envelope>,
    backend_rx: mpsc::Receiver<backend::Envelope>,
    controls: HashMap<String, backend::SessionControl>,
    backend_generation: u64,
    auth_queue: VecDeque<AuthPrompt>,
    auth_prompt: Option<AuthPrompt>,
    vault: VaultStore,
    app_icon: Option<Bitmap>,
    win32_input: Option<WindowInput>,
    hit_rects: Vec<Rect>,

    pub hosts: Vec<HostProfile>,
    pub snippets: Vec<SnippetItem>,
    pub prefs: UserPreferences,
    active_theme: AppearanceMode,
    update_status: updates::Status,
    update_tx: mpsc::Sender<updates::Status>,
    update_rx: mpsc::Receiver<updates::Status>,
    auto_update_check_started: bool,

    pub sessions: Vec<SessionTab>,
    pub active_session_id: String,
    next_seq: u64,

    pub workspace: files::Workspace,
    workspace_id: String,
    workspaces: HashMap<String, files::Workspace>,
    pending_close: Option<(String, Option<String>)>,
    pending_reload: Option<(String, String)>,
    file_form: Option<files::FileForm>,
    pending_upload: Option<(String, String)>,
    pending_download: Option<(String, String)>,
    pending_export: Option<Vec<u8>>,
    confirm_quit: bool,
    allow_quit: bool,
    native_window: Option<Arc<winit::window::Window>>,
    tray: Option<shelly_win32::desktop::Tray>,
    start_background: bool,
    startup_enabled: bool,
    startup_busy: bool,
    mcp_mode: bool,
    pending_mcp: Option<shelly_mcp::PendingSupervisor>,
    mcp: Option<shelly_mcp::Server>,
    geometry_changed: Option<std::time::Instant>,

    pub host_filter: String,
    pub bottom_term_collapsed: bool,
    layout_preferences_dirty: bool,

    // 模态框表单与游标状态
    pub palette_query: String,
    pub palette_cursor: usize,
    pub host_form: HostFormState,
    pub prefs_tab: PrefsTab,
    pub prefs_query: String,
    pub pending_remove_host_id: Option<String>,
    pub snippet_form: SnippetFormState,
    pub pending_remove_snippet_id: Option<String>,
}

impl ShellyApp {
    fn reload_document(&mut self, ui: &mut Ui<'_>, session_id: &str, doc_id: &str) {
        let workspace = self.workspace_for_mut(session_id);
        let Some(doc) = workspace.documents.iter().find(|d| d.id == doc_id) else {
            return;
        };
        if doc.saving || doc.reloading {
            return;
        }
        let command = files::FileCommand::Reload {
            doc_id: doc.id.clone(),
            path: doc.remote_path.clone(),
        };
        if self
            .controls
            .get(session_id)
            .is_some_and(|c| c.files(command))
        {
            if let Some(doc) = self
                .workspace_for_mut(session_id)
                .documents
                .iter_mut()
                .find(|d| d.id == doc_id)
            {
                doc.begin_reload();
            }
        } else {
            ui.toast(t!("files-unavailable")).danger();
        }
    }
    fn save_window(&mut self) {
        if let Some(window) = &self.native_window {
            if window_state::capture(window, &mut self.prefs.window)
                || self.geometry_changed.take().is_some()
            {
                self.persist_state();
            }
        }
    }
    fn has_unsaved_work(&self) -> bool {
        self.mcp.as_ref().is_some_and(|mcp| mcp.has_running_jobs())
            || std::iter::once(&self.workspace)
                .chain(self.workspaces.values())
                .any(|w| {
                    w.documents.iter().any(|d| d.is_modified || d.saving)
                        || w.transfers.iter().any(|t| t.result.is_none())
                })
    }
    fn target_directory(&self) -> String {
        if let Some(selected) = &self.workspace.selected_file_id {
            if let Some((file, _)) = find_remote_file(&self.workspace.files, selected, "") {
                return if file.is_dir() {
                    selected.clone()
                } else {
                    shelly_domain::remote_parent(selected).into()
                };
            }
        }
        self.workspace.root.clone()
    }

    fn open_file_form(&mut self, ui: &mut Ui<'_>, operation: files::FileOperation, path: String) {
        if self.demo || !path.starts_with('/') {
            ui.toast(t!("files-unavailable")).danger();
            return;
        }
        if !matches!(operation, files::FileOperation::Create(_))
            && self
                .workspace
                .documents
                .iter()
                .any(|d| d.remote_path == path || d.remote_path.starts_with(&format!("{path}/")))
        {
            ui.toast(t!("files-close-before-move")).danger();
            return;
        }
        let name = if matches!(operation, files::FileOperation::Rename) {
            path.rsplit('/').next().unwrap_or("").into()
        } else {
            String::new()
        };
        self.file_form = Some(files::FileForm {
            session: self.active_session_id.clone(),
            path,
            name,
            operation,
        });
        ui.open_dialog("files-operation");
    }

    fn start_transfer(
        &mut self,
        ui: &mut Ui<'_>,
        session: &str,
        upload: bool,
        local: std::path::PathBuf,
        remote: String,
    ) {
        if !remote.starts_with('/')
            || self
                .workspace_for_mut(session)
                .transfers
                .iter()
                .filter(|t| t.result.is_none())
                .count()
                >= 16
        {
            ui.toast(t!("files-unavailable")).danger();
            return;
        }
        let id = self.next_id();
        let cancel = tokio_util::sync::CancellationToken::new();
        let name = format!(
            "{} {}",
            if upload { "↑" } else { "↓" },
            remote.rsplit('/').next().unwrap_or(&remote)
        );
        let command = files::FileCommand::Transfer {
            id,
            upload,
            local,
            remote,
            cancel: cancel.clone(),
        };
        if self.controls.get(session).is_some_and(|c| c.files(command)) {
            let workspace = self.workspace_for_mut(session);
            workspace.transfers.retain(|t| t.result.is_none());
            workspace.transfers.push(files::Transfer {
                id,
                name,
                done: 0,
                total: 0,
                result: None,
                cancel,
            });
        } else {
            ui.toast(t!("files-unavailable")).danger();
        }
    }

    fn close_document(&mut self, session_id: &str, doc_id: &str) {
        let workspace = self.workspace_for_mut(session_id);
        workspace.documents.retain(|d| d.id != doc_id);
        if workspace.active_doc_id == doc_id {
            workspace.active_doc_id = workspace
                .documents
                .last()
                .map(|d| d.id.clone())
                .unwrap_or_default();
        }
    }
    fn focus_session(&mut self, id: String) {
        if self.workspace_id != id {
            let next = self.workspaces.remove(&id).unwrap_or_default();
            let old = std::mem::replace(&mut self.workspace, next);
            self.workspaces
                .insert(std::mem::replace(&mut self.workspace_id, id.clone()), old);
        }
        if self.demo && self.workspace.files.is_empty() {
            if let Some(s) = self.sessions.iter().find(|s| s.id == id) {
                self.workspace.files = demo_host_files(&s.host_id);
            }
        }
        self.active_session_id = id;
    }

    fn workspace_for_mut(&mut self, id: &str) -> &mut files::Workspace {
        if self.workspace_id == id {
            &mut self.workspace
        } else {
            self.workspaces.entry(id.into()).or_default()
        }
    }

    fn request_directory(&mut self, id: &str, path: &str) {
        if self.demo || self.workspace_for_mut(id).loading.contains(path) {
            return;
        }
        if self
            .controls
            .get(id)
            .is_some_and(|c| c.files(files::FileCommand::List(path.into())))
        {
            let workspace = self.workspace_for_mut(id);
            workspace.loading.insert(path.into());
            workspace.error = None;
        } else {
            self.workspace_for_mut(id).error = Some(t!("files-unavailable").to_string());
        }
    }

    fn receive_files(&mut self, ui: &mut Ui<'_>, id: &str, event: files::FileEvent) {
        let workspace = self.workspace_for_mut(id);
        match event {
            files::FileEvent::Listed { requested, result } => {
                workspace.loading.remove(&requested);
                match result {
                    Ok(directory) => {
                        workspace.error = None;
                        workspace.insert_directory(&requested, directory);
                    }
                    Err(error) => {
                        workspace.error = Some(error.clone());
                        ui.toast(error).danger();
                    }
                }
            }
            files::FileEvent::Opened { path, result } => {
                workspace.opening.remove(&path);
                match result {
                    Ok(doc) => {
                        workspace.active_doc_id = doc.id.clone();
                        workspace.documents.push(doc);
                    }
                    Err(error) => {
                        ui.toast(error).danger();
                    }
                }
            }
            files::FileEvent::Saved { doc_id, result } => {
                if let Some(doc) = workspace.documents.iter_mut().find(|d| d.id == doc_id) {
                    doc.saving = false;
                    match result {
                        Ok(remote) => {
                            if let Err(error) = doc.saved_remote(remote) {
                                ui.toast(error.to_string()).danger();
                            } else {
                                ui.toast(t!("files-saved")).success();
                            }
                        }
                        Err(error) => {
                            doc.remote_error = Some(error.message.clone());
                            doc.save_conflict = error.conflict;
                            ui.toast(error.message).danger();
                        }
                    }
                }
            }
            files::FileEvent::Reloaded { doc_id, result } => {
                match workspace.finish_reload(&doc_id, result) {
                    Ok(true) => {
                        ui.toast(t!("files-reloaded")).success();
                    }
                    Ok(false) => {}
                    Err(error) => {
                        ui.toast(error).danger();
                    }
                }
            }
            files::FileEvent::Changed { parent, result } => match result {
                Ok(()) => self.request_directory(id, &parent),
                Err(error) => {
                    ui.toast(error).danger();
                }
            },
            files::FileEvent::Progress { id, done, total } => {
                if let Some(transfer) = workspace.transfers.iter_mut().find(|t| t.id == id) {
                    transfer.done = done;
                    transfer.total = total;
                }
            }
            files::FileEvent::Transferred {
                id: transfer_id,
                parent,
                result,
            } => {
                if let Some(transfer) = workspace.transfers.iter_mut().find(|t| t.id == transfer_id)
                {
                    if let Err(error) = &result {
                        ui.toast(error).danger();
                    } else {
                        ui.toast(t!("files-transfer-complete")).success();
                    }
                    transfer.result = Some(result);
                }
                self.request_directory(id, &parent);
            }
        }
    }

    pub fn new_for_test() -> Self {
        let vault = VaultStore::new_ephemeral();
        let snapshot = VaultSnapshot::demo();
        install_translations(snapshot.preferences.language);
        Self::from_snapshot(vault, snapshot, None, true)
    }

    pub fn from_snapshot(
        vault: VaultStore,
        snapshot: VaultSnapshot,
        app_icon: Option<Bitmap>,
        demo: bool,
    ) -> Self {
        let hosts = snapshot.hosts;
        let snippets = snapshot.snippets;
        let prefs = snapshot.preferences;
        let active_theme = prefs.theme_for(matches!(
            prefs.appearance_setting,
            shelly_domain::AppearanceSetting::Dark
        ));

        let mut sessions = Vec::new();
        if demo && let Some(first) = hosts.first() {
            sessions.push(SessionTab::new(first, 1));
        }
        if demo && let Some(fourth) = hosts.get(3) {
            sessions.push(SessionTab::new(fourth, 2));
        }
        let active_session_id = sessions.first().map(|s| s.id.clone()).unwrap_or_default();

        let mut host_files = HashMap::new();
        for h in hosts.iter().filter(|_| demo) {
            host_files.insert(h.id.clone(), demo_host_files(&h.id));
        }

        // 预置打开 `compose.yaml` 与 `deploy.sh`，切入 Remote IDE 模式即可立即体验编辑与语法高亮
        let mut documents = Vec::new();
        if let Some(first_host) = hosts.first()
            && let Some(tree) = host_files.get(&first_host.id)
        {
            for target_id in ["f-compose", "f-deploy"] {
                if let Some((file, full_path)) = find_remote_file(tree, target_id, "")
                    && let Some(content) = &file.content
                {
                    documents.push(EditorDocument::from_remote(
                        format!("doc-{target_id}"),
                        &file.id,
                        &first_host.id,
                        &file.name,
                        full_path,
                        content,
                    ));
                }
            }
        }
        let active_doc_id = documents.first().map(|d| d.id.clone()).unwrap_or_default();

        let (backend_tx, backend_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        Self {
            demo,
            backend_events: None,
            backend_tx,
            backend_rx,
            controls: HashMap::new(),
            backend_generation: 0,
            auth_queue: VecDeque::new(),
            auth_prompt: None,
            vault,
            app_icon,
            win32_input: None,
            hit_rects: Vec::with_capacity(16),
            hosts: hosts.clone(),
            snippets,
            prefs,
            active_theme,
            update_status: updates::Status::Idle,
            update_tx,
            update_rx,
            auto_update_check_started: false,
            sessions,
            workspace_id: active_session_id.clone(),
            active_session_id,
            next_seq: 3,
            workspace: files::Workspace {
                files: hosts
                    .first()
                    .and_then(|h| host_files.remove(&h.id))
                    .unwrap_or_default(),
                selected_file_id: demo.then(|| "f-compose".into()),
                documents,
                active_doc_id,
                ..Default::default()
            },
            workspaces: HashMap::new(),
            pending_close: None,
            pending_reload: None,
            file_form: None,
            pending_upload: None,
            pending_download: None,
            pending_export: None,
            confirm_quit: false,
            allow_quit: false,
            native_window: None,
            tray: None,
            start_background: false,
            startup_enabled: false,
            startup_busy: false,
            mcp_mode: false,
            pending_mcp: None,
            mcp: None,
            geometry_changed: None,
            host_filter: String::new(),
            bottom_term_collapsed: false,
            layout_preferences_dirty: false,
            palette_query: String::new(),
            palette_cursor: 0,
            host_form: HostFormState::new_blank(),
            prefs_tab: PrefsTab::General,
            prefs_query: String::new(),
            pending_remove_host_id: None,
            snippet_form: SnippetFormState::default(),
            pending_remove_snippet_id: None,
        }
    }

    fn poll_updates(&mut self) {
        while let Ok(status) = self.update_rx.try_recv() {
            self.update_status = status;
        }
    }

    fn check_for_updates(&mut self, waker: cpui::Waker) {
        if matches!(self.update_status, updates::Status::Checking) {
            return;
        }
        self.update_status = updates::Status::Checking;
        let tx = self.update_tx.clone();
        std::thread::spawn(move || {
            let status = updates::check_latest_release();
            let _ = tx.send(status);
            waker.wake();
        });
    }

    fn persist_state(&self) {
        let snap = VaultSnapshot {
            hosts: self.hosts.clone(),
            snippets: self.snippets.clone(),
            preferences: self.prefs.clone(),
        };
        let _ = self.vault.save(&snap);
    }

    fn render_workspace_contents(
        &mut self,
        ui: &mut Ui<'_>,
        active_idx: Option<usize>,
        active_session_id: &str,
        ide_mode: bool,
    ) -> (SftpActions, TerminalActions, EditorActions) {
        let mut sftp_actions = SftpActions::default();
        let mut term_actions = TerminalActions::default();
        let mut editor_actions = EditorActions::default();
        let host_snapshot = active_idx.map(|index| self.sessions[index].host.clone());
        let files_snapshot = self.workspace.files.as_slice();
        let palette = terminal_palette(self.active_theme, self.prefs.terminal_tone);
        if let Some(index) = active_idx {
            let session = &mut self.sessions[index];
            for pane in std::iter::once(&mut session.primary).chain(&mut session.secondary) {
                if let Some(live) = &mut pane.live {
                    live.history_rows =
                        if self.prefs.history_enabled && !session.id.starts_with("mcp-") {
                            live.engine.share_history(&self.vault.command_history());
                            self.prefs.history_rows.clamp(1, 12) as usize
                        } else {
                            0
                        };
                }
            }
        }
        let font_size = self.prefs.terminal_font_size;
        let mut split_primary_width = self.prefs.terminal_split_width;

        if ide_mode {
            let available_width = ui.available_width();
            let mut explorer_width = self.prefs.ide_explorer_width;
            let mut bottom_terminal_height = self.prefs.bottom_terminal_height;
            let mut bottom_terminal_collapsed = self.bottom_term_collapsed;
            ui.resizable(&mut explorer_width)
                .min(responsive_split_minimum(available_width))
                .max(340.0)
                .first(|ui| {
                    sftp_actions = render_sftp_box(
                        ui,
                        host_snapshot.as_ref(),
                        files_snapshot,
                        &mut self.workspace.selected_file_id,
                        true,
                        active_session_id,
                        &self.workspace.root,
                        !self.workspace.loading.is_empty(),
                        self.workspace.error.as_deref(),
                        &self.workspace.transfers,
                        &self.workspace.expanded,
                        self.workspace.tree_epoch,
                    );
                })
                .second(|ui| {
                    ui.column().fill().gap(8).overflow_hidden().children(|ui| {
                        editor_actions = render_remote_editor_area(
                            ui,
                            &mut self.workspace.documents,
                            &self.workspace.active_doc_id,
                            host_snapshot.as_ref(),
                        );

                        let sess_mut = active_idx.and_then(|i| self.sessions.get_mut(i));
                        term_actions = render_bottom_terminal_drawer(
                            ui,
                            &mut bottom_terminal_height,
                            &mut bottom_terminal_collapsed,
                            sess_mut,
                            host_snapshot.as_ref(),
                            palette,
                            font_size,
                            &mut split_primary_width,
                        );
                    });
                });
            self.prefs.ide_explorer_width = explorer_width;
            self.prefs.bottom_terminal_height = bottom_terminal_height;
            self.bottom_term_collapsed = bottom_terminal_collapsed;
        } else if self.prefs.sftp_open {
            let available_width = ui.available_width();
            let mut terminal_width = available_width - self.prefs.classic_sftp_width - 5.0;
            ui.resizable(&mut terminal_width)
                .min(responsive_split_minimum(available_width))
                .first(|ui| {
                    let sess_mut = active_idx.and_then(|i| self.sessions.get_mut(i));
                    term_actions = render_terminal_stage(
                        ui,
                        sess_mut,
                        host_snapshot.as_ref(),
                        palette,
                        font_size,
                        &mut split_primary_width,
                    );
                })
                .second(|ui| {
                    sftp_actions = render_sftp_box(
                        ui,
                        host_snapshot.as_ref(),
                        files_snapshot,
                        &mut self.workspace.selected_file_id,
                        false,
                        active_session_id,
                        &self.workspace.root,
                        !self.workspace.loading.is_empty(),
                        self.workspace.error.as_deref(),
                        &self.workspace.transfers,
                        &self.workspace.expanded,
                        self.workspace.tree_epoch,
                    );
                });
            self.prefs.classic_sftp_width = available_width - terminal_width - 5.0;
        } else {
            let sess_mut = active_idx.and_then(|i| self.sessions.get_mut(i));
            term_actions = render_terminal_stage(
                ui,
                sess_mut,
                host_snapshot.as_ref(),
                palette,
                font_size,
                &mut split_primary_width,
            );
        }

        self.prefs.terminal_split_width = split_primary_width;
        (sftp_actions, term_actions, editor_actions)
    }

    fn next_id(&mut self) -> u64 {
        let id = self.next_seq;
        self.next_seq += 1;
        id
    }

    pub fn active_session_index(&self) -> Option<usize> {
        self.sessions
            .iter()
            .position(|s| s.id == self.active_session_id)
            .or_else(|| (!self.sessions.is_empty()).then_some(0))
    }

    pub fn active_host(&self) -> Option<&HostProfile> {
        let idx = self.active_session_index()?;
        Some(&self.sessions[idx].host)
    }

    pub fn open_or_focus_host(&mut self, host_id: &str, force_new_tab: bool) {
        if !force_new_tab
            && let Some(existing) = self.sessions.iter().find(|s| s.host_id == host_id)
        {
            self.focus_session(existing.id.clone());
            return;
        }
        let Some(host) = self.hosts.iter().find(|h| h.id == host_id).cloned() else {
            return;
        };
        let seq = self.next_id();
        let sess = SessionTab::new(&host, seq);
        self.focus_session(sess.id.clone());
        self.sessions.push(sess);
        if self.demo {
            self.workspace.files = demo_host_files(&host.id);
        } else {
            self.connect_session(self.sessions.len() - 1);
        }
    }

    pub fn close_session(&mut self, session_id: &str) {
        if session_id.starts_with("mcp-") {
            if let Some(session) = self.sessions.iter().find(|s| s.id == session_id) {
                if let Some(mcp) = &self.mcp {
                    let _ = mcp.disconnect(&session.host_id);
                }
            }
        }
        self.controls.remove(session_id);
        if let Some(idx) = self.sessions.iter().position(|s| s.id == session_id) {
            self.sessions.remove(idx);
            if self.active_session_id == session_id {
                self.active_session_id = self
                    .sessions
                    .get(idx.saturating_sub(1))
                    .or_else(|| self.sessions.first())
                    .map(|session| session.id.clone())
                    .unwrap_or_default();
            }
        }
        self.focus_session(self.active_session_id.clone());
        self.workspaces.remove(session_id);
    }

    pub fn toggle_split_active(&mut self) {
        if self.active_session_id.starts_with("mcp-") {
            return;
        }
        let Some(idx) = self.active_session_index() else {
            return;
        };
        let host = self.sessions[idx].host.clone();
        self.sessions[idx].toggle_split(&host);
        if !self.demo
            && let Some(control) = self.controls.get(&self.sessions[idx].id)
        {
            let session = &mut self.sessions[idx];
            if session.split_mode
                && let Some(pane) = session.secondary.as_mut()
            {
                pane.entries.clear();
                pane.live = Some(control.terminal(true));
                pane.connection_state = ConnectionState::Connecting;
            }
            control.split(session.split_mode);
        }
    }

    fn connect_session(&mut self, idx: usize) {
        if self.sessions[idx].id.starts_with("mcp-") {
            return;
        }
        let Some(events) = self.backend_events.clone() else {
            return;
        };
        let id = self.sessions[idx].id.clone();
        let workspace = self.workspace_for_mut(&id);
        workspace.interrupt_remote_work();
        workspace.loaded.clear();
        workspace.error = None;
        let session = &mut self.sessions[idx];
        self.controls.remove(&session.id);
        self.backend_generation += 1;
        let host = self
            .hosts
            .iter()
            .find(|host| host.id == session.host_id)
            .cloned()
            .unwrap_or_else(|| session.host.clone());
        session.host = host.clone();
        let control = backend::SessionControl::start(
            session.id.clone(),
            self.backend_generation,
            host,
            self.hosts.clone(),
            self.vault.clone(),
            events,
        );
        session.primary.entries.clear();
        session.primary.draft.clear();
        session.primary.live = Some(control.terminal(false));
        session.primary.connection_state = ConnectionState::Connecting;
        if session.split_mode
            && let Some(pane) = session.secondary.as_mut()
        {
            pane.entries.clear();
            pane.live = Some(control.terminal(true));
            pane.connection_state = ConnectionState::Connecting;
            control.split(true);
        }
        self.controls.insert(session.id.clone(), control);
    }

    fn poll_backend(&mut self, ui: &mut Ui<'_>) {
        if self.backend_events.is_none() {
            self.backend_events = Some(backend::Events {
                sender: self.backend_tx.clone(),
                pending: Arc::new(AtomicBool::new(false)),
                wake: ui.waker(),
            });
        }
        self.backend_events
            .as_ref()
            .unwrap()
            .pending
            .store(false, Ordering::Release);
        while let Ok(envelope) = self.backend_rx.try_recv() {
            if envelope.session_id.is_empty() {
                match envelope.event {
                    backend::Event::StartupResult(result) => {
                        self.startup_busy = false;
                        match result {
                            Ok(enabled) => self.startup_enabled = enabled,
                            Err(error) => {
                                ui.toast(error).danger();
                            }
                        }
                    }
                    backend::Event::Imported(report) => {
                        let count = report.hosts.len();
                        for mut imported in report.hosts {
                            if let Some(existing) =
                                self.hosts.iter_mut().find(|host| host.id == imported.id)
                            {
                                imported.credentials = existing.credentials.clone();
                                *existing = imported;
                            } else {
                                self.hosts.push(imported);
                            }
                        }
                        for warning in report.warnings {
                            ui.toast(warning).danger();
                        }
                        self.persist_state();
                        ui.toast(t!("host-imported", count = count)).success();
                    }
                    backend::Event::HostPrepared(host) => {
                        let host = *host;
                        let id = host.id.clone();
                        if let Some(existing) =
                            self.hosts.iter_mut().find(|existing| existing.id == id)
                        {
                            *existing = host;
                        } else {
                            self.hosts.push(host);
                            self.open_or_focus_host(&id, true);
                        }
                        self.persist_state();
                        ui.toast(t!("host-saved")).success();
                    }
                    backend::Event::Error(error) => {
                        ui.toast(error).danger();
                    }
                    backend::Event::Notice(message) => {
                        ui.toast(message).success();
                    }
                    backend::Event::Prompt(request) => {
                        if let Some(tray) = &self.tray {
                            tray.show();
                        }
                        self.auth_queue
                            .push_back(AuthPrompt::new(String::new(), 0, request))
                    }
                    _ => {}
                }
                continue;
            }
            if !self
                .controls
                .get(&envelope.session_id)
                .is_some_and(|control| control.generation == envelope.generation)
            {
                continue;
            }
            if let backend::Event::Files(event) = envelope.event {
                self.receive_files(ui, &envelope.session_id, event);
                continue;
            }
            if let backend::Event::State {
                secondary, epoch, ..
            }
            | backend::Event::PaneError {
                secondary, epoch, ..
            } = &envelope.event
            {
                if self
                    .controls
                    .get(&envelope.session_id)
                    .is_none_or(|c| c.pane_epoch(*secondary) != *epoch)
                {
                    continue;
                }
            }
            if matches!(envelope.event, backend::Event::Disconnected) {
                let workspace = self.workspace_for_mut(&envelope.session_id);
                workspace.interrupt_remote_work();
            }
            let Some(session) = self
                .sessions
                .iter_mut()
                .find(|session| session.id == envelope.session_id)
            else {
                continue;
            };
            match envelope.event {
                backend::Event::Prompt(request) => self.auth_queue.push_back(AuthPrompt::new(
                    envelope.session_id,
                    envelope.generation,
                    request,
                )),
                backend::Event::State {
                    secondary, state, ..
                } => {
                    let pane = if secondary {
                        session.secondary.as_mut()
                    } else {
                        Some(&mut session.primary)
                    };
                    if let Some(pane) = pane {
                        pane.connection_state = state;
                    }
                }
                backend::Event::Disconnected => {
                    session.primary.connection_state = ConnectionState::Disconnected;
                    if let Some(pane) = &mut session.secondary {
                        pane.connection_state = ConnectionState::Disconnected;
                    }
                }
                backend::Event::Latency(ms) => session.host.latency_ms = ms,
                backend::Event::Error(message) | backend::Event::PaneError { message, .. } => {
                    ui.toast(message).danger();
                }
                _ => {}
            }
        }
        if self.auth_prompt.as_ref().is_some_and(|prompt| {
            prompt.canceled()
                || (!prompt.session_id.is_empty()
                    && !self
                        .controls
                        .get(&prompt.session_id)
                        .is_some_and(|control| control.generation == prompt.generation))
        }) {
            self.auth_prompt = None;
            ui.close_dialog(DIALOG_AUTH);
        }
        while self.auth_prompt.is_none()
            && let Some(prompt) = self.auth_queue.pop_front()
        {
            if prompt.canceled() {
                continue;
            }
            if prompt.session_id.is_empty()
                || self
                    .controls
                    .get(&prompt.session_id)
                    .is_some_and(|control| control.generation == prompt.generation)
            {
                self.auth_prompt = Some(prompt);
                ui.open_dialog(DIALOG_AUTH);
            }
        }
    }

    pub fn set_ide_mode(&mut self, ui: &mut Ui<'_>, enable: bool) {
        let Some(idx) = self.active_session_index() else {
            return;
        };
        if self.sessions[idx].ide_mode == enable {
            return;
        }
        self.sessions[idx].ide_mode = enable;
        self.workspace.tree_epoch += 1;
        if enable {
            // 若当前窗口较窄且未最大化，自动舒展到舒适的 IDE 宽度
            let (w, h) = ui.window_size();
            if w < 1040.0 || h < 660.0 {
                ui.request_inner_size(w.max(1080.0), h.max(680.0));
            }
            ui.toast(t!("toast-switched-ide"));
        } else {
            ui.toast(t!("toast-switched-classic"));
        }
    }

    pub fn toggle_ide_mode(&mut self, ui: &mut Ui<'_>) {
        let current = self
            .active_session_index()
            .is_some_and(|i| self.sessions[i].ide_mode);
        self.set_ide_mode(ui, !current);
    }

    pub fn open_remote_file_by_id(&mut self, file_id: &str) {
        self.workspace.selected_file_id = Some(file_id.to_string());
        if let Some(existing) = self
            .workspace
            .documents
            .iter()
            .find(|d| d.file_id == file_id)
        {
            self.workspace.active_doc_id = existing.id.clone();
            return;
        }
        let Some(host) = self.active_host().cloned() else {
            return;
        };
        if !self.demo {
            if !self.workspace.opening.contains(file_id)
                && self
                    .controls
                    .get(&self.active_session_id)
                    .is_some_and(|c| c.files(files::FileCommand::Open(file_id.into())))
            {
                self.workspace.opening.insert(file_id.into());
            }
            return;
        }
        let (found_id, found_name, full_path, raw) = {
            let tree = &self.workspace.files;
            let Some((file, full_path)) = find_remote_file(tree, file_id, "") else {
                return;
            };
            if file.is_dir() {
                return;
            }
            let raw = file
                .content
                .clone()
                .unwrap_or_else(|| format!("# {}\n", file.name));
            (file.id.clone(), file.name.clone(), full_path, raw)
        };
        let seq = self.next_id();
        let doc_id = format!("doc-{found_id}-{seq}");
        let doc =
            EditorDocument::from_remote(&doc_id, &found_id, &host.id, &found_name, full_path, &raw);
        self.workspace.active_doc_id = doc_id;
        self.workspace.documents.push(doc);
    }

    fn save_document(&mut self, ui: &mut Ui<'_>, doc_id: &str) {
        let Some(doc) = self.workspace.documents.iter_mut().find(|d| d.id == doc_id) else {
            return;
        };
        if !self.demo {
            if doc.saving || doc.reloading {
                return;
            }
            if let Some(original) = doc.remote.clone() {
                let bytes = match doc.encode_bytes() {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        ui.toast(error.to_string()).danger();
                        return;
                    }
                };
                let command = files::FileCommand::Save {
                    doc_id: doc.id.clone(),
                    original,
                    bytes,
                };
                if self
                    .controls
                    .get(&self.active_session_id)
                    .is_some_and(|c| c.files(command))
                {
                    doc.begin_save();
                } else {
                    ui.toast(t!("files-unavailable")).danger();
                }
            }
            return;
        }
        let encoded = doc.encode_for_save();
        let file_id = doc.file_id.clone();
        let doc_name = doc.name.clone();
        let host_id = doc.host_id.clone();
        doc.mark_saved();

        // 同步回内存远端文件树（M4 阶段在此处投递 `BackendCommand::SaveRemoteFile` 写回 SFTP）
        update_file_content_in_tree(&mut self.workspace.files, &file_id, encoded);
        let host_alias = self
            .hosts
            .iter()
            .find(|h| h.id == host_id)
            .map_or("remote", |h| h.alias.as_str())
            .to_owned();
        ui.toast(t!("toast-saved-file", file = doc_name, host = host_alias))
            .success();
    }

    fn run_command_in_active_pane(&mut self, command: &str) -> bool {
        let Some(idx) = self.active_session_index() else {
            return false;
        };
        let host = self.sessions[idx].host.clone();
        let pane = self.sessions[idx].active_pane_mut();
        if let Some(live) = &pane.live {
            if pane.connection_state != ConnectionState::Connected {
                return false;
            }
            live.engine.history_cancel_line();
            return live
                .input(format!("{}\r", command.trim_end_matches(['\r', '\n'])).into_bytes());
        }
        {
            pane.run_command(command, &host);
        }
        true
    }

    fn create_new_remote_file(&mut self, ui: &mut Ui<'_>) {
        if !self.demo {
            self.open_file_form(
                ui,
                files::FileOperation::Create(false),
                self.target_directory(),
            );
            return;
        }
        let Some(host) = self.active_host().cloned() else {
            return;
        };
        let seq = self.next_id();
        let name = format!("script-{seq}.sh");
        let file_id = format!("f-new-{seq}");
        let new_node = RemoteFile {
            id: file_id.clone(),
            name: name.clone(),
            kind: RemoteFileKind::File,
            size: Some("42 B".into()),
            modified: "Now".into(),
            permissions: "-rwxr-xr-x".into(),
            content: Some("#!/usr/bin/env bash\necho \"Hello from Shelly\"\n".into()),
            children: vec![],
        };
        let tree = &mut self.workspace.files;
        if let Some(first_dir) = tree.iter_mut().find(|n| n.is_dir()) {
            first_dir.children.push(new_node);
        } else {
            tree.push(new_node);
        }
        self.open_remote_file_by_id(&file_id);
        ui.toast(t!("files-created", file = name, host = host.alias))
            .success();
    }

    fn quick_adhoc_connect(&mut self, target: &str, ui: &mut Ui<'_>) {
        if !self.demo {
            match shelly_vault::ssh_config::parse_target(target) {
                Ok((username, hostname, port)) => {
                    let host = HostProfile {
                        alias: hostname.clone(),
                        hostname,
                        port: port.unwrap_or(22),
                        username: username.unwrap_or_else(|| "root".into()),
                        auth_method: AuthMethod::SshAgent,
                        ..HostProfile::default()
                    };
                    let id = host.id.clone();
                    self.hosts.push(host);
                    self.open_or_focus_host(&id, true);
                }
                Err(error) => {
                    ui.toast(error).danger();
                }
            }
            return;
        }
        let (user_part, host_part) = target.split_once('@').unwrap_or(("root", target));
        let (clean_host, port) = match host_part.rsplit_once(':') {
            Some((h, p)) if !h.is_empty() => (h.trim(), p.parse::<u16>().unwrap_or(22)),
            _ => (host_part.trim(), 22),
        };
        let clean_host = if clean_host.is_empty() {
            "10.0.0.1"
        } else {
            clean_host
        };
        let clean_user = if user_part.trim().is_empty() {
            "root"
        } else {
            user_part.trim()
        };
        let alias = clean_host
            .split('.')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(clean_host)
            .to_string();

        let seq = self.next_id();
        let host = HostProfile {
            id: format!("adhoc-{seq}"),
            alias,
            group: "Quick".into(),
            hostname: clean_host.to_string(),
            port,
            username: clean_user.to_string(),
            auth_method: AuthMethod::PrivateKey,
            key_path: None,
            route: RouteConfig::Direct,
            sftp_sudo: false,
            latency_ms: 19,
            os_label: "Linux x86_64".into(),
            status: HostStatus::Connected,
            ..HostProfile::default()
        };
        let id = host.id.clone();
        self.hosts.push(host);
        self.open_or_focus_host(&id, true);
        self.persist_state();
    }

    fn apply_saved_host_form(&mut self, ui: &mut Ui<'_>) {
        if !self.demo {
            self.save_real_host(ui);
            return;
        }
        let alias = self.host_form.alias.trim().to_string();
        let hostname = self.host_form.hostname.trim().to_string();
        if alias.is_empty() || hostname.is_empty() {
            return;
        }
        let group = {
            let g = self.host_form.group.trim();
            if g.is_empty() {
                "General".to_string()
            } else {
                g.to_string()
            }
        };
        let port = self.host_form.port.trim().parse::<u16>().unwrap_or(22);
        let username = {
            let u = self.host_form.username.trim();
            if u.is_empty() {
                "root".to_string()
            } else {
                u.to_string()
            }
        };
        let auth_method = self.host_form.auth_method;

        if let Some(edit_id) = self.host_form.editing_id.clone() {
            if let Some(h) = self.hosts.iter_mut().find(|h| h.id == edit_id) {
                h.alias = alias.clone();
                h.group = group;
                h.hostname = hostname;
                h.port = port;
                h.username = username;
                h.auth_method = auth_method;
            }
            for s in &mut self.sessions {
                if s.host_id == edit_id {
                    s.title = alias.clone();
                }
            }
            ui.toast(t!("toast-updated", alias = alias)).success();
        } else {
            let seq = self.next_id();
            let id = format!("h-{seq}");
            let new_host = HostProfile {
                id: id.clone(),
                alias: alias.clone(),
                group,
                hostname,
                port,
                username,
                auth_method,
                key_path: None,
                route: RouteConfig::Direct,
                sftp_sudo: false,
                latency_ms: 22,
                os_label: "Linux x86_64".into(),
                status: HostStatus::Online,
                ..HostProfile::default()
            };
            self.hosts.push(new_host);
            self.open_or_focus_host(&id, true);
            ui.toast(t!("toast-added", alias = alias)).success();
        }
        self.persist_state();
    }

    fn apply_preferences(&mut self, ui: &mut Ui<'_>) {
        ui.set_themes(
            appearance_theme(self.prefs.light_theme, self.prefs.compact),
            appearance_theme(self.prefs.dark_theme, self.prefs.compact),
        );
        ui.set_appearance(to_cpui_appearance(self.prefs.appearance_setting));
        self.active_theme = self.prefs.theme_for(ui.theme().is_dark());
        ui.set_language(self.prefs.language.tag());
        self.persist_state();
    }

    fn save_real_host(&mut self, ui: &mut Ui<'_>) {
        let form = &mut self.host_form;
        let Some(port) = form
            .port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
        else {
            ui.toast(t!("host-invalid-port")).danger();
            return;
        };
        let mut host = form
            .editing_id
            .as_ref()
            .and_then(|id| self.hosts.iter().find(|host| &host.id == id))
            .cloned()
            .unwrap_or_default();
        host.alias = form.alias.trim().into();
        host.hostname = form.hostname.trim().into();
        host.port = port;
        host.username = form.username.trim().into();
        host.group = form.group.trim().into();
        host.auth_method = form.auth_method;
        host.sftp_sudo = form.sftp_sudo;
        host.preserve_remote_metadata = form.preserve_remote_metadata;
        host.key_path = (!form.key_path.trim().is_empty()).then(|| form.key_path.trim().into());
        host.options.agent_socket =
            (!form.agent_socket.trim().is_empty()).then(|| form.agent_socket.trim().into());
        host.route = match &form.route {
            RouteConfig::ProxyJump { .. } => {
                if form.jump_host.is_empty() {
                    ui.toast(t!("host-jump-required")).danger();
                    return;
                }
                RouteConfig::ProxyJump {
                    jump_host_id: form.jump_host.clone(),
                }
            }
            RouteConfig::Socks5 {
                username,
                password_secret_id,
                ..
            } => {
                let Some(proxy_port) = form.socks_port.parse::<u16>().ok().filter(|port| *port > 0)
                else {
                    ui.toast(t!("host-invalid-port")).danger();
                    return;
                };
                RouteConfig::Socks5 {
                    host: form.socks_host.trim().into(),
                    port: proxy_port,
                    username: username.clone(),
                    password_secret_id: password_secret_id.clone(),
                }
            }
            other => other.clone(),
        };
        if host.alias.is_empty() || host.hostname.is_empty() || host.username.is_empty() {
            ui.toast(t!("host-required-fields")).danger();
            return;
        }
        let mut hosts = self.hosts.clone();
        hosts.retain(|h| h.id != host.id);
        hosts.push(host.clone());
        if let Err(error) = shelly_ssh::connection::connection_chain(&host, &hosts) {
            ui.toast(error).danger();
            return;
        }
        let password =
            std::mem::replace(&mut form.password, zeroize::Zeroizing::new(String::new()));
        let passphrase =
            std::mem::replace(&mut form.passphrase, zeroize::Zeroizing::new(String::new()));
        let vault = self.vault.clone();
        let Some(events) = self.backend_events.clone() else {
            return;
        };
        shelly_ssh::runtime().spawn(async move {
            let work = async {
                if (!password.is_empty() || !passphrase.is_empty()) && vault.status().await?.locked
                {
                    let notify = events.clone();
                    let interaction = shelly_ssh::interaction::Interaction::new(move |request| {
                        notify.send("", 0, backend::Event::Prompt(request))
                    });
                    let password = interaction
                        .secret("Shelly Vault", "解锁凭据库的主密码")
                        .await?;
                    vault.unlock(password).await?;
                }
                for (secret, kind, target) in [
                    (
                        password,
                        shelly_vault::SecretKind::Password,
                        &mut host.credentials.password,
                    ),
                    (
                        passphrase,
                        shelly_vault::SecretKind::Passphrase,
                        &mut host.credentials.passphrase,
                    ),
                ] {
                    if !secret.is_empty() {
                        let id = uuid::Uuid::new_v4().to_string();
                        vault
                            .put_secret(
                                id.clone(),
                                kind,
                                zeroize::Zeroizing::new(secret.as_bytes().to_vec()),
                            )
                            .await?;
                        *target = Some(id);
                    }
                }
                Ok::<_, anyhow::Error>(())
            }
            .await;
            match work {
                Ok(()) => events.send("", 0, backend::Event::HostPrepared(Box::new(host))),
                Err(error) => events.send("", 0, backend::Event::Error(format!("{error:#}"))),
            }
        });
    }

    fn import_config(&self, path: std::path::PathBuf) {
        let Some(events) = self.backend_events.clone() else {
            return;
        };
        shelly_ssh::runtime().spawn_blocking(move || {
            let result = (|| {
                let home = std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .map(std::path::PathBuf::from)
                    .ok_or_else(|| anyhow::anyhow!("找不到用户主目录"))?;
                let username = std::env::var("USERNAME")
                    .or_else(|_| std::env::var("USER"))
                    .unwrap_or_else(|_| "root".into());
                shelly_vault::ssh_config::import_file(&path, &home, &username)
            })();
            match result {
                Ok(report) => events.send("", 0, backend::Event::Imported(report)),
                Err(error) => events.send("", 0, backend::Event::Error(format!("{error:#}"))),
            }
        });
    }

    fn vault_action(&self, action: u8) {
        let Some(events) = self.backend_events.clone() else {
            return;
        };
        let vault = self.vault.clone();
        let notify = events.clone();
        let interaction = shelly_ssh::interaction::Interaction::new(move |request| {
            notify.send("", 0, backend::Event::Prompt(request))
        });
        let title = t!("vault-title").to_string();
        let unlock_label = t!("vault-enter-password").to_string();
        let new_label = t!("vault-new-password").to_string();
        let confirm_label = t!("vault-confirm-password").to_string();
        let mismatch = t!("vault-password-mismatch").to_string();
        let success = t!("vault-updated").to_string();
        shelly_ssh::runtime().spawn(async move {
            let result = async {
                if action == 2 {
                    return vault.lock().await;
                }
                let status = vault.status().await?;
                if status.locked {
                    let password = if status.mode == shelly_vault::UnlockMode::Dpapi {
                        zeroize::Zeroizing::new(String::new())
                    } else {
                        interaction.secret(&title, &unlock_label).await?
                    };
                    vault.unlock(password).await?;
                }
                match action {
                    0 => {
                        let password = interaction.secret(&title, &new_label).await?;
                        let confirm = interaction.secret(&title, &confirm_label).await?;
                        anyhow::ensure!(
                            !password.is_empty() && password.as_str() == confirm.as_str(),
                            "{mismatch}"
                        );
                        vault.set_password(password).await?;
                    }
                    1 => vault.use_dpapi().await?,
                    _ => {}
                }
                Ok::<_, anyhow::Error>(())
            }
            .await;
            match result {
                Ok(()) => events.send("", 0, backend::Event::Notice(success)),
                Err(error) => events.send("", 0, backend::Event::Error(format!("{error:#}"))),
            }
        });
    }
}

impl App for ShellyApp {
    fn close_requested(&mut self, _: cpui::Window) -> bool {
        let explicit = self.tray.as_ref().is_some_and(|tray| tray.take_quit());
        self.request_close(explicit)
    }
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if std::mem::take(&mut self.confirm_quit) {
            ui.open_dialog("files-quit");
        }
        self.poll_backend(ui);
        let waker = ui.waker();
        self.vault.set_waker({
            let waker = waker.clone();
            move || waker.wake()
        });
        self.poll_updates();
        if !self.auto_update_check_started {
            self.auto_update_check_started = true;
            if self.prefs.auto_check_updates {
                self.check_for_updates(waker.clone());
            }
        }
        self.active_theme = self.prefs.theme_for(ui.theme().is_dark());
        for error in self.vault.take_errors() {
            ui.toast(error).danger();
        }
        // 首次拿到系统窗口句柄时挂载 Win32 无边框 `WM_NCHITTEST` 子类回调
        if self.win32_input.is_none()
            && let Some(window) = ui.winit_window()
        {
            self.win32_input = WindowInput::attach(window);
        }
        if self.native_window.is_none() {
            if let Some(window) = ui.winit_window().cloned() {
                window_state::restore(&window, &self.prefs.window);
                self.native_window = Some(window);
                self.initialize_desktop(ui);
                if self.pending_mcp.is_some() {
                    // CPUI shows a newly created window after presenting this frame.
                    // Its event-loop wake also works for initially hidden windows.
                    waker.wake();
                }
            }
        } else if let Some(window) = &self.native_window {
            if window_state::capture(window, &mut self.prefs.window) {
                self.geometry_changed = Some(std::time::Instant::now());
                let waker = ui.waker();
                shelly_ssh::runtime().spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(450)).await;
                    waker.wake();
                });
            } else if self
                .geometry_changed
                .is_some_and(|at| at.elapsed() >= std::time::Duration::from_millis(400))
            {
                self.geometry_changed = None;
                self.persist_state();
            }
            self.poll_mcp(ui);
        }

        ui.set_toast_position(ToastPosition::BottomRight);

        // ==================== 全局快捷键处理 ====================
        let modal_open = crate::ui::modal_open(ui);
        if (!modal_open || ui.is_dialog_open(DIALOG_PALETTE))
            && ui.shortcut_pressed(Shortcut::command('k'))
        {
            if ui.is_dialog_open(DIALOG_PALETTE) {
                ui.close_dialog(DIALOG_PALETTE);
            } else {
                self.palette_query.clear();
                self.palette_cursor = 0;
                ui.open_dialog(DIALOG_PALETTE);
            }
        }
        if !modal_open && ui.shortcut_pressed(Shortcut::command('\\')) {
            self.prefs.sidebar_open = !self.prefs.sidebar_open;
            self.persist_state();
        }
        if !modal_open && ui.shortcut_pressed(Shortcut::command('d')) {
            self.toggle_split_active();
        }
        if !modal_open && ui.shortcut_pressed(Shortcut::command('e')) {
            self.prefs.sftp_open = !self.prefs.sftp_open;
            self.persist_state();
        }
        if !modal_open && ui.shortcut_pressed(Shortcut::command('i')) {
            self.toggle_ide_mode(ui);
        }
        if (!modal_open || ui.is_dialog_open(DIALOG_PREFERENCES))
            && ui.shortcut_pressed(Shortcut::command(','))
        {
            if ui.is_dialog_open(DIALOG_PREFERENCES) {
                ui.close_dialog(DIALOG_PREFERENCES);
            } else {
                ui.open_dialog(DIALOG_PREFERENCES);
            }
        }

        let active_idx = self.active_session_index();
        let active_session_id = active_idx
            .map(|i| self.sessions[i].id.clone())
            .unwrap_or_default();
        let active_host_id = active_idx
            .map(|i| self.sessions[i].host_id.clone())
            .unwrap_or_default();
        let ide_mode = active_idx.is_some_and(|i| self.sessions[i].ide_mode);
        let split_active = active_idx.is_some_and(|i| self.sessions[i].split_mode);
        let active_session_host_ids: Vec<String> =
            self.sessions.iter().map(|s| s.host_id.clone()).collect();

        self.hit_rects.clear();
        let layout_widths_before = (
            self.prefs.host_sidebar_width,
            self.prefs.classic_sftp_width,
            self.prefs.ide_explorer_width,
            self.prefs.terminal_split_width,
        );
        let theme = ui.theme();

        // ==================== 窗口主骨架 ====================
        let mut title_actions = Default::default();
        let mut rail_actions = Default::default();
        let mut workspace_actions = (
            SftpActions::default(),
            TerminalActions::default(),
            EditorActions::default(),
        );

        ui.column()
            .fill()
            .bg(theme.background)
            .overflow_hidden()
            .children(|ui| {
                // 1. 一体化自绘顶栏
                title_actions = render_titlebar(
                    ui,
                    TitlebarProps {
                        app_icon: self.app_icon.as_ref(),
                        sessions: &self.sessions,
                        active_session_id: &active_session_id,
                        sidebar_open: self.prefs.sidebar_open,
                        sftp_open: self.prefs.sftp_open,
                        split_active,
                        ide_mode,
                        snippets: &self.snippets,
                    },
                    &mut self.hit_rects,
                );

                // 2. 主工作区：侧栏使用可键盘访问的 splitter 控件，内容区保持弹性填充。
                ui.row()
                    .fill()
                    .padding(Edges {
                        left: 8.0,
                        right: 8.0,
                        top: 2.0,
                        bottom: 8.0,
                    })
                    .gap(8)
                    .overflow_hidden()
                    .children(|ui| {
                        if self.prefs.sidebar_open {
                            let mut sidebar_width = self.prefs.host_sidebar_width;
                            ui.resizable(&mut sidebar_width)
                                .min(136.0)
                                .max(340.0)
                                .first(|ui| {
                                    rail_actions = render_host_rail(
                                        ui,
                                        &self.hosts,
                                        &mut self.host_filter,
                                        &active_host_id,
                                        &active_session_host_ids,
                                    );
                                })
                                .second(|ui| {
                                    workspace_actions = self.render_workspace_contents(
                                        ui,
                                        active_idx,
                                        &active_session_id,
                                        ide_mode,
                                    );
                                });
                            self.prefs.host_sidebar_width = sidebar_width;
                        } else {
                            workspace_actions = self.render_workspace_contents(
                                ui,
                                active_idx,
                                &active_session_id,
                                ide_mode,
                            );
                        }
                    });
            });

        let (sftp_actions, term_actions, editor_actions) = workspace_actions;
        let widths_changed = self.prefs.host_sidebar_width != layout_widths_before.0
            || self.prefs.classic_sftp_width != layout_widths_before.1
            || self.prefs.ide_explorer_width != layout_widths_before.2
            || self.prefs.terminal_split_width != layout_widths_before.3;
        self.layout_preferences_dirty |= widths_changed;
        let input_commits_resize = {
            let input = ui.input();
            input.released || input.focus_lost || !input.keys.is_empty()
        };
        if self.layout_preferences_dirty && input_commits_resize {
            self.layout_preferences_dirty = false;
            self.persist_state();
        }

        // 3. 模态对话框层
        let remove_alias = self
            .pending_remove_host_id
            .as_ref()
            .and_then(|id| self.hosts.iter().find(|h| &h.id == id))
            .map(|h| h.alias.clone());
        let remove_snippet_label = self
            .pending_remove_snippet_id
            .as_ref()
            .and_then(|id| self.snippets.iter().find(|item| &item.id == id))
            .map(|item| item.label.clone());
        let modal_actions = render_modals(
            ui,
            &self.hosts,
            &mut self.palette_query,
            &mut self.palette_cursor,
            &mut self.host_form,
            &mut self.prefs,
            &mut self.prefs_tab,
            &mut self.prefs_query,
            self.startup_enabled,
            self.startup_busy,
            &self.update_status,
            &mut self.snippets,
            &mut self.snippet_form,
            remove_alias.as_deref(),
            remove_snippet_label.as_deref(),
        );
        if let Some(id) = modal_actions.request_remove_snippet {
            self.pending_remove_snippet_id = Some(id);
            ui.open_dialog(DIALOG_REMOVE_SNIPPET);
        }
        if modal_actions.snippets_changed {
            self.persist_state();
        }
        if modal_actions.confirm_remove_snippet {
            if let Some(id) = self.pending_remove_snippet_id.take()
                && let Some(index) = self.snippets.iter().position(|item| item.id == id)
            {
                self.snippets.remove(index);
                if self.snippet_form.editing_id.as_deref() == Some(id.as_str()) {
                    self.snippet_form.clear();
                }
                self.persist_state();
            }
        }
        if modal_actions.check_updates {
            self.check_for_updates(waker.clone());
        }
        if modal_actions.auto_check_updates_changed == Some(true) {
            self.check_for_updates(waker.clone());
        }
        if let Some(url) = modal_actions.open_release_url.as_deref() {
            if updates::is_allowed_release_url(url) && !shelly_win32::clipboard::open_url(url) {
                ui.toast(t!("updates-open-failed")).danger();
            }
        }
        if let Some(enabled) = modal_actions.startup {
            self.configure_startup(Some(enabled));
        }
        if modal_actions.quit && self.request_close(true) {
            ui.quit();
        }
        if modal_actions.import_ssh_config {
            let mut dialog = cpui::FileDialog::open_file()
                .title(t!("host-import-config").to_string())
                .file_name("config");
            if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
            {
                dialog = dialog.directory(std::path::PathBuf::from(home).join(".ssh"));
            }
            ui.show_file_dialog("import-ssh-config", dialog);
        }
        if let Some(action) = modal_actions.vault_action {
            ui.close_dialog(DIALOG_PREFERENCES);
            self.vault_action(action);
        }
        if let Some([path]) = ui.file_dialog_result("import-ssh-config") {
            self.import_config(path.clone());
        }
        if let Some(prompt) = self.auth_prompt.as_mut()
            && ui::auth::render(ui, prompt)
        {
            self.auth_prompt = None;
        }

        // 若有任何弹窗开启，暂停顶栏 HTCAPTION，以便点击顶部遮罩正常关闭弹窗
        if ui
            .alert_dialog("files-reload", t!("files-reload-title"))
            .description(t!("files-reload-description"))
            .cancel(t!("common-cancel"))
            .confirm(t!("files-reload-confirm"))
            .danger()
            .confirmed()
        {
            if let Some((session, doc)) = self.pending_reload.take() {
                self.reload_document(ui, &session, &doc);
            }
        }
        if ui
            .alert_dialog("files-discard", t!("files-discard-title"))
            .description(t!("files-discard-description"))
            .cancel(t!("common-cancel"))
            .confirm(t!("files-discard-confirm"))
            .danger()
            .confirmed()
        {
            if let Some((session, doc)) = self.pending_close.take() {
                if let Some(doc) = doc {
                    self.close_document(&session, &doc);
                } else {
                    self.close_session(&session);
                }
            }
        }
        if let Some((id, command)) = files::render_form(ui, &mut self.file_form) {
            if !self.controls.get(&id).is_some_and(|c| c.files(command)) {
                ui.toast(t!("files-unavailable")).danger();
            }
        }
        if ui
            .alert_dialog("files-quit", t!("files-quit-title"))
            .description(t!("files-quit-description"))
            .cancel(t!("common-cancel"))
            .confirm(t!("files-discard-confirm"))
            .danger()
            .confirmed()
        {
            self.allow_quit = true;
            ui.quit();
        }
        let any_dialog_open = crate::ui::modal_open(ui);
        if let Some(win_input) = &self.win32_input {
            win_input.update(WindowHitTest {
                caption_height: if any_dialog_open {
                    0.0
                } else {
                    TITLEBAR_HEIGHT
                },
                resize_border: 5.0,
                control_gap: 4.0,
                client: self.hit_rects.clone(),
            });
        }

        // ==================== 统一派发本帧交互动作 ====================
        if title_actions.toggle_sidebar {
            self.prefs.sidebar_open = !self.prefs.sidebar_open;
            self.persist_state();
        }
        if let Some(sess_id) = title_actions.select_session {
            self.focus_session(sess_id);
        }
        if let Some(sess_id) = title_actions.close_session {
            if self
                .workspace_for_mut(&sess_id)
                .documents
                .iter()
                .any(|d| d.is_modified || d.saving)
                || self
                    .workspace_for_mut(&sess_id)
                    .transfers
                    .iter()
                    .any(|t| t.result.is_none())
            {
                self.pending_close = Some((sess_id, None));
                ui.open_dialog("files-discard");
            } else {
                self.close_session(&sess_id);
            }
        }
        if title_actions.open_palette || term_actions.open_quick_connect {
            self.palette_query.clear();
            self.palette_cursor = 0;
            ui.open_dialog(DIALOG_PALETTE);
        }
        if title_actions.toggle_split || term_actions.toggle_split || modal_actions.toggle_split {
            self.toggle_split_active();
        }
        if let Some(secondary) = term_actions.reconnect
            && let Some(index) = self.active_session_index()
        {
            if self
                .controls
                .get(&self.sessions[index].id)
                .is_some_and(|c| c.restart(secondary))
            {
                let pane = if secondary {
                    self.sessions[index].secondary.as_mut()
                } else {
                    Some(&mut self.sessions[index].primary)
                };
                if let Some(pane) = pane {
                    pane.connection_state = ConnectionState::Connecting;
                }
            } else {
                self.connect_session(index);
            }
        }
        if title_actions.toggle_sftp || modal_actions.toggle_sftp {
            if ide_mode {
                self.set_ide_mode(ui, false);
                self.prefs.sftp_open = true;
            } else {
                self.prefs.sftp_open = !self.prefs.sftp_open;
            }
            self.persist_state();
        }
        if title_actions.toggle_ide_mode || modal_actions.toggle_ide_mode {
            self.toggle_ide_mode(ui);
        }
        if let Some(cmd) = title_actions.run_snippet {
            self.run_command_in_active_pane(&cmd);
        }
        if term_actions.history_settings {
            self.prefs_tab = PrefsTab::Terminal;
            self.prefs_query.clear();
            ui.open_dialog(DIALOG_PREFERENCES);
        }
        if title_actions.open_preferences || modal_actions.open_preferences {
            ui.open_dialog(DIALOG_PREFERENCES);
        }
        if title_actions.minimize {
            ui.minimize_window();
        }
        if title_actions.toggle_maximize {
            ui.toggle_maximize();
        }
        if title_actions.close_window {
            if self.request_close(false) {
                ui.quit();
            }
            if std::mem::take(&mut self.confirm_quit) {
                ui.open_dialog("files-quit");
            }
        }

        // 左侧主机栏动作
        if let Some((host_id, force_new)) = rail_actions.connect_host {
            self.open_or_focus_host(&host_id, force_new);
        }
        if rail_actions.new_host || modal_actions.open_new_host {
            self.host_form = HostFormState::new_blank();
            ui.open_dialog(DIALOG_HOST_EDITOR);
        }
        if let Some(edit_id) = rail_actions.edit_host
            && let Some(host) = self.hosts.iter().find(|h| h.id == edit_id)
        {
            self.host_form = HostFormState::from_host(host);
            ui.open_dialog(DIALOG_HOST_EDITOR);
        }
        if let Some(dup_id) = rail_actions.duplicate_host
            && let Some(src) = self.hosts.iter().find(|h| h.id == dup_id).cloned()
        {
            let seq = self.next_id();
            let copy = HostProfile {
                id: format!("h-dup-{seq}"),
                alias: format!("{}-copy", src.alias),
                status: HostStatus::Online,
                ..src
            };
            let orig_alias = src.alias;
            self.hosts.push(copy);
            self.persist_state();
            ui.toast(t!("toast-duplicated", alias = orig_alias));
        }
        if let Some(rem_id) = rail_actions.remove_host {
            self.pending_remove_host_id = Some(rem_id);
            ui.open_dialog(DIALOG_REMOVE_HOST);
        }

        // SFTP 文件栏与拖入文件上传动作
        if (ide_mode || self.prefs.sftp_open)
            && !self.demo
            && active_session_id == self.active_session_id
        {
            self.workspace.expanded = sftp_actions.list_directories.iter().cloned().collect();
        }
        if let Some(path) = sftp_actions.copy_path {
            ui.copy_text(path);
        }
        if !self.demo
            && (ide_mode || self.prefs.sftp_open)
            && active_session_id == self.active_session_id
        {
            if sftp_actions.refresh {
                self.workspace.loaded.clear();
                self.workspace.error = None;
            }
            let id = self.active_session_id.clone();
            let root = self.workspace.root.clone();
            if (self.workspace.loaded.is_empty() && self.workspace.error.is_none())
                || sftp_actions.refresh
            {
                let initial = self
                    .active_host()
                    .and_then(|h| h.options.default_cwd.clone())
                    .unwrap_or_else(|| ".".into());
                self.request_directory(&id, if root.is_empty() { &initial } else { &root });
            }
            for path in &sftp_actions.list_directories {
                if !self.workspace.loaded.contains(path) && self.workspace.error.is_none() {
                    self.request_directory(&id, path);
                }
            }
        }
        for local in ui.dropped_files().to_vec() {
            if !self.demo {
                if let Some(name) = local.file_name().and_then(|n| n.to_str()) {
                    let remote = shelly_domain::remote_join(&self.target_directory(), name);
                    self.start_transfer(ui, &self.active_session_id.clone(), true, local, remote);
                }
            }
        }
        if sftp_actions.upload_file && !self.demo {
            self.pending_upload = Some((self.active_session_id.clone(), self.target_directory()));
            ui.show_file_dialog("sftp-upload", cpui::FileDialog::open_file());
        }
        if let Some(path) = sftp_actions.download_file
            && !self.demo
        {
            let name = files::download_name(&path);
            self.pending_download = Some((self.active_session_id.clone(), path));
            ui.show_file_dialog(
                "sftp-download",
                cpui::FileDialog::save_file().file_name(name),
            );
        }
        if let Some([path]) = ui.file_dialog_result("sftp-upload") {
            let local = path.clone();
            if let Some((id, parent)) = self.pending_upload.take()
                && !parent.is_empty()
            {
                if let Some(name) = local.file_name().and_then(|n| n.to_str()) {
                    let remote = shelly_domain::remote_join(&parent, name);
                    self.start_transfer(ui, &id, true, local, remote);
                }
            }
        }
        if let Some([path]) = ui.file_dialog_result("sftp-download") {
            let local = path.clone();
            if let Some((id, remote)) = self.pending_download.take() {
                self.start_transfer(ui, &id, false, local, remote);
            }
        }
        if sftp_actions.new_directory {
            self.open_file_form(
                ui,
                files::FileOperation::Create(true),
                self.target_directory(),
            );
        }
        if let Some(path) = sftp_actions.rename {
            self.open_file_form(ui, files::FileOperation::Rename, path);
        }
        if let Some(path) = sftp_actions.remove {
            self.open_file_form(ui, files::FileOperation::Delete, path);
        }
        if sftp_actions.parent && !self.demo {
            let path = shelly_domain::remote_parent(&self.workspace.root).to_owned();
            self.workspace.navigate = Some(path.clone());
            self.request_directory(&self.active_session_id.clone(), &path);
        }
        if sftp_actions.new_file {
            self.create_new_remote_file(ui);
        }
        if sftp_actions.close_panel {
            self.prefs.sftp_open = false;
            self.persist_state();
        }
        if let Some(file_id) = sftp_actions.open_file_in_ide {
            self.open_remote_file_by_id(&file_id);
        }
        if let Some(cat_cmd) = sftp_actions.cat_in_terminal {
            self.run_command_in_active_pane(&cat_cmd);
        }
        if sftp_actions.enter_ide_mode {
            self.set_ide_mode(ui, true);
        }
        if sftp_actions.exit_ide_mode {
            self.set_ide_mode(ui, false);
        }

        // 编辑器动作
        if let Some(doc_id) = editor_actions.reload_doc {
            if self
                .workspace
                .documents
                .iter()
                .any(|d| d.id == doc_id && d.is_modified)
            {
                self.pending_reload = Some((self.active_session_id.clone(), doc_id));
                ui.open_dialog("files-reload");
            } else {
                self.reload_document(ui, &self.active_session_id.clone(), &doc_id);
            }
        }
        if let Some(doc_id) = editor_actions.export_doc
            && let Some(doc) = self.workspace.documents.iter().find(|d| d.id == doc_id)
        {
            match doc.encode_bytes() {
                Ok(bytes) => {
                    self.pending_export = Some(bytes);
                    ui.show_file_dialog(
                        "editor-export",
                        cpui::FileDialog::save_file().file_name(files::download_name(&doc.name)),
                    );
                }
                Err(error) => {
                    ui.toast(error.to_string()).danger();
                }
            }
        }
        if let Some([path]) = ui.file_dialog_result("editor-export") {
            let path = path.clone();
            if let Some(bytes) = self.pending_export.take()
                && let Some(events) = self.backend_events.clone()
            {
                shelly_ssh::runtime().spawn(async move {
                    let result = tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                        use std::io::Write;
                        let mut file = tempfile::NamedTempFile::new_in(
                            path.parent()
                                .ok_or_else(|| anyhow::anyhow!("本地路径缺少父目录"))?,
                        )?;
                        file.write_all(&bytes)?;
                        file.as_file().sync_all()?;
                        file.persist_noclobber(&path)?;
                        Ok(())
                    })
                    .await;
                    let event = match result {
                        Ok(Ok(())) => backend::Event::Notice("本地副本已导出".into()),
                        Ok(Err(e)) => backend::Event::Error(format!("导出失败：{e:#}")),
                        Err(e) => backend::Event::Error(e.to_string()),
                    };
                    events.send("", 0, event);
                });
            }
        }
        if let Some(doc_id) = editor_actions.select_doc {
            self.workspace.active_doc_id = doc_id.clone();
            if let Some(doc) = self.workspace.documents.iter().find(|d| d.id == doc_id) {
                self.workspace.selected_file_id = Some(doc.file_id.clone());
            }
        }
        if let Some(doc_id) = editor_actions.close_doc {
            if self
                .workspace
                .documents
                .iter()
                .any(|d| d.id == doc_id && (d.is_modified || d.saving))
            {
                self.pending_close = Some((self.active_session_id.clone(), Some(doc_id)));
                ui.open_dialog("files-discard");
            } else {
                self.close_document(&self.active_session_id.clone(), &doc_id);
            }
        }
        if let Some(doc_id) = editor_actions.save_doc {
            self.save_document(ui, &doc_id);
        }

        // 终端剪贴板复制动作
        if let Some(text) = term_actions.copy_text {
            ui.copy_text(text);
            ui.toast(t!("toast-copied"));
        }

        // 模态框确认动作
        if let Some(host_id) = modal_actions.connect_host {
            self.open_or_focus_host(&host_id, false);
        }
        if let Some(target) = modal_actions.quick_adhoc {
            self.quick_adhoc_connect(&target, ui);
        }
        if modal_actions.save_host_form {
            self.apply_saved_host_form(ui);
        }
        if modal_actions.confirm_remove_host
            && let Some(rem_id) = self.pending_remove_host_id.take()
            && let Some(pos) = self.hosts.iter().position(|h| h.id == rem_id)
        {
            let removed = self.hosts.remove(pos);
            self.persist_state();
            ui.toast(t!("toast-removed", alias = removed.alias));
        }
        if modal_actions.clear_history || modal_actions.prefs_changed {
            for session in &self.sessions {
                for pane in std::iter::once(&session.primary).chain(&session.secondary) {
                    if let Some(live) = &pane.live {
                        live.engine.update_history(
                            self.prefs.history_enabled,
                            modal_actions.clear_history,
                        );
                    }
                }
            }
            if modal_actions.clear_history {
                self.vault.command_history().clear();
                ui.toast(t!("history-cleared")).success();
            }
        }
        let _ = self.vault.sync_command_history();
        if modal_actions.prefs_changed {
            self.apply_preferences(ui);
            if let Some(tray) = &self.tray {
                tray.set_labels(&t!("tray-show").to_string(), &t!("tray-quit").to_string());
            }
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        let term_pal = terminal_palette(self.active_theme, self.prefs.terminal_tone);
        match tag {
            TAG_TERM_PRIMARY => {
                if let Some(idx) = self.active_session_index() {
                    let sess = &self.sessions[idx];
                    {
                        let host = &sess.host;
                        let active = !sess.split_mode || sess.active_pane == PaneSlot::Primary;
                        paint_terminal_pane(
                            frame,
                            rect,
                            &sess.primary,
                            host,
                            term_pal,
                            self.prefs.terminal_font_size,
                            self.prefs.cursor_style,
                            active,
                        );
                    }
                }
            }
            TAG_TERM_SECONDARY => {
                if let Some(idx) = self.active_session_index() {
                    let sess = &self.sessions[idx];
                    if let (Some(sec), Some(host)) = (sess.secondary.as_ref(), Some(&sess.host)) {
                        let active = sess.active_pane == PaneSlot::Secondary;
                        paint_terminal_pane(
                            frame,
                            rect,
                            sec,
                            host,
                            term_pal,
                            self.prefs.terminal_font_size,
                            self.prefs.cursor_style,
                            active,
                        );
                    }
                }
            }
            TAG_REMOTE_EDITOR => {
                if let Some(doc) = self
                    .workspace
                    .documents
                    .iter()
                    .find(|d| d.id == self.workspace.active_doc_id)
                    .or_else(|| self.workspace.documents.first())
                {
                    let is_dark = self.active_theme.is_dark();
                    let theme = appearance_theme(self.active_theme, self.prefs.compact);
                    paint_remote_editor(
                        frame,
                        rect,
                        doc,
                        is_dark,
                        theme.font_size,
                        theme.muted_foreground,
                        theme.accent,
                    );
                }
            }
            _ => {}
        }
    }
}

fn update_file_content_in_tree(
    nodes: &mut [RemoteFile],
    target_id: &str,
    new_content: String,
) -> bool {
    for node in nodes {
        if node.id == target_id {
            node.content = Some(new_content);
            return true;
        }
        if !node.children.is_empty()
            && update_file_content_in_tree(&mut node.children, target_id, new_content.clone())
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use crate::theme::{obsidian_theme, paper_theme};
    use cpui::{Context, Offscreen, Shortcut};
    use shelly_domain::AppearanceMode;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn same_host_tabs_keep_documents_and_selections_separate() {
        let mut app = ShellyApp::new_for_test();
        let first = app.active_session_id.clone();
        let host = app.sessions[0].host_id.clone();
        app.workspace.documents[0].insert_text("unsaved");
        let text = app.workspace.documents[0].encode_for_save();
        let selected = app.workspace.selected_file_id.clone();
        app.open_or_focus_host(&host, true);
        let second = app.active_session_id.clone();
        assert!(app.workspace.documents.is_empty());
        app.open_remote_file_by_id("f-compose");
        assert_ne!(app.workspace.documents[0].encode_for_save(), text);
        app.focus_session(first.clone());
        assert_eq!(app.workspace.documents[0].encode_for_save(), text);
        assert_eq!(app.workspace.selected_file_id, selected);
        assert!(!app.close_requested(cpui::Window::MAIN));
        app.close_session(&second);
        assert_eq!(app.workspace.documents[0].encode_for_save(), text);
        let doc = app.workspace.documents[0].id.clone();
        app.close_document(&first, &doc);
        assert!(!app.workspace.documents.iter().any(|d| d.id == doc));
    }

    #[test]
    fn editor_canvas_selection_replaces_text_and_auth_modal_blocks_edits() {
        let mut target = Offscreen::new(1080., 680., 1.).unwrap();
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();
        app.sessions[0].ide_mode = true;
        app.workspace.documents = vec![EditorDocument::from_remote(
            "d",
            "f",
            "h",
            "a.rs",
            "/a.rs",
            "hello 中文\nnext\n",
        )];
        app.workspace.active_doc_id = "d".into();
        for _ in 0..2 {
            ctx.frame(&mut target, &mut app);
        }
        ctx.input.pointer = Some((700., 200.));
        ctx.input.pressed = true;
        ctx.input.down = true;
        ctx.frame(&mut target, &mut app);
        ctx.input.released = true;
        ctx.input.down = false;
        ctx.frame(&mut target, &mut app);
        ctx.input.shortcuts.push(Shortcut::command('a'));
        ctx.input.keys.push(cpui::Key::SelectAll);
        ctx.frame(&mut target, &mut app);
        assert_eq!(
            app.workspace.documents[0].selected_text(),
            "hello 中文\nnext\n"
        );
        ctx.input.text = "替换👩‍💻\n完成".into();
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.workspace.documents[0].encode_for_save(), "替换👩‍💻\n完成");
        ctx.input.shortcuts.push(Shortcut::command('z'));
        ctx.frame(&mut target, &mut app);
        assert_eq!(
            app.workspace.documents[0].encode_for_save(),
            "hello 中文\nnext\n"
        );
        ctx.input.shortcuts.push(Shortcut::command('f'));
        ctx.frame(&mut target, &mut app);
        assert!(app.workspace.documents[0].find_open);
        app.workspace.documents[0].find_query = "中文".into();
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            ctx.frame(&mut target, &mut app);
            if matches!(
                app.workspace.documents[0].find_status(),
                shelly_editor::FindStatus::Ready { .. }
            ) {
                break;
            }
            assert!(Instant::now() < end, "background search did not finish");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(app.workspace.documents[0].find_next(false));
        let before = app.workspace.documents[0].encode_for_save();
        let (reply, _rx) = tokio::sync::oneshot::channel();
        app.backend_tx
            .send(backend::Envelope {
                session_id: String::new(),
                generation: 0,
                event: backend::Event::Prompt(shelly_ssh::interaction::UserPrompt::Secret {
                    host_alias: "test".into(),
                    label: "Password".into(),
                    reply,
                }),
            })
            .unwrap();
        ctx.frame(&mut target, &mut app);
        ctx.input.text = "password".into();
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.workspace.documents[0].encode_for_save(), before);
    }

    #[test]
    #[ignore = "manual Winc selection and multiline syntax visual QA"]
    fn render_winc_editor_qa() {
        install_translations(AppLanguage::ZhCn);
        let mut target = Offscreen::new(1080., 680., 1.5).unwrap();
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();
        app.sessions[0].ide_mode = true;
        let mut doc = EditorDocument::from_remote(
            "d",
            "f",
            "h",
            "deploy.rs",
            "/srv/deploy.rs",
            "/* 多行注释\n   保留词法状态 */\nfn main() {\n    let message = \"你好，世界 👩‍💻\";\n    println!(\"{}\", message);\n}\n",
        );
        doc.set_cursor(3, 4);
        doc.select_to(4, 12, true);
        doc.find_open = true;
        doc.find_query = "message".into();
        doc.replacement = "greeting".into();
        app.workspace.documents = vec![doc];
        app.workspace.active_doc_id = "d".into();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            ctx.frame(&mut target, &mut app);
            if matches!(
                app.workspace.documents[0].find_status(),
                shelly_editor::FindStatus::Ready { .. }
            ) {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        ctx.frame(&mut target, &mut app);
        save_snapshot_png(
            target.snapshot(),
            std::path::Path::new("../../target/preview-winc-editor.png"),
        );
        for (language, suffix, query) in [
            (AppLanguage::ZhCn, "zh", r"(?P<name>message)"),
            (AppLanguage::EnUs, "en", "("),
        ] {
            app.prefs.language = language;
            let _ = cpui::i18n::set_language(language.tag());
            let doc = &mut app.workspace.documents[0];
            doc.find_options.regex = true;
            doc.find_options.case_sensitive = false;
            doc.find_options.whole_word = true;
            doc.find_query = query.into();
            doc.replacement = "${name}_new".into();
            let mut narrow = Offscreen::new(920., 640., 1.5).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                ctx.frame(&mut narrow, &mut app);
                if !matches!(
                    app.workspace.documents[0].find_status(),
                    shelly_editor::FindStatus::Searching
                ) {
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            ctx.frame(&mut narrow, &mut app);
            save_snapshot_png(
                narrow.snapshot(),
                &std::path::PathBuf::from(format!("../../target/preview-editor-find-{suffix}.png")),
            );
        }
        app.prefs.language = AppLanguage::ZhCn;
        let _ = cpui::i18n::set_language("zh-CN");
        app.workspace.documents[0].find_query = "message".into();
        app.workspace.documents[0].find_options = Default::default();
        app.workspace.documents[0].replacement = "greeting".into();
        app.workspace.documents[0].save_conflict = true;
        app.workspace.documents[0].remote_error =
            Some("远端文件已由其他进程修改；当前编辑内容仍然保留。".into());
        for _ in 0..2 {
            ctx.frame(&mut target, &mut app);
        }
        save_snapshot_png(
            target.snapshot(),
            std::path::Path::new("../../target/preview-editor-conflict.png"),
        );
        for (language, suffix) in [(AppLanguage::ZhCn, "zh"), (AppLanguage::EnUs, "en")] {
            app.prefs.language = language;
            let _ = cpui::i18n::set_language(language.tag());
            app.workspace.documents[0].begin_save();
            app.workspace.interrupt_remote_work();
            for _ in 0..2 {
                ctx.frame(&mut target, &mut app);
            }
            save_snapshot_png(
                target.snapshot(),
                &std::path::PathBuf::from(format!(
                    "../../target/preview-editor-interrupted-{suffix}.png"
                )),
            );
        }
    }

    #[test]
    #[ignore = "manual near-limit editor frame latency including layout and software rendering"]
    fn profile_large_editor_frames() {
        install_translations(AppLanguage::ZhCn);
        for (label, raw, line, col) in [
            ("ascii", "x".repeat(10 * 1024 * 1024), 0, 8_000_000),
            ("unicode", "a\t中e\u{301}👩‍💻 ".repeat(400_000), 0, 2_400_000),
            (
                "lines",
                "/* 注释 */ let value = \"你好\";\n".repeat(200_000),
                199_900,
                8,
            ),
        ] {
            let remote = shelly_domain::RemoteDocument {
                path: "/large.rs".into(),
                resolved_path: "/large.rs".into(),
                version: shelly_domain::FileVersion {
                    hash: [0; 32],
                    size: raw.len() as u64,
                    mtime: None,
                    permissions: None,
                    uid: None,
                    gid: None,
                },
                bytes: raw.as_bytes().to_vec(),
                metadata: None,
            };
            let decode = std::time::Instant::now();
            let mut doc =
                EditorDocument::from_download("large".into(), "h".into(), remote).unwrap();
            let decode_us = decode.elapsed().as_micros();
            doc.set_cursor(line, col);
            doc.scroll_line = line;
            doc.scroll_col = doc.display_column(line, col).saturating_sub(10);
            let mut app = ShellyApp::new_for_test();
            app.sessions[0].ide_mode = true;
            app.workspace.documents = vec![doc];
            app.workspace.active_doc_id = "large".into();
            let mut ctx = Context::new(paper_theme(true));
            let mut target = Offscreen::new(1080., 680., 1.5).unwrap();
            let start = std::time::Instant::now();
            ctx.frame(&mut target, &mut app);
            let cold_us = start.elapsed().as_micros();
            let mut times = Vec::new();
            for step in 0..12 {
                app.workspace.documents[0].set_cursor(line, col + step);
                let start = std::time::Instant::now();
                ctx.frame(&mut target, &mut app);
                times.push(start.elapsed().as_micros());
            }
            times.sort();
            eprintln!(
                "editor_frame={label} bytes={} decode_index_us={decode_us} first_us={cold_us} warm_median_us={} warm_max_us={}",
                raw.len(),
                times[times.len() / 2],
                times[times.len() - 1]
            );
            save_snapshot_png(
                target.snapshot(),
                &std::path::PathBuf::from(format!("../../target/preview-large-editor-{label}.png")),
            );
        }
    }

    #[test]
    fn editor_drag_extends_selection_while_pointer_waits_outside_viewport() {
        let mut target = Offscreen::new(1080., 680., 1.).unwrap();
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();
        app.sessions[0].ide_mode = true;
        app.workspace.documents = vec![EditorDocument::from_remote(
            "d",
            "f",
            "h",
            "a.txt",
            "/a.txt",
            &"hello world\n".repeat(200),
        )];
        app.workspace.active_doc_id = "d".into();
        let start = Instant::now();
        ctx.input.time = Some(start);
        for _ in 0..2 {
            ctx.frame(&mut target, &mut app);
        }
        ctx.input.pointer = Some((700., 200.));
        ctx.input.pressed = true;
        ctx.input.down = true;
        ctx.frame(&mut target, &mut app);
        assert!(app.workspace.documents[0].dragging);
        let anchor = app.workspace.documents[0].selection.anchor;
        for frame in 1..=10 {
            ctx.input.time = Some(start + Duration::from_millis(frame * 100));
            ctx.input.pointer = Some((700., 660.));
            ctx.input.down = true;
            ctx.frame(&mut target, &mut app);
        }
        let doc = &app.workspace.documents[0];
        assert!(doc.scroll_line > 20);
        assert_eq!(doc.selection.anchor, anchor);
        assert!(doc.selected_text().lines().count() > 20);
        let scroll = doc.scroll_line;
        ctx.input.released = true;
        ctx.input.down = false;
        ctx.frame(&mut target, &mut app);
        ctx.input.time = Some(start + Duration::from_secs(2));
        ctx.frame(&mut target, &mut app);
        assert!(!app.workspace.documents[0].dragging);
        assert_eq!(app.workspace.documents[0].scroll_line, scroll);
    }

    mod command_history {
        include!("ui/tests/history.rs");
    }

    #[test]
    fn live_terminal_renders_real_grid_and_last_session_can_close() {
        use shelly_terminal::{
            engine::{GridSize, SharedTerminal},
            live::LiveTerminal,
        };
        let mut target = Offscreen::new(1080.0, 680.0, 1.0).unwrap();
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();
        let engine = SharedTerminal::new(GridSize::new(80, 24));
        engine.feed("\x1b[38;2;126;211;154mSSH connected\x1b[0m\r\nUTF-8: 你好，世界\r\n\x1b[44m ANSI background \x1b[0m\r\n$ ".as_bytes());
        app.sessions[0].primary.live = Some(LiveTerminal::new(engine, |_| true));
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        assert!(
            app.sessions[0]
                .primary
                .live
                .as_ref()
                .unwrap()
                .snapshot
                .cells
                .iter()
                .any(|cell| cell.cell.c == '你')
        );
        app.sessions[0].ide_mode = true;
        for _ in 0..2 {
            ctx.frame(&mut target, &mut app);
        }
        let ids: Vec<_> = app
            .sessions
            .iter()
            .map(|session| session.id.clone())
            .collect();
        for id in ids {
            app.close_session(&id);
        }
        assert!(app.sessions.is_empty());
        assert!(app.active_session_id.is_empty());
        ctx.frame(&mut target, &mut app);
    }

    #[test]
    fn production_startup_uses_saved_hosts_without_fabricated_sessions_or_files() {
        let app = ShellyApp::from_snapshot(
            VaultStore::new_ephemeral(),
            VaultSnapshot::demo(),
            None,
            false,
        );
        assert!(!app.hosts.is_empty());
        assert!(app.sessions.is_empty());
        assert!(app.workspace.files.is_empty());
        assert!(app.workspace.documents.is_empty());
        assert!(app.workspace.selected_file_id.is_none());
    }

    struct TerminalFocusProbe {
        session: SessionTab,
        split_width: f32,
        button_focused: bool,
    }

    impl App for TerminalFocusProbe {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let host = self.session.host.clone();
            ui.column().fill().children(|ui| {
                let button = ui.button("Execute").response();
                self.button_focused = button.focused();
                render_terminal_stage(
                    ui,
                    Some(&mut self.session),
                    Some(&host),
                    terminal_palette(AppearanceMode::Paper, shelly_domain::TerminalTone::Ink),
                    13,
                    &mut self.split_width,
                );
            });
        }
    }

    #[test]
    fn tab_runs_terminal_completion_and_text_input_remains_available() {
        use cpui::{Context, Key, Offscreen};
        use shelly_domain::HostProfile;

        let mut session = SessionTab::new(&HostProfile::default(), 1);
        session.primary.draft = "l".into();
        let mut app = TerminalFocusProbe {
            session,
            split_width: 360.0,
            button_focused: false,
        };
        let mut target = Offscreen::new(640.0, 420.0, 1.0).unwrap();
        let mut ctx = Context::new(crate::theme::paper_theme(true));
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);

        ctx.input.pointer = Some((180.0, 180.0));
        ctx.input.pressed = true;
        ctx.input.down = true;
        ctx.frame(&mut target, &mut app);
        ctx.input.pressed = false;
        ctx.input.down = false;
        ctx.input.released = true;
        ctx.frame(&mut target, &mut app);

        ctx.input.released = false;
        ctx.input.keys.push(Key::Tab);
        ctx.frame(&mut target, &mut app);
        assert!(
            !app.button_focused,
            "the adjacent button should stay unfocused"
        );
        assert_eq!(
            app.session.primary.draft, "ls",
            "Tab should reach terminal completion"
        );

        ctx.input.text.push('x');
        ctx.frame(&mut target, &mut app);
        assert_eq!(
            app.session.primary.draft, "lsx",
            "the terminal should continue receiving text after Tab"
        );
    }

    #[test]
    fn focused_live_canvas_sends_text_and_ctrl_c_but_auth_dialog_captures_input() {
        use shelly_terminal::{
            engine::{GridSize, SharedTerminal},
            live::{LiveTerminal, TerminalRequest},
        };
        use std::sync::Mutex;
        let input = Arc::new(Mutex::new(Vec::<Vec<u8>>::new()));
        let sent = input.clone();
        let mut target = Offscreen::new(1080.0, 680.0, 1.0).unwrap();
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();
        app.sessions[0].primary.live = Some(LiveTerminal::new(
            SharedTerminal::new(GridSize::new(80, 24)),
            move |request| {
                if let TerminalRequest::Input(bytes) = request {
                    sent.lock().unwrap().push(bytes);
                }
                true
            },
        ));
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);
        ctx.input.pointer = Some((350., 120.));
        ctx.input.pressed = true;
        ctx.input.down = true;
        ctx.frame(&mut target, &mut app);
        ctx.input.released = true;
        ctx.input.down = false;
        ctx.frame(&mut target, &mut app);
        ctx.input.text = "hello你好".into();
        ctx.frame(&mut target, &mut app);
        ctx.input.shortcuts.push(Shortcut::command('c'));
        ctx.frame(&mut target, &mut app);
        assert!(
            input
                .lock()
                .unwrap()
                .iter()
                .any(|bytes| bytes == "hello你好".as_bytes())
        );
        assert!(input.lock().unwrap().iter().any(|bytes| bytes == b"\x03"));
        let before = input.lock().unwrap().len();
        ctx.input.shortcuts.push(Shortcut::command('f'));
        ctx.frame(&mut target, &mut app);
        assert!(app.sessions[0].primary.live.as_ref().unwrap().find_open);
        assert_eq!(
            input.lock().unwrap().len(),
            before,
            "local search must not send Ctrl+F to the shell"
        );
        let (reply, _rx) = tokio::sync::oneshot::channel();
        app.auth_queue.push_back(AuthPrompt::new(
            String::new(),
            0,
            shelly_ssh::interaction::UserPrompt::Secret {
                host_alias: "test".into(),
                label: "Test password".into(),
                reply,
            },
        ));
        ctx.frame(&mut target, &mut app);
        ctx.input.text = "should-only-reach-dialog".into();
        ctx.input.shortcuts.push(Shortcut::command('c'));
        ctx.frame(&mut target, &mut app);
        assert_eq!(input.lock().unwrap().len(), before);
    }

    #[test]
    #[ignore = "manual live terminal visual QA"]
    fn render_live_terminal_qa() {
        use shelly_terminal::{
            engine::{GridSize, SharedTerminal},
            live::LiveTerminal,
        };
        let mut target = Offscreen::new(1080.0, 680.0, 1.0).unwrap();
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();
        let engine = SharedTerminal::new(GridSize::new(90, 26));
        engine.feed("\x1b[38;2;126;211;154mSSH connected\x1b[0m\r\nUTF-8: 你好，世界\r\n\x1b[44m ANSI background \x1b[0m\r\n\x1b[1mBold\x1b[0m · \x1b[3mItalic\x1b[0m · \x1b[4mUnderline\x1b[0m\r\n$ ".as_bytes());
        app.sessions[0].primary.live = Some(LiveTerminal::new(engine, |_| true));
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        save_snapshot_png(
            target.snapshot(),
            std::path::Path::new("../../target/preview-live-terminal.png"),
        );
    }

    #[test]
    #[ignore = "manual SFTP workspace visual QA"]
    fn render_sftp_workspace_qa() {
        install_translations(AppLanguage::ZhCn);
        let mut target = Offscreen::new(1080.0, 680.0, 1.5).unwrap();
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();
        app.sessions[0].ide_mode = true;
        app.workspace.root = "/home/deploy/projects/shelly/配置".into();
        app.workspace.transfers.push(files::Transfer {
            id: 81,
            name: "↑ application-backup.tar.gz".into(),
            done: 153_002_501,
            total: 403_891_201,
            result: None,
            cancel: tokio_util::sync::CancellationToken::new(),
        });
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        save_snapshot_png(
            target.snapshot(),
            std::path::Path::new("../../target/preview-sftp-workspace.png"),
        );
    }

    #[test]
    fn resizable_panels_drag_and_fit_the_minimum_window_in_both_layouts() {
        fn splitters(ctx: &Context) -> Vec<(f32, f32, f32, f32)> {
            let mut rects: Vec<_> = ctx
                .accessibility()
                .nodes
                .into_iter()
                .filter(|(_, node)| node.role() == cpui::accesskit::Role::Splitter)
                .filter_map(|(_, node)| {
                    node.bounds().map(|bounds| {
                        (
                            bounds.x0 as f32,
                            bounds.y0 as f32,
                            bounds.x1 as f32,
                            bounds.y1 as f32,
                        )
                    })
                })
                .collect();
            rects.sort_by(|left, right| left.0.total_cmp(&right.0));
            rects
        }

        fn drag_splitter(
            ctx: &mut Context,
            target: &mut Offscreen,
            app: &mut ShellyApp,
            splitter: (f32, f32, f32, f32),
            delta_x: f32,
        ) {
            let at = (
                (splitter.0 + splitter.2) * 0.5,
                (splitter.1 + splitter.3) * 0.5,
            );
            ctx.input.pointer = Some(at);
            assert_eq!(
                ctx.frame(target, app).cursor,
                cpui::CursorIcon::ResizeHorizontal
            );
            ctx.input.pressed = true;
            ctx.input.down = true;
            ctx.frame(target, app);
            ctx.input.pointer = Some((at.0 + delta_x, at.1));
            ctx.frame(target, app);
            ctx.input.down = false;
            ctx.input.released = true;
            ctx.frame(target, app);
        }

        let mut target = Offscreen::new(720.0, 460.0, 1.0).unwrap();
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();
        app.prefs.sftp_open = true;
        let host = app.sessions[0].host.clone();
        app.sessions[0].toggle_split(&host);
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }

        let classic_splitters = splitters(&ctx);
        assert_eq!(
            classic_splitters.len(),
            3,
            "host, terminal, and SFTP splitters"
        );
        for (x0, y0, x1, y1) in &classic_splitters {
            assert!(*x0 >= 0.0 && *y0 >= 0.0 && *x1 <= 720.0 && *y1 <= 460.0);
            assert!(*x1 > *x0 && *y1 > *y0);
        }

        let old_host_width = app.prefs.host_sidebar_width;
        drag_splitter(&mut ctx, &mut target, &mut app, classic_splitters[0], 28.0);
        assert!(app.prefs.host_sidebar_width > old_host_width);
        assert!(!app.layout_preferences_dirty);

        let classic_splitters = splitters(&ctx);
        let old_sftp_width = app.prefs.classic_sftp_width;
        let sftp_splitter = *classic_splitters.last().unwrap();
        drag_splitter(&mut ctx, &mut target, &mut app, sftp_splitter, -24.0);
        assert!(app.prefs.classic_sftp_width > old_sftp_width);

        app.sessions[0].ide_mode = true;
        for _ in 0..3 {
            ctx.frame(&mut target, &mut app);
        }
        let ide_splitters = splitters(&ctx);
        assert_eq!(
            ide_splitters.len(),
            3,
            "host, Explorer, and terminal splitters"
        );
        for (x0, y0, x1, y1) in &ide_splitters {
            assert!(*x0 >= 0.0 && *y0 >= 0.0 && *x1 <= 720.0 && *y1 <= 460.0);
            assert!(*x1 > *x0 && *y1 > *y0);
        }

        let old_explorer_width = app.prefs.ide_explorer_width;
        drag_splitter(&mut ctx, &mut target, &mut app, ide_splitters[1], 24.0);
        assert!(app.prefs.ide_explorer_width > old_explorer_width);
    }

    #[test]
    fn offscreen_classic_and_remote_ide_morph_renders_cleanly() {
        let mut target = Offscreen::new(1080.0, 680.0, 1.0).expect("offscreen renderer");
        let mut ctx = Context::new(paper_theme(true));
        let mut app = ShellyApp::new_for_test();

        // 1. 首帧：Classic Shell 模式（Paper 暖纸白 + Sumi Ink 终端）
        let out1 = ctx.frame(&mut target, &mut app);
        assert!(out1.drawn);
        assert!(!app.sessions[0].ide_mode);

        // 2. 按 Ctrl+E 打开右侧 SFTP 面板，再按 Ctrl+D 拆分双终端窗格
        ctx.input.shortcuts.push(Shortcut::command('e'));
        ctx.frame(&mut target, &mut app);
        assert!(app.prefs.sftp_open);

        ctx.input.shortcuts.push(Shortcut::command('d'));
        ctx.frame(&mut target, &mut app);
        assert!(app.sessions[0].split_mode);

        // 3. 按 Ctrl+I 一键变幻为 Remote IDE 工作区模式，渲染文件树 + 语法高亮编辑器 + 底部可伸缩终端
        ctx.input.shortcuts.push(Shortcut::command('i'));
        let out_ide = ctx.frame(&mut target, &mut app);
        assert!(out_ide.drawn);
        assert!(app.sessions[0].ide_mode);

        // 4. 切换为 Obsidian 深色主题再完整渲染一帧，验证双主题与无 panic/debug_assert
        app.prefs.appearance_setting = shelly_domain::AppearanceSetting::Dark;
        app.prefs.dark_theme = AppearanceMode::Obsidian;
        ctx.frame(&mut target, &mut app);
    }

    #[test]
    #[ignore = "manual settings visual QA; no native windows"]
    fn render_settings_qa_snapshots() {
        install_translations(AppLanguage::ZhCn);
        struct Preview(ShellyApp);
        impl App for Preview {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.open_dialog(DIALOG_PREFERENCES);
                self.0.ui(ui);
            }
            fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
                self.0.paint(tag, frame, rect);
            }
        }
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/settings-qa");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, page, dark, english, width, height, query) in [
            (
                "general-dark",
                PrefsTab::General,
                true,
                false,
                1080.,
                700.,
                "",
            ),
            (
                "general-light",
                PrefsTab::General,
                false,
                false,
                980.,
                640.,
                "",
            ),
            (
                "appearance",
                PrefsTab::Appearance,
                false,
                false,
                980.,
                640.,
                "",
            ),
            ("terminal", PrefsTab::Terminal, true, false, 980., 640., ""),
            (
                "connections",
                PrefsTab::Connections,
                true,
                false,
                980.,
                640.,
                "",
            ),
            ("mcp", PrefsTab::Mcp, true, false, 980., 640., ""),
            (
                "shortcuts",
                PrefsTab::Shortcuts,
                false,
                false,
                980.,
                640.,
                "",
            ),
            ("about", PrefsTab::About, false, false, 980., 640., ""),
            ("snippets", PrefsTab::Snippets, false, false, 980., 640., ""),
            ("small-en", PrefsTab::General, false, true, 720., 460., ""),
            ("mcp-en", PrefsTab::Mcp, false, true, 980., 640., ""),
            ("search", PrefsTab::General, true, false, 980., 640., "密码"),
            ("empty", PrefsTab::General, false, true, 980., 640., "zzzz"),
        ] {
            let mut app = ShellyApp::new_for_test();
            app.prefs_tab = page;
            app.prefs_query = query.into();
            app.prefs.language = if english {
                AppLanguage::EnUs
            } else {
                AppLanguage::ZhCn
            };
            app.prefs.appearance_setting = if dark {
                shelly_domain::AppearanceSetting::Dark
            } else {
                shelly_domain::AppearanceSetting::Light
            };
            let _ = cpui::i18n::set_language(app.prefs.language.tag());
            let mut app = Preview(app);
            let mut target = Offscreen::new(width, height, 1.5).unwrap();
            let mut ctx = Context::new(if dark {
                obsidian_theme(true)
            } else {
                paper_theme(true)
            });
            let start = Instant::now();
            for step in 0..8 {
                ctx.input.time = Some(start + std::time::Duration::from_millis(step * 50));
                ctx.frame(&mut target, &mut app);
            }
            save_snapshot_png(target.snapshot(), &dir.join(format!("{name}.png")));
        }
    }

    fn save_snapshot_png(snapshot: &cpui::Snapshot, path: &std::path::Path) {
        let mut rgba = Vec::with_capacity(snapshot.pixels.len() * 4);
        for &argb in &snapshot.pixels {
            let r = ((argb >> 16) & 0xff) as u8;
            let g = ((argb >> 8) & 0xff) as u8;
            let b = (argb & 0xff) as u8;
            let a = ((argb >> 24) & 0xff) as u8;
            rgba.extend_from_slice(&[r, g, b, a]);
        }
        let file = std::fs::File::create(path).expect("create snapshot png");
        let mut encoder = png::Encoder::new(file, snapshot.width, snapshot.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().expect("png header");
        writer.write_image_data(&rgba).expect("png data");
    }

    #[test]
    fn translations_have_zero_issues() {
        assert_eq!(
            crate::i18n::build_translations().check(),
            Vec::<String>::new()
        );
    }

    #[test]
    #[ignore = "manual visual QA snapshot generator"]
    fn render_visual_qa_snapshots() {
        install_translations(AppLanguage::ZhCn);
        let out_dir = std::path::Path::new("../../target");
        let _ = std::fs::create_dir_all(out_dir);
        let icon = Bitmap::from_png(APP_ICON_PNG).ok();

        struct HostPreview(ShellyApp);
        impl App for HostPreview {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.open_dialog(DIALOG_HOST_EDITOR);
                self.0.ui(ui);
            }
            fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
                self.0.paint(tag, frame, rect);
            }
        }
        for (language, suffix) in [(AppLanguage::ZhCn, "zh"), (AppLanguage::EnUs, "en")] {
            let mut app = ShellyApp::new_for_test();
            app.prefs.language = language;
            let _ = cpui::i18n::set_language(language.tag());
            app.host_form = HostFormState::from_host(&app.hosts[0]);
            app.host_form.preserve_remote_metadata = true;
            let mut app = HostPreview(app);
            let mut target = Offscreen::new(980., 640., 1.5).unwrap();
            let mut ctx = Context::new(paper_theme(true));
            let start = Instant::now();
            for step in 0..8 {
                ctx.input.time = Some(start + std::time::Duration::from_millis(step * 50));
                ctx.frame(&mut target, &mut app);
            }
            save_snapshot_png(
                target.snapshot(),
                &out_dir.join(format!("preview-host-metadata-{suffix}.png")),
            );
        }

        // 1. Classic Shell (Paper + Sumi Ink)
        {
            let mut target = Offscreen::new(920.0, 580.0, 1.5).expect("offscreen");
            let mut ctx = Context::new(paper_theme(true));
            let mut app = ShellyApp::from_snapshot(
                VaultStore::new_ephemeral(),
                VaultSnapshot::demo(),
                icon.clone(),
                true,
            );
            ctx.frame(&mut target, &mut app);
            ctx.frame(&mut target, &mut app);
            save_snapshot_png(
                target.snapshot(),
                &out_dir.join("preview-classic-paper.png"),
            );
        }

        // 2. Classic Shell (Obsidian Dark)
        {
            let mut target = Offscreen::new(920.0, 580.0, 1.5).expect("offscreen");
            let mut ctx = Context::new(obsidian_theme(true));
            let mut snap = VaultSnapshot::demo();
            snap.preferences.appearance_setting = shelly_domain::AppearanceSetting::Dark;
            snap.preferences.dark_theme = AppearanceMode::Obsidian;
            let mut app =
                ShellyApp::from_snapshot(VaultStore::new_ephemeral(), snap, icon.clone(), true);
            ctx.frame(&mut target, &mut app);
            ctx.frame(&mut target, &mut app);
            save_snapshot_png(
                target.snapshot(),
                &out_dir.join("preview-classic-obsidian.png"),
            );
        }

        // 3. Remote IDE Mode (Paper + Ink Terminal)
        {
            let mut target = Offscreen::new(1080.0, 680.0, 1.5).expect("offscreen");
            let mut ctx = Context::new(paper_theme(true));
            let mut app = ShellyApp::from_snapshot(
                VaultStore::new_ephemeral(),
                VaultSnapshot::demo(),
                icon,
                true,
            );
            app.sessions[0].ide_mode = true;
            app.workspace.active_doc_id = "doc-f-deploy".into();
            app.workspace.selected_file_id = Some("f-deploy".into());
            ctx.frame(&mut target, &mut app);
            ctx.frame(&mut target, &mut app);
            save_snapshot_png(target.snapshot(), &out_dir.join("preview-remote-ide.png"));
        }
    }
}
