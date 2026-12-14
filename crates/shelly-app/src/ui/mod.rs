pub mod auth;
pub mod editor_area;
mod editor_find;
mod history;
pub mod host_rail;
pub mod live_terminal;
pub mod modals;
mod preferences;
pub mod sftp_box;
mod terminal_mouse;
pub mod terminal_stage;
pub mod titlebar;

pub fn modal_open(ui: &cpui::Ui<'_>) -> bool {
    [
        auth::DIALOG_AUTH,
        modals::DIALOG_PALETTE,
        modals::DIALOG_HOST_EDITOR,
        modals::DIALOG_PREFERENCES,
        modals::DIALOG_REMOVE_HOST,
        modals::DIALOG_REMOVE_SNIPPET,
        modals::DIALOG_CLEAR_HISTORY,
        "files-discard",
        "files-operation",
        "files-quit",
        "files-reload",
    ]
    .into_iter()
    .any(|id| ui.is_dialog_open(id))
}
