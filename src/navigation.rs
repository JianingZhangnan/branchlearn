//! Source identity for native timeline navigation. Archive numbering is never
//! used as a native turn index. Pending/unanswered user inputs still count.
use crate::{adapter::transcript, core::storage, Result};
use anyhow::{bail, Context};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::BufRead,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineMapping {
    pub ordinal: usize,
    pub total: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceTarget {
    pub source_conversation_id: String,
    pub user_step: u64,
    pub assistant_step: u64,
    pub native_turn_start_step_index: u64,
    pub mapping_verified: bool,
    pub timeline_mappings: Vec<TimelineMapping>,
    pub question_unique: bool,
    #[serde(skip_serializing)]
    pub question: String,
}

pub fn target(session: &Path, node_id: &str, mode: &str) -> Result<SourceTarget> {
    let state = storage::load_state(session)?;
    let node = state.nodes.get(node_id).context("source node not found")?;
    if node.conversation_id.is_empty()
        || node.conversation_id.len() > 200
        || !node
            .conversation_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        bail!("invalid source conversation ID");
    }
    let source = state
        .conversations
        .get(&node.conversation_id)
        .filter(|c| !c.transcript_path.is_empty())
        .map(|c| PathBuf::from(&c.transcript_path))
        .unwrap_or_else(|| {
            crate::config::agy_home()
                .join("brain")
                .join(&node.conversation_id)
                .join(".system_generated/logs/transcript.jsonl")
        });
    let source = transcript::preferred_transcript(&source);
    let turns = transcript::parse_transcript(&source, &node.conversation_id, mode)?;
    let turn = turns
        .iter()
        .find(|t| t.user_step == node.user_step && t.assistant_step == node.assistant_step)
        .context("source step mapping is no longer present in the complete transcript")?;
    // Host Xkc excludes voice_turn inputs when native voice presentation is on;
    // Ezd additionally omits the coordinator welcome. Retain candidate sequences
    // and choose ONLY by the real native rail total, failing on ambiguity.
    // No inferred count from completed assistant responses or DAG node IDs.
    let mut inputs = BTreeMap::new();
    for line in std::io::BufReader::new(std::fs::File::open(&source)?).lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let entry: Value = match serde_json::from_str(line.trim_start_matches('\u{feff}')) {
            Ok(v) => v,
            Err(_) => bail!("incomplete source transcript; retry after the current write"),
        };
        if entry["type"] != "USER_INPUT" || entry["source"] != "USER_EXPLICIT" {
            continue;
        }
        let step = entry["step_index"]
            .as_u64()
            .or_else(|| entry["step_index"].as_str().and_then(|s| s.parse().ok()))
            .context("source user step missing")?;
        let tags = entry["tags"].as_array();
        let voice = tags.is_some_and(|a| a.iter().any(|v| v == "voice_turn"));
        let raw = transcript::extract_question(entry["content"].as_str().unwrap_or("")).0;
        let welcome = step == 0 && raw.starts_with("Wait for the user's first request. Don't read files or run tools, and don't write a reply; the app already shows a welcome.");
        let identity = (
            voice,
            welcome,
            entry["content"].clone(),
            entry["tags"].clone(),
        );
        // AGY appends revisions when a user edits/resends a question. A step
        // identifies one native turn, not an immutable log record. Keep its
        // latest content and presentation tags, including unanswered edits.
        inputs.insert(step, identity);
    }
    let (_, _, content, _) = inputs
        .get(&node.user_step)
        .context("source user input is no longer present")?;
    if transcript::extract_question(content.as_str().unwrap_or("")).0 != turn.question_raw {
        bail!("source question was edited; retry after its current answer is archived");
    }
    let mut mappings: Vec<TimelineMapping> = vec![];
    for filter in 0..4 {
        let steps: Vec<_> = inputs
            .iter()
            .filter(|(_, (voice, welcome, _, _))| {
                !(filter & 1 != 0 && *voice || filter & 2 != 0 && *welcome)
            })
            .map(|(step, _)| *step)
            .collect();
        if let Some(index) = steps.iter().position(|s| *s == node.user_step) {
            let mapping = TimelineMapping {
                ordinal: index + 1,
                total: steps.len(),
            };
            if !mappings
                .iter()
                .any(|m| m.ordinal == mapping.ordinal && m.total == mapping.total)
            {
                mappings.push(mapping);
            }
        }
    }
    if mappings.is_empty() {
        bail!("source user input is not a visible native turn");
    }
    // Count complete questions across all distinct inputs, including pending
    // ones. A loose canonical form makes uniqueness more conservative.
    let question_identity = normalize(&turn.question_clean);
    let question_unique = !question_identity.is_empty()
        && inputs
            .values()
            .filter(|(_, _, content, _)| {
                normalize(&transcript::extract_question(content.as_str().unwrap_or("")).1)
                    == question_identity
            })
            .count()
            == 1;
    Ok(SourceTarget {
        source_conversation_id: node.conversation_id.clone(),
        user_step: node.user_step,
        assistant_step: node.assistant_step,
        native_turn_start_step_index: node.user_step,
        mapping_verified: true,
        timeline_mappings: mappings,
        question_unique,
        question: turn.question_clean.clone(),
    })
}

pub fn normalize(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.nfkc()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}
