//! Each tab owns its directory cache and documents, including multiple tabs for the same host.
use shelly_domain::{RemoteDocument, RemoteFile};
use shelly_editor::EditorDocument;
use std::collections::HashSet;

#[derive(Default)]
pub struct Workspace {
    pub files: Vec<RemoteFile>,
    pub root: String,
    pub selected_file_id: Option<String>,
    pub documents: Vec<EditorDocument>,
    pub active_doc_id: String,
    pub loaded: HashSet<String>,
    pub loading: HashSet<String>,
    pub opening: HashSet<String>,
    pub error: Option<String>,
    pub transfers: Vec<Transfer>,
    pub navigate: Option<String>,
    pub expanded: HashSet<String>,
    pub tree_epoch: u64,
}

pub struct Transfer {
    pub id: u64,
    pub name: String,
    pub done: u64,
    pub total: u64,
    pub result: Option<Result<(), String>>,
    pub cancel: tokio_util::sync::CancellationToken,
}

pub enum FileCommand {
    List(String),
    Open(String),
    Reload {
        doc_id: String,
        path: String,
    },
    Save {
        doc_id: String,
        original: RemoteDocument,
        bytes: Vec<u8>,
    },
    Create {
        path: String,
        directory: bool,
    },
    Rename {
        from: String,
        to: String,
    },
    Remove(String),
    Transfer {
        id: u64,
        upload: bool,
        local: std::path::PathBuf,
        remote: String,
        cancel: tokio_util::sync::CancellationToken,
    },
}
pub enum FileEvent {
    Listed {
        requested: String,
        result: Result<shelly_ssh::sftp::Directory, String>,
    },
    Opened {
        path: String,
        result: Result<EditorDocument, String>,
    },
    Saved {
        doc_id: String,
        result: Result<RemoteDocument, SaveFailure>,
    },
    Reloaded {
        doc_id: String,
        result: Result<EditorDocument, String>,
    },
    Changed {
        parent: String,
        result: Result<(), String>,
    },
    Progress {
        id: u64,
        done: u64,
        total: u64,
    },
    Transferred {
        id: u64,
        parent: String,
        result: Result<(), String>,
    },
}
pub struct SaveFailure {
    pub message: String,
    pub conflict: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(id: &str, text: &str) -> EditorDocument {
        EditorDocument::from_remote(id, "/file.txt", "host", "file.txt", "/file.txt", text)
    }

    #[test]
    fn reload_failure_or_new_edits_keep_local_content() {
        let mut workspace = Workspace::default();
        workspace.documents.push(document("old", "original"));
        let doc = &mut workspace.documents[0];
        doc.insert_text("local ");
        doc.begin_reload();
        assert!(
            workspace
                .finish_reload("old", Err("offline".into()))
                .is_err()
        );
        assert_eq!(workspace.documents[0].encode_for_save(), "local original");
        assert!(!workspace.documents[0].reloading);
        assert!(workspace.documents[0].is_modified);

        let doc = &mut workspace.documents[0];
        doc.begin_reload();
        doc.insert_text("newer ");
        assert!(
            workspace
                .finish_reload("old", Ok(document("new", "remote")))
                .is_err()
        );
        assert_eq!(
            workspace.documents[0].encode_for_save(),
            "local newer original"
        );
        assert_eq!(workspace.documents[0].id, "old");
        assert!(workspace.documents[0].is_modified);
    }

    #[test]
    fn reload_replaces_only_confirmed_document_and_retires_old_identity() {
        let mut workspace = Workspace {
            documents: vec![
                document("old", "one\ntwo\nthree"),
                document("other", "keep"),
            ],
            active_doc_id: "old".into(),
            ..Default::default()
        };
        workspace.documents[0].set_cursor(2, 3);
        workspace.documents[0].scroll_line = 2;
        workspace.documents[0].begin_reload();
        assert!(
            workspace
                .finish_reload("old", Ok(document("new", "remote")))
                .unwrap()
        );
        assert_eq!(workspace.active_doc_id, "new");
        assert_eq!(workspace.documents[0].encode_for_save(), "remote");
        assert_eq!(workspace.documents[0].cursor_line, 0);
        assert_eq!(workspace.documents[0].scroll_line, 0);
        assert_eq!(workspace.documents[1].encode_for_save(), "keep");
        assert!(
            !workspace
                .finish_reload("old", Ok(document("late", "stale")))
                .unwrap()
        );
        assert_eq!(workspace.documents[0].id, "new");
    }

    #[test]
    fn interrupted_work_keeps_edits_and_completed_results_with_persistent_errors() {
        let mut workspace = Workspace::default();
        workspace.loading.insert("/pending".into());
        workspace.opening.insert("/opening".into());
        workspace.documents = vec![
            document("saving", "original"),
            document("reloading", "original"),
            document("idle", "unchanged"),
        ];
        workspace.documents[0].insert_text("local ");
        workspace.documents[0].begin_save();
        workspace.documents[0].insert_text("newer ");
        workspace.documents[1].insert_text("keep ");
        workspace.documents[1].begin_reload();
        workspace.documents[2].remote_error = Some("previous error".into());
        for id in 0..3 {
            workspace.transfers.push(Transfer {
                id,
                name: format!("transfer-{id}"),
                done: 10,
                total: 20,
                result: match id {
                    1 => Some(Ok(())),
                    2 => Some(Err("original failure".into())),
                    _ => None,
                },
                cancel: tokio_util::sync::CancellationToken::new(),
            });
        }
        workspace.interrupt_remote_work();
        assert!(workspace.loading.is_empty() && workspace.opening.is_empty());
        assert_eq!(
            workspace.documents[0].encode_for_save(),
            "local newer original"
        );
        assert_eq!(workspace.documents[1].encode_for_save(), "keep original");
        for doc in &workspace.documents[..2] {
            assert!(doc.is_modified);
            assert!(!doc.saving && !doc.reloading);
            assert!(doc.remote_error.is_some());
        }
        assert_ne!(
            workspace.documents[0].remote_error,
            workspace.documents[1].remote_error
        );
        assert_eq!(
            workspace.documents[2].remote_error.as_deref(),
            Some("previous error")
        );
        assert_eq!(workspace.documents[2].encode_for_save(), "unchanged");
        assert!(workspace.transfers[0].cancel.is_cancelled());
        assert!(matches!(workspace.transfers[0].result, Some(Err(_))));
        assert_eq!(workspace.transfers[0].done, 10);
        assert_eq!(workspace.transfers[1].result, Some(Ok(())));
        assert_eq!(
            workspace.transfers[2].result,
            Some(Err("original failure".into()))
        );
        assert!(!workspace.transfers[1].cancel.is_cancelled());
        let errors: Vec<_> = workspace
            .documents
            .iter()
            .map(|d| d.remote_error.clone())
            .collect();
        // Reconnecting after the loss should keep the original interruption visible.
        workspace.interrupt_remote_work();
        assert_eq!(
            workspace
                .documents
                .iter()
                .map(|d| d.remote_error.clone())
                .collect::<Vec<_>>(),
            errors
        );
        assert!(workspace.documents[0].undo());
        assert!(workspace.documents[0].is_modified);
    }
}
impl From<anyhow::Error> for SaveFailure {
    fn from(error: anyhow::Error) -> Self {
        Self {
            conflict: error.is::<shelly_ssh::sftp::SaveConflict>(),
            message: format!("{error:#}"),
        }
    }
}

impl Workspace {
    /// Retire interrupted work while keeping every local edit and completed result.
    pub fn interrupt_remote_work(&mut self) {
        self.loading.clear();
        self.opening.clear();
        for doc in &mut self.documents {
            if doc.saving {
                doc.remote_error = Some(cpui::t!("files-save-unconfirmed").to_string());
            } else if doc.reloading {
                doc.remote_error = Some(cpui::t!("files-reload-interrupted").to_string());
            }
            doc.saving = false;
            doc.reloading = false;
        }
        for transfer in &mut self.transfers {
            if transfer.result.is_none() {
                transfer.cancel.cancel();
                transfer.result = Some(Err(cpui::t!("files-connection-lost").to_string()));
            }
        }
    }

    pub fn finish_reload(
        &mut self,
        doc_id: &str,
        result: Result<EditorDocument, String>,
    ) -> Result<bool, String> {
        let Some(index) = self.documents.iter().position(|d| d.id == doc_id) else {
            return Ok(false);
        };
        let current = &mut self.documents[index];
        current.reloading = false;
        let mut replacement = match result {
            Ok(doc) => doc,
            Err(error) => {
                current.remote_error = Some(error.clone());
                return Err(error);
            }
        };
        if !current.reload_is_current() {
            current.remote_error = Some(cpui::t!("files-reload-edited").to_string());
            return Err(cpui::t!("files-reload-edited").to_string());
        }
        replacement.set_cursor(current.cursor_line, current.cursor_col);
        replacement.scroll_line = current
            .scroll_line
            .min(replacement.line_count().saturating_sub(1));
        if self.active_doc_id == doc_id {
            self.active_doc_id = replacement.id.clone();
        }
        self.documents[index] = replacement;
        Ok(true)
    }
    pub fn insert_directory(&mut self, requested: &str, directory: shelly_ssh::sftp::Directory) {
        if self.navigate.as_deref() == Some(requested) {
            self.navigate = None;
            self.root.clear();
            self.files.clear();
            self.loaded.clear();
            self.expanded.clear();
            self.tree_epoch += 1;
        }
        self.loaded.insert(requested.into());
        if self.root.is_empty() || self.root == requested {
            self.loaded.insert(directory.path.clone());
            self.root = directory.path;
            merge_children(&mut self.files, directory.files);
        } else if let Some(node) = node_mut(&mut self.files, requested) {
            merge_children(&mut node.children, directory.files);
        }
    }
}
fn merge_children(old: &mut Vec<RemoteFile>, mut new: Vec<RemoteFile>) {
    for node in &mut new {
        if let Some(existing) = old
            .iter_mut()
            .find(|n| n.id == node.id && n.is_dir() && node.is_dir())
        {
            node.children = std::mem::take(&mut existing.children);
        }
    }
    *old = new;
}
fn node_mut<'a>(nodes: &'a mut [RemoteFile], path: &str) -> Option<&'a mut RemoteFile> {
    for node in nodes {
        if node.id == path {
            return Some(node);
        }
        if let Some(found) = node_mut(&mut node.children, path) {
            return Some(found);
        }
    }
    None
}

pub enum FileOperation {
    Create(bool),
    Rename,
    Delete,
}
pub fn download_name(path: &str) -> String {
    let name: String = path
        .rsplit('/')
        .next()
        .unwrap_or("download")
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim_matches([' ', '.']);
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if name.is_empty()
        || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem.starts_with("COM")
        || stem.starts_with("LPT")
    {
        format!("download-{name}")
    } else {
        name.into()
    }
}
pub struct FileForm {
    pub session: String,
    pub path: String,
    pub name: String,
    pub operation: FileOperation,
}

pub fn render_form(
    ui: &mut cpui::Ui<'_>,
    form: &mut Option<FileForm>,
) -> Option<(String, FileCommand)> {
    use cpui::t;
    let mut result = None;
    let Some(form) = form else {
        return None;
    };
    if matches!(form.operation, FileOperation::Delete) {
        return ui
            .alert_dialog("files-operation", t!("files-delete"))
            .description(format!("{}\n{}", form.path, t!("files-delete-description")))
            .cancel(t!("common-cancel"))
            .confirm(t!("files-delete"))
            .danger()
            .confirmed()
            .then(|| (form.session.clone(), FileCommand::Remove(form.path.clone())));
    }
    ui.dialog("files-operation")
        .title(match form.operation {
            FileOperation::Create(false) => t!("files-new-file"),
            FileOperation::Create(true) => t!("files-new-directory"),
            FileOperation::Rename => t!("files-rename"),
            FileOperation::Delete => t!("files-delete"),
        })
        .children(|ui| {
            ui.text(&form.path).mono().text_sm();
            let deleting = matches!(form.operation, FileOperation::Delete);
            if deleting {
                ui.text(t!("files-delete-description")).text_sm();
            } else {
                ui.text_input(&mut form.name).autofocus();
            }
            ui.row().gap(8).justify_end().children(|ui| {
                if ui.button(t!("common-cancel")).ghost().clicked() {
                    ui.close_dialog("files-operation");
                }
                if ui.button(t!("files-confirm")).clicked() {
                    let name = form.name.trim();
                    if !deleting
                        && (name.is_empty()
                            || matches!(name, "." | "..")
                            || name.contains(['/', '\0', '\r', '\n']))
                    {
                        ui.toast(t!("files-invalid-name")).danger();
                        return;
                    }
                    let command = match form.operation {
                        FileOperation::Create(directory) => FileCommand::Create {
                            path: shelly_domain::remote_join(&form.path, name),
                            directory,
                        },
                        FileOperation::Rename => FileCommand::Rename {
                            from: form.path.clone(),
                            to: shelly_domain::remote_join(
                                shelly_domain::remote_parent(&form.path),
                                name,
                            ),
                        },
                        FileOperation::Delete => FileCommand::Remove(form.path.clone()),
                    };
                    result = Some((form.session.clone(), command));
                    ui.close_dialog("files-operation");
                }
            });
        });
    result
}

pub async fn run(
    mut rx: tokio::sync::mpsc::Receiver<FileCommand>,
    sftp: shelly_ssh::sftp::Sftp,
    id: String,
    host_id: String,
    generation: u64,
    events: crate::backend::Events,
    cancel: tokio_util::sync::CancellationToken,
) {
    let sftp = std::sync::Arc::new(sftp);
    let mut transfers = tokio::task::JoinSet::new();
    let slots = std::sync::Arc::new(tokio::sync::Semaphore::new(2));
    let work = async {
        while let Some(command) = rx.recv().await {
            while transfers.try_join_next().is_some() {}
            let event = match command {
                FileCommand::Transfer {
                    id: transfer_id,
                    upload,
                    local,
                    remote,
                    cancel: stop,
                } => {
                    let sftp = sftp.clone();
                    let events = events.clone();
                    let id = id.clone();
                    let slots = slots.clone();
                    transfers.spawn(async move {
                        let last = std::sync::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
                        let progress = |done,total| {
                            let mut last = last.lock().unwrap();
                            if last.elapsed() >= std::time::Duration::from_millis(100) || done == total {
                                *last = std::time::Instant::now();
                                events.send(&id,generation,crate::backend::Event::Files(FileEvent::Progress { id: transfer_id, done,total }));
                            }
                        };
                        let work = async {
                            let _slot = slots.acquire().await.unwrap();
                            if upload { sftp.upload(&local,&remote,progress).await } else { sftp.download(&remote,&local,progress).await }
                        };
                        let result = tokio::select! { _=stop.cancelled()=>Err(anyhow::anyhow!("传输已取消（若已进入最终提交，请刷新确认目标状态）")), r=work=>r }.map_err(|e| format!("{e:#}"));
                        events.send(&id,generation,crate::backend::Event::Files(FileEvent::Transferred { id: transfer_id, parent: shelly_domain::remote_parent(&remote).into(), result }));
                    });
                    continue;
                }
                FileCommand::List(path) => FileEvent::Listed {
                    result: sftp.list(&path).await.map_err(|e| format!("{e:#}")),
                    requested: path,
                },
                FileCommand::Open(path) => {
                    let result = match sftp.read_document(&path).await {
                        Ok(remote) => {
                            let document_id = format!("{id}:{}", uuid::Uuid::new_v4());
                            let host_id = host_id.clone();
                            tokio::task::spawn_blocking(move || {
                                EditorDocument::from_download(document_id, host_id, remote)
                            })
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| format!("{e:#}")))
                        }
                        Err(error) => Err(format!("{error:#}")),
                    };
                    FileEvent::Opened { path, result }
                }
                FileCommand::Reload { doc_id, path } => {
                    let result = match sftp.read_document(&path).await {
                        Ok(remote) => {
                            let document_id = format!("{id}:{}", uuid::Uuid::new_v4());
                            let host_id = host_id.clone();
                            tokio::task::spawn_blocking(move || {
                                EditorDocument::from_download(document_id, host_id, remote)
                            })
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| format!("{e:#}")))
                        }
                        Err(error) => Err(format!("{error:#}")),
                    };
                    FileEvent::Reloaded { doc_id, result }
                }
                FileCommand::Save {
                    doc_id,
                    original,
                    bytes,
                } => FileEvent::Saved {
                    doc_id,
                    result: sftp
                        .save_document(&original, &bytes)
                        .await
                        .map_err(SaveFailure::from),
                },
                FileCommand::Create { path, directory } => FileEvent::Changed {
                    parent: shelly_domain::remote_parent(&path).into(),
                    result: if directory {
                        sftp.mkdir(&path).await
                    } else {
                        sftp.create_file(&path).await
                    }
                    .map_err(|e| format!("{e:#}")),
                },
                FileCommand::Rename { from, to } => FileEvent::Changed {
                    parent: shelly_domain::remote_parent(&from).into(),
                    result: sftp.rename(&from, &to).await.map_err(|e| format!("{e:#}")),
                },
                FileCommand::Remove(path) => FileEvent::Changed {
                    parent: shelly_domain::remote_parent(&path).into(),
                    result: sftp.remove(&path).await.map_err(|e| format!("{e:#}")),
                },
            };
            events.send(&id, generation, crate::backend::Event::Files(event));
        }
    };
    tokio::select! { _=cancel.cancelled()=>{}, _=work=>{} }
}
