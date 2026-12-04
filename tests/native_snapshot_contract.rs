#[path = "../src/native_snapshot.rs"]
mod snapshot;

use anyhow::{bail, Result};
use snapshot::{source_elements, Kind, Node};

#[derive(Clone, Debug)]
struct Entry {
    kind: Kind,
    text: &'static str,
    children: Vec<Entry>,
    broken: bool,
}
impl Node for Entry {
    fn kind(&self) -> Result<Kind> {
        Ok(self.kind)
    }
    fn children(&self) -> Result<Vec<Self>> {
        if self.broken {
            bail!("incomplete snapshot");
        }
        Ok(self.children.clone())
    }
}
fn entry(kind: Kind, text: &'static str, children: Vec<Entry>) -> Entry {
    Entry {
        kind,
        text,
        children,
        broken: false,
    }
}
fn text(value: &'static str) -> Entry {
    entry(Kind::Text, value, vec![])
}

#[test]
fn embedded_plugin_and_draft_cannot_supply_native_question_or_headings() {
    let root = entry(
        Kind::Document,
        "host",
        vec![
            text("Agent said"),
            text("answer"),
            entry(
                Kind::Document,
                "plugin",
                vec![text("You said"), text("spoofed question")],
            ),
            entry(
                Kind::Editable,
                "composer",
                vec![text("You said"), text("unsent question")],
            ),
            entry(
                Kind::Other,
                "native bubble",
                vec![text("You said"), text("real question")],
            ),
            text("Agent said"),
            text("real answer"),
        ],
    );
    let found: Vec<_> = source_elements(root)
        .unwrap()
        .into_iter()
        .filter(|n| n.kind == Kind::Text)
        .map(|n| n.text)
        .collect();
    assert_eq!(
        found,
        [
            "Agent said",
            "answer",
            "You said",
            "real question",
            "Agent said",
            "real answer"
        ]
    );
}

#[test]
fn missing_children_rejects_the_entire_sample_instead_of_losing_answer_boundary() {
    let mut broken = entry(
        Kind::Other,
        "missing assistant section",
        vec![text("Agent said")],
    );
    broken.broken = true;
    let root = entry(
        Kind::Document,
        "host",
        vec![text("You said"), text("question"), broken],
    );
    assert!(source_elements(root)
        .unwrap_err()
        .to_string()
        .contains("incomplete snapshot"));
}

#[test]
fn bounds_apply_to_deep_and_wide_snapshots() {
    let mut deep = text("question");
    for _ in 0..91 {
        deep = entry(Kind::Other, "wrapper", vec![deep]);
    }
    assert!(source_elements(deep).is_err());
    assert!(source_elements(entry(Kind::Document, "host", vec![text("question"); 16000])).is_err());
}

#[test]
fn each_new_sample_uses_its_own_content_and_boundaries() {
    let old = entry(
        Kind::Document,
        "host",
        vec![text("You said"), text("old question")],
    );
    let new = entry(
        Kind::Document,
        "host",
        vec![text("You said"), text("edited question")],
    );
    assert_eq!(source_elements(old).unwrap()[1].text, "old question");
    assert_eq!(source_elements(new).unwrap()[1].text, "edited question");
}

#[test]
fn plugin_and_editor_buttons_cannot_impersonate_native_panel_controls() {
    let button = || entry(Kind::Button, "最大化面板", vec![]);
    let root = entry(
        Kind::Document,
        "host",
        vec![
            entry(Kind::Document, "plugin", vec![button()]),
            entry(Kind::Editable, "editor", vec![button()]),
            button(),
        ],
    );
    let found: Vec<_> = source_elements(root)
        .unwrap()
        .into_iter()
        .filter(|n| n.kind == Kind::Button)
        .collect();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "最大化面板");
}

#[test]
fn composer_identity_is_kept_while_its_text_and_plugin_inputs_are_excluded() {
    let composer = || entry(Kind::Editable, "Message input", vec![text("unsent draft")]);
    let root = entry(
        Kind::Document,
        "host",
        vec![
            entry(Kind::Document, "plugin", vec![composer()]),
            composer(),
        ],
    );
    let found = source_elements(root).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].kind, Kind::Editable);
    assert_eq!(found[0].text, "Message input");
}

fn leaves(values: &[(bool, &str)]) -> Vec<(bool, String)> {
    values
        .iter()
        .map(|(heading, text)| (*heading, text.to_string()))
        .collect()
}

#[test]
fn exact_complete_first_user_leaf_is_required_for_scroll_target() {
    let entries = leaves(&[
        (true, "Agent said"),
        (false, "question"),
        (true, "You said"),
        (false, ""),
        (false, "question"),
        (true, "Agent said"),
        (false, "question"),
    ]);
    assert_eq!(
        snapshot::unique_user_question_index(&entries, "question").unwrap(),
        Some(4)
    );
    let partial = leaves(&[
        (true, "You said"),
        (false, "question suffix"),
        (false, "question"),
    ]);
    assert_eq!(
        snapshot::unique_user_question_index(&partial, "question").unwrap(),
        None
    );
}

#[test]
fn duplicate_user_questions_are_rejected_even_if_only_one_is_visible() {
    let entries = leaves(&[
        (true, "You said"),
        (false, "question"),
        (true, "Agent said"),
        (false, "answer"),
        (true, "You said"),
        (false, "question"),
    ]);
    assert!(snapshot::unique_user_question_index(&entries, "question").is_err());
}

#[test]
fn assistant_copy_and_unheaded_text_cannot_replace_missing_history() {
    let entries = leaves(&[
        (false, "question"),
        (true, "Agent said"),
        (false, "question"),
    ]);
    assert_eq!(
        snapshot::unique_user_question_index(&entries, "question").unwrap(),
        None
    );
}

#[test]
fn history_pager_requires_exact_label_and_incomplete_positive_counts() {
    assert_eq!(
        snapshot::older_message_counts("Load older messages, showing 32 of 46"),
        Some((32, 46))
    );
    for label in [
        "Load older messages",
        "Load older messages, showing 0 of 46",
        "Load older messages, showing 46 of 46",
        "Load older messages, showing 47 of 46",
        "Load older messages, showing 32 of 46 extra",
        "spoof Load older messages, showing 32 of 46",
    ] {
        assert_eq!(snapshot::older_message_counts(label), None);
    }
}

#[test]
fn only_native_rail_is_retained_for_timeline_mapping() {
    let root = entry(
        Kind::Document,
        "host",
        vec![
            entry(
                Kind::Document,
                "plugin",
                vec![entry(Kind::Rail, "Conversation turns", vec![])],
            ),
            entry(
                Kind::Rail,
                "Conversation turns",
                vec![entry(Kind::Button, "Turn 1 of 1", vec![])],
            ),
        ],
    );
    let found = source_elements(root).unwrap();
    assert_eq!(found.iter().filter(|e| e.kind == Kind::Rail).count(), 1);
    assert_eq!(found.iter().filter(|e| e.kind == Kind::Button).count(), 1);
}

#[test]
fn history_requires_actual_larger_counts_not_loading_or_changed_totals() {
    let before = "Load older messages, showing 32 of 96";
    assert!(snapshot::history_advanced(
        before,
        "Load older messages, showing 64 of 96"
    ));
    assert!(snapshot::history_advanced(
        before,
        "No more older messages, showing 96 of 96"
    ));
    for after in [
        "Loading older messages",
        "Load older messages, showing 32 of 96",
        "Load older messages, showing 64 of 97",
        "No more older messages, showing 97 of 96",
        "spoof Load older messages, showing 64 of 96",
    ] {
        assert!(!snapshot::history_advanced(before, after));
    }
}
