//! Independent public-API error-boundary contracts for concurrent preparation.
use branchlearn::{
    adapter::transcript,
    config::Config,
    core::{engine, models::TurnInput, storage},
};
use std::{
    fs,
    panic::{catch_unwind, AssertUnwindSafe},
    path::Path,
};

fn turn(step: u64) -> TurnInput {
    TurnInput {
        conversation_id: "synthetic-producer-contract".into(),
        user_step: step,
        assistant_step: step + 1,
        question_clean: "Synthetic question".into(),
        answer_markdown: "Synthetic answer with $x^2$.".into(),
        ..Default::default()
    }
}

fn assert_no_prepared_files(dir: &Path) {
    for folder in [dir.to_path_buf(), dir.join(".branchlearn")] {
        for entry in fs::read_dir(folder).unwrap() {
            assert!(!entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".tmp."));
        }
    }
}

fn failed_producer_preserves_committed_data(panics: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("topic");
    let source = tmp.path().join("transcript.jsonl");
    fs::write(&source, "synthetic allocation-size hint\n").unwrap();
    let config = Config::default();
    engine::sync_turns(&dir, &[turn(0)], &config, Some(&source)).unwrap();
    let before: Vec<_> = ["1.md", "_index.md", ".branchlearn/state.json"]
        .iter()
        .map(|name| (*name, fs::read(dir.join(name)).unwrap()))
        .collect();
    let result = catch_unwind(AssertUnwindSafe(|| {
        engine::sync_produced_turns(
            &dir,
            &config,
            &source,
            "synthetic-producer-contract",
            || {
                if panics {
                    panic!("synthetic reader panic");
                }
                Err(anyhow::anyhow!("synthetic source error"))
            },
        )
    }));
    assert!(result.is_ok(), "worker panic must become an API error");
    assert!(result.unwrap().is_err());
    for (name, bytes) in before {
        assert_eq!(fs::read(dir.join(name)).unwrap(), bytes, "changed {name}");
    }
    assert!(!dir.join("2.md").exists());
    assert!(!dir.join(".branchlearn/transaction.json").exists());
    assert_no_prepared_files(&dir);
    // A following writer succeeds: the failure path released the session lock.
    let report = engine::sync_turns(&dir, &[turn(2)], &config, Some(&source)).unwrap();
    assert_eq!(report.added, 1);
    assert_eq!(report.nodes, 2);
}

#[test]
fn producer_error_preserves_notes_and_releases_prepared_files_and_lock() {
    failed_producer_preserves_committed_data(false);
}

#[test]
fn producer_panic_preserves_notes_and_releases_prepared_files_and_lock() {
    failed_producer_preserves_committed_data(true);
}

#[test]
fn producer_panic_and_session_open_failure_return_error_without_unwinding() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("occupied-topic");
    let source = tmp.path().join("transcript.jsonl");
    fs::write(&dir, "USER OWNED FILE").unwrap();
    fs::write(&source, "synthetic source").unwrap();
    let config = Config::default();
    let result = catch_unwind(AssertUnwindSafe(|| {
        engine::sync_produced_turns(
            &dir,
            &config,
            &source,
            "synthetic-producer-contract",
            || panic!("synthetic reader panic while opening failed"),
        )
    }));
    assert!(result.is_ok());
    assert!(result.unwrap().is_err());
    assert_eq!(fs::read_to_string(&dir).unwrap(), "USER OWNED FILE");
}

#[test]
fn direct_commit_establishes_fresh_and_nested_parents() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("new-topic");
    let writes = [
        ("1.md", "root note"),
        ("nested/first.md", "first nested note"),
        ("nested/second.md", "second nested note"),
        ("other/deep/third.md", "different parent"),
        (".branchlearn/state.json", "{}"),
    ];
    storage::commit(
        &dir,
        writes
            .iter()
            .map(|(p, s)| (p.to_string(), s.to_string()))
            .collect(),
        vec![],
    )
    .unwrap();
    for (path, expected) in writes {
        assert_eq!(fs::read_to_string(dir.join(path)).unwrap(), expected);
    }
    assert!(!dir.join(".branchlearn/transaction.json").exists());
    assert_no_prepared_files(&dir);
}

#[test]
fn public_parser_keeps_full_first_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let compact = tmp.path().join("transcript.jsonl");
    let full = tmp.path().join("transcript_full.jsonl");
    let records = |answer: &str| {
        format!(
            "{}\n{}\n",
            serde_json::json!({"step_index":0,"type":"USER_INPUT","source":"USER_EXPLICIT","status":"DONE","content":"<USER_REQUEST>Fixture question</USER_REQUEST>"}),
            serde_json::json!({"step_index":1,"type":"PLANNER_RESPONSE","source":"MODEL","status":"DONE","content":answer})
        )
    };
    fs::write(&compact, records("TRUNCATED")).unwrap();
    fs::write(&full, records("Complete answer with $x^2$.")).unwrap();
    let turns =
        transcript::parse_transcript(&compact, "synthetic-public-parser", "final_only").unwrap();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].answer_markdown, "Complete answer with $x^2$.");
}
