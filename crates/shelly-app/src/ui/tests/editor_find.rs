use super::*;
use cpui::{
    App, Context, Offscreen, Theme,
    accesskit::{Action, ActionData, ActionRequest, NodeId, Role, TreeId},
};
use std::time::{Duration, Instant};

struct FindApp {
    doc: EditorDocument,
    modal: bool,
    restore_focus: bool,
}
impl App for FindApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.set_language("en-US");
        if self.modal {
            ui.open_dialog("test-modal");
        }
        self.restore_focus |= render(ui, &mut self.doc, self.modal);
        ui.dialog("test-modal").title("Test modal").children(|ui| {
            ui.text("Blocked");
        });
    }
}

struct Driver {
    app: FindApp,
    ctx: Context,
    target: Offscreen,
}
impl Driver {
    fn frame(&mut self) {
        self.ctx.frame(&mut self.target, &mut self.app);
    }
    fn settle(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            self.frame();
            if !matches!(
                self.app.doc.find_status(),
                FindStatus::Searching | FindStatus::Replacing
            ) {
                // render() polls the worker both before and after declaring the
                // buttons. A result arriving at the second poll updates the model
                // while this frame's accessibility tree still has disabled buttons.
                // Render that settled model before dispatching the next UI action.
                self.frame();
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn node(&self, label: &str) -> NodeId {
        self.ctx
            .accessibility()
            .nodes
            .into_iter()
            .find(|(_, node)| node.label() == Some(label) && node.role() != Role::Label)
            .unwrap_or_else(|| panic!("missing {label}"))
            .0
    }
    #[track_caller]
    fn act(&mut self, id: NodeId, action: Action, data: Option<ActionData>) {
        assert!(self.ctx.accessibility_action(ActionRequest {
            action,
            target_tree: TreeId::ROOT,
            target_node: id,
            data
        }));
        self.frame();
        self.frame();
    }
}

#[test]
fn search_controls_toggle_options_navigate_and_preserve_modal_focus() {
    crate::i18n::build_translations().install();
    let mut doc =
        EditorDocument::from_remote("d", "f", "h", "file.txt", "/file.txt", "Foo food foo");
    doc.find_open = true;
    doc.find_query = "foo".into();
    let mut d = Driver {
        app: FindApp {
            doc,
            modal: false,
            restore_focus: false,
        },
        ctx: Context::new(Theme::light()),
        target: Offscreen::new(700., 260., 1.).unwrap(),
    };
    d.settle();
    assert!(matches!(
        d.app.doc.find_status(),
        FindStatus::Ready { count: 2, .. }
    ));
    d.act(d.node("Match case"), Action::Click, None);
    d.act(d.node("Whole word"), Action::Click, None);
    d.settle();
    assert!(!d.app.doc.find_options.case_sensitive && d.app.doc.find_options.whole_word);
    assert!(matches!(
        d.app.doc.find_status(),
        FindStatus::Ready { count: 2, .. }
    ));
    d.act(d.node("Next"), Action::Click, None);
    assert_eq!(d.app.doc.selected_text(), "Foo");
    d.act(d.node("Next"), Action::Click, None);
    assert_eq!(d.app.doc.selected_text(), "foo");
    d.act(d.node("Previous"), Action::Click, None);
    assert_eq!(d.app.doc.selected_text(), "Foo");
    let input = d
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::TextInput)
        .unwrap()
        .0;
    d.act(input, Action::SetValue, Some(ActionData::Value("(".into())));
    d.act(d.node("Regular expression"), Action::Click, None);
    d.settle();
    assert!(matches!(d.app.doc.find_status(), FindStatus::Invalid(_)));
    let replace = d.node("Replace all");
    assert!(!d.ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: replace,
        data: None
    }));
    d.app.doc.find_options.regex = false;
    d.app.doc.find_query = "foo".into();
    d.settle();
    let next = d.node("Next");
    let before = d.app.doc.selected_text();
    d.app.modal = true;
    d.frame();
    assert!(!d.ctx.accessibility_action(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: next,
        data: None
    }));
    d.ctx.input.keys.push(Key::Enter);
    d.frame();
    assert_eq!(d.app.doc.selected_text(), before);
    d.app.modal = false;
    d.ctx.input.keys.push(Key::Escape);
    d.frame();
    d.frame();
    let input = d
        .ctx
        .accessibility()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::TextInput)
        .unwrap()
        .0;
    d.act(input, Action::Focus, None);
    d.ctx.input.keys.push(Key::Escape);
    d.frame();
    assert!(!d.app.doc.find_open);
    assert!(d.app.restore_focus);
    assert_eq!(d.app.doc.encode_for_save(), "Foo food foo");
}
