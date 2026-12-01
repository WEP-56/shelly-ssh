//! Search controls share the editor model's background match/replace state.
use cpui::{Key, Ui, t};
use shelly_editor::{EditorDocument, FindStatus};
use std::sync::Arc;

pub(super) fn render(ui: &mut Ui<'_>, doc: &mut EditorDocument, modal: bool) -> bool {
    let wake = ui.waker();
    doc.refresh_find(Arc::new(move || wake.wake()));
    if let Some(result) = doc.take_find_notice() {
        match result {
            Ok(count) => {
                ui.toast(t!("editor-replaced", count = count));
            }
            Err(error) => {
                ui.toast(error).danger();
            }
        }
    }
    if !doc.find_open {
        return false;
    }
    let mut close = false;
    let mut next = None;
    let mut replace = None;
    ui.column().w_fill().gap(4).p(6).children(|ui| {
        ui.row().w_fill().gap(4).children(|ui| {
            let field = ui
                .text_input(&mut doc.find_query)
                .placeholder(t!("editor-find"))
                .max_length(16 * 1024)
                .autofocus()
                .response();
            if !modal && field.submitted() {
                next = Some(ui.input().shift);
            }
            // TextInput releases focus on Escape before returning its response.
            close |= !modal && field.focused() && ui.input().keys.contains(&Key::Escape);
            let ready = matches!(doc.find_status(), FindStatus::Ready { count: 1.., .. });
            if ui
                .button(t!("editor-find-next"))
                .small()
                .disabled(!ready)
                .clicked()
            {
                next = Some(false);
            }
            if ui
                .button(t!("editor-find-prev"))
                .small()
                .disabled(!ready)
                .clicked()
            {
                next = Some(true);
            }
            close |= ui
                .button("×")
                .aria_label(t!("editor-find-close"))
                .tooltip(t!("editor-find-close"))
                .ghost()
                .small()
                .clicked();
        });
        ui.row().w_fill().gap(4).items_center().children(|ui| {
            ui.toggle(&mut doc.find_options.case_sensitive, "Aa")
                .aria_label(t!("editor-find-case"))
                .tooltip(t!("editor-find-case"))
                .small();
            ui.toggle(&mut doc.find_options.whole_word, "ab")
                .aria_label(t!("editor-find-word"))
                .tooltip(t!("editor-find-word"))
                .small();
            ui.toggle(&mut doc.find_options.regex, ".*")
                .aria_label(t!("editor-find-regex"))
                .tooltip(t!("editor-find-regex-help"))
                .small();
            match doc.find_status() {
                FindStatus::Empty => {}
                FindStatus::Searching => {
                    ui.text(t!("editor-find-searching")).text_sm().muted();
                }
                FindStatus::Replacing => {
                    ui.text(t!("editor-find-replacing")).text_sm().muted();
                }
                FindStatus::Ready {
                    count,
                    current,
                    limited,
                } => {
                    let message = if limited {
                        t!("editor-find-limited", count = count)
                    } else {
                        t!(
                            "editor-find-count",
                            current = current.unwrap_or(0),
                            count = count
                        )
                    };
                    ui.text(message).text_sm().muted();
                }
                FindStatus::Invalid(_) => {
                    ui.text(t!("editor-find-invalid")).text_sm();
                }
            }
        });
        ui.row().w_fill().gap(4).children(|ui| {
            let input = ui
                .text_input(&mut doc.replacement)
                .placeholder(t!("editor-replace"))
                .tooltip(t!("editor-replace-help"))
                .response();
            close |= !modal && input.focused() && ui.input().keys.contains(&Key::Escape);
            let ready = matches!(doc.find_status(), FindStatus::Ready { count: 1.., .. });
            if ui
                .button(t!("editor-replace"))
                .small()
                .disabled(!ready)
                .clicked()
            {
                replace = Some(false);
            }
            let all = matches!(
                doc.find_status(),
                FindStatus::Ready {
                    count: 1..,
                    limited: false,
                    ..
                }
            );
            if ui
                .button(t!("editor-replace-all"))
                .small()
                .disabled(!all)
                .clicked()
            {
                replace = Some(true);
            }
        });
        if let FindStatus::Invalid(error) = doc.find_status() {
            ui.text(error).text_sm().muted();
        }
    });
    if close {
        doc.find_open = false;
    }
    let wake = ui.waker();
    doc.refresh_find(Arc::new(move || wake.wake()));
    if !modal {
        if let Some(backwards) = next {
            doc.find_next(backwards);
            doc.ensure_cursor_visible(12);
        }
        if let Some(all) = replace {
            doc.replace_matches(all);
        }
    }
    close
}

#[cfg(test)]
#[path = "tests/editor_find.rs"]
mod tests;
