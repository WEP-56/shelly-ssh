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
        result: Result<RemoteDocument, String>,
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

impl Workspace {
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
                FileCommand::Save {
                    doc_id,
                    original,
                    bytes,
                } => FileEvent::Saved {
                    doc_id,
                    result: sftp
                        .save_document(&original, &bytes)
                        .await
                        .map_err(|e| format!("{e:#}")),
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
