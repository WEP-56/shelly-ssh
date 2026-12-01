use cpui::{Ui, t};
use shelly_ssh::interaction::UserPrompt;
use zeroize::Zeroizing;

pub const DIALOG_AUTH: &str = "shelly-authentication";
pub struct AuthPrompt {
    pub session_id: String,
    pub generation: u64,
    pub request: Option<UserPrompt>,
    values: Vec<Zeroizing<String>>,
}
impl AuthPrompt {
    pub fn canceled(&self) -> bool {
        match self.request.as_ref() {
            Some(UserPrompt::TrustHost { reply, .. }) => reply.is_closed(),
            Some(UserPrompt::Secret { reply, .. }) => reply.is_closed(),
            Some(UserPrompt::Keyboard { reply, .. }) => reply.is_closed(),
            None => true,
        }
    }
    pub fn new(session_id: String, generation: u64, request: UserPrompt) -> Self {
        let count = match &request {
            UserPrompt::Keyboard { fields, .. } => fields.len(),
            UserPrompt::Secret { .. } => 1,
            _ => 0,
        };
        Self {
            session_id,
            generation,
            request: Some(request),
            values: (0..count).map(|_| Zeroizing::new(String::new())).collect(),
        }
    }
}

pub fn render(ui: &mut Ui<'_>, pending: &mut AuthPrompt) -> bool {
    let mut approved = false;
    let mut canceled = false;
    ui.dialog(DIALOG_AUTH)
        .title(t!("auth-title"))
        .children(|ui| {
            match pending.request.as_ref() {
                Some(UserPrompt::TrustHost {
                    host_alias, key, ..
                }) => {
                    ui.text(host_alias).font_semibold();
                    ui.text(format!("{}:{} · {}", key.hostname, key.port, key.algorithm))
                        .text_sm();
                    ui.text(&key.fingerprint).mono();
                    ui.text(t!("auth-host-key-note")).text_sm().muted();
                }
                Some(UserPrompt::Secret {
                    host_alias, label, ..
                }) => {
                    ui.text(host_alias).font_semibold();
                    ui.text(label);
                    approved = ui
                        .text_input(&mut pending.values[0])
                        .password()
                        .autofocus()
                        .submitted();
                }
                Some(UserPrompt::Keyboard {
                    host_alias,
                    name,
                    instructions,
                    fields,
                    ..
                }) => {
                    ui.text(host_alias).font_semibold();
                    if !name.is_empty() {
                        ui.text(name);
                    }
                    if !instructions.is_empty() {
                        ui.text(instructions).text_sm();
                    }
                    for (index, (label, echo)) in fields.iter().enumerate() {
                        ui.field(label).children(|ui| {
                            let input = ui
                                .text_input(&mut pending.values[index])
                                .when(index == 0, |input| input.autofocus());
                            approved |= if *echo {
                                input.submitted()
                            } else {
                                input.password().submitted()
                            };
                        });
                    }
                }
                None => {}
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button(t!("common-cancel")).clicked() {
                    canceled = true;
                }
                if ui.button(t!("auth-continue")).primary().clicked() {
                    approved = true;
                }
            });
        });
    if !ui.is_dialog_open(DIALOG_AUTH) {
        canceled = true;
    }
    if approved || canceled {
        if let Some(request) = pending.request.take() {
            match request {
                UserPrompt::TrustHost { reply, .. } => {
                    let _ = reply.send(approved && !canceled);
                }
                UserPrompt::Secret { reply, .. } => {
                    let _ = reply.send((approved && !canceled).then(|| pending.values.remove(0)));
                }
                UserPrompt::Keyboard { reply, .. } => {
                    let _ = reply
                        .send((approved && !canceled).then(|| std::mem::take(&mut pending.values)));
                }
            }
        }
        ui.close_dialog(DIALOG_AUTH);
        return true;
    }
    false
}
