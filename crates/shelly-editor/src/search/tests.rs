use super::*;
use crate::EditorDocument;
use std::time::{Duration, Instant};

fn doc(text: &str, query: &str, options: FindOptions) -> EditorDocument {
    let mut doc = EditorDocument::from_remote("d", "f", "h", "test.txt", "/test.txt", text);
    doc.find_open = true;
    doc.find_query = query.into();
    doc.find_options = options;
    settle(&mut doc);
    doc
}

fn settle(doc: &mut EditorDocument) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let (tx, rx) = std::sync::mpsc::channel();
    let wake: Wake = Arc::new(move || {
        let _ = tx.send(());
    });
    loop {
        doc.refresh_find(wake.clone());
        if !matches!(
            doc.find_status(),
            FindStatus::Searching | FindStatus::Replacing
        ) {
            return;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "search did not finish");
        let _ = rx.recv_timeout(remaining.min(Duration::from_millis(10)));
    }
}

#[test]
fn unicode_case_folding_whole_words_and_wrapped_navigation_use_character_ranges() {
    let options = FindOptions {
        case_sensitive: false,
        whole_word: true,
        regex: false,
    };
    let mut d = doc("foo food _foo FOO\nΣ σ ς\n你好你好 你好", "foo", options);
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready { count: 2, .. }
    ));
    assert!(d.find_next(false));
    assert_eq!(d.selected_text(), "foo");
    assert!(d.find_next(false));
    assert_eq!(d.selected_text(), "FOO");
    assert!(d.find_next(true));
    assert_eq!(d.selected_text(), "foo");
    d.find_query = "σ".into();
    settle(&mut d);
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready { count: 3, .. }
    ));
    d.find_query = "你好".into();
    settle(&mut d);
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready { count: 1, .. }
    ));
    assert!(d.find_next(false));
    assert_eq!(d.selected_text(), "你好");
    let mut operators = doc("a->b ->", "->", options);
    assert!(matches!(
        operators.find_status(),
        FindStatus::Ready { count: 2, .. }
    ));
    operators.find_options.case_sensitive = true;
    operators.find_query = "FOO".into();
    settle(&mut operators);
    assert!(matches!(
        operators.find_status(),
        FindStatus::Ready { count: 0, .. }
    ));
}

#[test]
fn regex_groups_multiline_and_zero_width_replacements_are_single_undo_transactions() {
    let options = FindOptions {
        regex: true,
        ..Default::default()
    };
    let original = "name=甲\r\nname=乙\r\n";
    let mut d = doc(original, r"(?m)^name=(?<value>.+)$", options);
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready { count: 2, .. }
    ));
    d.replacement = r"${value}\t$$\n".into();
    assert!(d.replace_matches(true));
    settle(&mut d);
    assert_eq!(d.take_find_notice(), Some(Ok(2)));
    assert_eq!(d.encode_for_save(), "甲\t$\r\n\r\n乙\t$\r\n\r\n");
    d.undo();
    assert_eq!(d.encode_for_save(), original);
    d.redo();
    assert!(d.encode_for_save().starts_with("甲\t$"));
    d.find_query = r"甲\t\$\n\n乙".into();
    settle(&mut d);
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready { count: 1, .. }
    ));
    let mut zero = doc("甲\n乙", r"^", options);
    assert!(zero.find_next(false));
    assert_eq!(zero.cursor_line, 0);
    assert!(zero.find_next(false));
    assert_eq!(zero.cursor_line, 1);
    assert!(zero.find_next(false));
    assert_eq!(zero.cursor_line, 0);
    zero.replacement = ">".into();
    assert!(zero.replace_matches(true));
    settle(&mut zero);
    assert_eq!(zero.encode_for_save(), ">甲\n>乙");
    zero.undo();
    assert_eq!(zero.encode_for_save(), "甲\n乙");
}

#[test]
fn literal_replacements_keep_dollars_backslashes_and_exact_case_variant_for_undo() {
    let mut d = doc(
        "Foo foo",
        "foo",
        FindOptions {
            case_sensitive: false,
            ..Default::default()
        },
    );
    d.replacement = r"$1\n".into();
    assert!(d.find_next(false));
    assert_eq!(d.selected_text(), "Foo");
    assert!(d.replace_matches(false));
    settle(&mut d);
    assert_eq!(d.encode_for_save(), "$1\\n foo");
    d.undo();
    assert_eq!(d.encode_for_save(), "Foo foo");
    settle(&mut d);
    d.select_all();
    assert!(
        !d.replace_matches(false),
        "a larger selection must not be overwritten as a match"
    );
    assert_eq!(d.encode_for_save(), "Foo foo");
    d.find_options.whole_word = true;
    d.find_query = "Fo".into();
    settle(&mut d);
    assert!(!d.replace_matches(true));
}

#[test]
fn invalid_queries_and_excessive_replacements_never_change_document() {
    let options = FindOptions {
        regex: true,
        ..Default::default()
    };
    for query in ["(", "(?=a)", r"(a)\1"] {
        let mut d = doc("aaaa", query, options);
        assert!(matches!(d.find_status(), FindStatus::Invalid(_)));
        assert!(!d.replace_matches(true));
        assert_eq!(d.encode_for_save(), "aaaa");
    }
    let raw = "x ".repeat(MAX_MATCHES + 1);
    let mut d = doc(&raw, "x", FindOptions::default());
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready {
            count: MAX_MATCHES,
            limited: true,
            ..
        }
    ));
    d.replacement = "z".into();
    assert!(d.replace_matches(true));
    settle(&mut d);
    assert!(matches!(d.take_find_notice(), Some(Err(_))));
    assert_eq!(d.encode_for_save(), raw);
    let raw = "a".repeat(2 * 1024 * 1024);
    let mut d = doc(&raw, r"(?s)(.+)", options);
    d.replacement = "$1".repeat(12);
    assert!(d.replace_matches(true));
    settle(&mut d);
    assert!(matches!(d.take_find_notice(), Some(Err(_))));
    assert_eq!(d.encode_for_save(), raw);
    assert!(!d.is_modified);
}

#[test]
fn pending_search_and_replace_cannot_overwrite_new_edits_or_query() {
    let mut d = doc("foo foo", "foo", FindOptions::default());
    d.replacement = "old result".into();
    assert!(d.replace_matches(true));
    d.set_cursor(0, 0);
    d.insert_text("new ");
    settle(&mut d);
    assert_eq!(d.encode_for_save(), "new foo foo");
    assert_eq!(d.take_find_notice(), None);
    d.find_query = "absent".into();
    d.refresh_find(Arc::new(|| {}));
    d.find_query = "new".into();
    settle(&mut d);
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready { count: 1, .. }
    ));
    assert!(d.find_next(false));
    assert_eq!(d.selected_text(), "new");
    d.find_open = false;
    d.refresh_find(Arc::new(|| {}));
    d.find_open = true;
    settle(&mut d);
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready { count: 1, .. }
    ));
}

#[test]
fn navigation_waits_for_current_query_and_discards_an_outdated_request() {
    let mut d = doc("foo food foo", "absent", FindOptions::default());
    d.find_query = "foo".into();
    assert!(!d.find_next(false));
    settle(&mut d);
    assert_eq!(d.selected_text(), "foo");
    assert_eq!(d.selection.from(), 0);
    d.find_query = "food".into();
    assert!(!d.find_next(false));
    d.find_query = "absent".into();
    settle(&mut d);
    assert_eq!(d.selection.from(), 0);
    assert_eq!(d.selected_text(), "foo");
    d.find_query = "food".into();
    assert!(!d.find_next(true));
    settle(&mut d);
    assert_eq!(d.selected_text(), "food");
}

#[test]
#[ignore = "manual 10 MiB background search and replacement latency measurement"]
fn profile_search_near_edit_limit() {
    let line = format!("needle{}\n", "x".repeat(97));
    let raw = line.repeat(100_000);
    let mut d = EditorDocument::from_remote("d", "f", "h", "large.txt", "/large.txt", &raw);
    d.find_open = true;
    d.find_query = "needle".into();
    let start = Instant::now();
    settle(&mut d);
    let search_ms = start.elapsed().as_millis();
    assert!(matches!(
        d.find_status(),
        FindStatus::Ready {
            count: 100_000,
            limited: false,
            ..
        }
    ));
    d.replacement = "changed".into();
    assert!(d.replace_matches(true));
    let start = Instant::now();
    let mut longest_poll = Duration::ZERO;
    let deadline = start + Duration::from_secs(30);
    let result = loop {
        let poll = Instant::now();
        d.refresh_find(Arc::new(|| {}));
        longest_poll = longest_poll.max(poll.elapsed());
        if let Some(result) = d.take_find_notice() {
            break result;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(result, Ok(100_000));
    let replace_ms = start.elapsed().as_millis();
    assert_eq!(d.encode_for_save(), raw.replace("needle", "changed"));
    let undo = Instant::now();
    d.undo();
    let undo_ms = undo.elapsed().as_millis();
    assert_eq!(d.encode_for_save(), raw);
    let redo = Instant::now();
    assert!(d.redo());
    let redo_ms = redo.elapsed().as_millis();
    assert_eq!(d.encode_for_save(), raw.replace("needle", "changed"));
    eprintln!(
        "bytes={} search_ms={search_ms} replace_ms={replace_ms} longest_ui_poll_us={} undo_ms={undo_ms} redo_ms={redo_ms}",
        raw.len(),
        longest_poll.as_micros()
    );
}
