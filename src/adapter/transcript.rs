use crate::{
    core::models::{MediaRef, QuoteInput, TurnInput},
    Result,
};
use anyhow::{bail, Context};
use regex::Regex;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub fn preferred_transcript(path: &Path) -> PathBuf {
    let full = path.with_file_name("transcript_full.jsonl");
    if full.is_file() {
        full
    } else {
        path.to_path_buf()
    }
}
fn section<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = s.find(&open)? + open.len();
    let end = s[start..].find(&close)? + start;
    Some(s[start..end].trim())
}
pub fn extract_question(content: &str) -> (String, String, Vec<QuoteInput>) {
    static BOUNDARY: OnceLock<Regex> = OnceLock::new();
    let raw = section(content, "USER_REQUEST")
        .unwrap_or(content.trim())
        .to_string();
    let clean = raw
        .replace("@[Quote]", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut quotes = vec![];
    if let Some(metadata) = section(content, "ADDITIONAL_METADATA") {
        if !metadata.contains("@[Quote] is a [Text Block]:") {
            return (raw, clean, quotes);
        }
        let boundary=BOUNDARY.get_or_init(||Regex::new(r"^(?:(@\[[^\]]+\]|/[\w-]+|@[^\s]+)\s+is a \[([^\]]+)\]:\s*|The user has uploaded \d+ image\(s\):\s*)$").unwrap());
        let mut active = false;
        let mut text = String::new();
        for line in metadata.lines() {
            if let Some(c) = boundary.captures(line.trim_end_matches('\r')) {
                if active && !text.trim().is_empty() {
                    quotes.push(QuoteInput {
                        text: text.trim().into(),
                        ..Default::default()
                    });
                }
                active = c.get(1).is_some_and(|m| m.as_str() == "@[Quote]")
                    && c.get(2).is_some_and(|m| m.as_str() == "Text Block");
                text.clear();
            } else if active {
                text.push_str(line);
                text.push('\n');
            }
        }
        if active && !text.trim().is_empty() {
            quotes.push(QuoteInput {
                text: text.trim().into(),
                ..Default::default()
            });
        }
    }
    (raw, clean, quotes)
}
#[derive(Default)]
struct Pending {
    turn: TurnInput,
    visible: Vec<(String, u64, bool)>,
    unsafe_final: bool,
}
fn finish(p: Pending, mode: &str) -> Option<TurnInput> {
    if p.visible.is_empty() || p.unsafe_final {
        return None;
    }
    let mut t = p.turn;
    if mode == "concat_visible" {
        t.assistant_step = p.visible.last()?.1;
        t.answer_markdown = p
            .visible
            .into_iter()
            .map(|x| x.0)
            .collect::<Vec<_>>()
            .join("\n\n");
    } else {
        let selected = p
            .visible
            .iter()
            .rev()
            .find(|x| !x.2)
            .or_else(|| p.visible.last())?;
        t.answer_markdown = selected.0.clone();
        t.assistant_step = selected.1;
    }
    Some(t)
}
pub fn infer_conversation_id(path: &Path) -> String {
    // AGY logs live under brain/<conversation>/.system_generated/logs/.
    path.ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == ".system_generated"))
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
}
/// Stream full JSONL; an incomplete final write is retried on the next sync.
pub fn parse_transcript(path: &Path, conversation_id: &str, mode: &str) -> Result<Vec<TurnInput>> {
    parse_resolved_transcript(&preferred_transcript(path), conversation_id, mode)
}
// Hook has already selected the preferred full transcript. Keep its selection
// through parsing instead of querying the same paths again.
pub(crate) fn parse_resolved_transcript(
    path: &Path,
    conversation_id: &str,
    mode: &str,
) -> Result<Vec<TurnInput>> {
    if !["final_only", "concat_visible"].contains(&mode) {
        bail!("invalid answer capture mode");
    }
    let opening = std::time::Instant::now();
    #[cfg(windows)]
    let f = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_SEQUENTIAL_SCAN: u32 = 0x0800_0000;
        // Preserve the sequential-read hint for the complete JSONL scan.
        std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_SEQUENTIAL_SCAN)
            .open(path)
    }
    .context("open transcript")?;
    #[cfg(not(windows))]
    let f = std::fs::File::open(path).context("open transcript")?;
    crate::core::storage::trace_timing("transcript_open", opening);
    let mut reader = BufReader::with_capacity(64 * 1024, f);
    let profiling = std::env::var_os("BRANCHLEARN_TRACE_TIMING").is_some();
    let mut read_time = std::time::Duration::ZERO;
    let mut decode_time = std::time::Duration::ZERO;
    let mut line = String::new();
    let mut pending = None;
    let mut turns = vec![];
    let mut line_no = 0;
    loop {
        line.clear();
        let reading = profiling.then(std::time::Instant::now);
        let count = reader.read_line(&mut line)?;
        if let Some(t) = reading {
            read_time += t.elapsed();
        }
        if count == 0 {
            break;
        }
        line_no += 1;
        if line.trim().is_empty() {
            continue;
        }
        let decoding = profiling.then(std::time::Instant::now);
        let parsed = serde_json::from_str(line.trim_start_matches('\u{feff}'));
        if let Some(t) = decoding {
            decode_time += t.elapsed();
        }
        let entry: Value = match parsed {
            Ok(v) => v,
            Err(_) if !line.ends_with('\n') => break,
            Err(_) => bail!("malformed transcript JSON at line {line_no}"),
        };
        let kind = entry["type"].as_str().unwrap_or("");
        if !((kind == "USER_INPUT" && entry["source"] == "USER_EXPLICIT")
            || (kind == "PLANNER_RESPONSE" && entry["source"] == "MODEL"))
        {
            continue;
        }
        let step = entry["step_index"]
            .as_u64()
            .or_else(|| entry["step_index"].as_str().and_then(|s| s.parse().ok()))
            .context("transcript step_index missing/invalid")?;
        if kind == "USER_INPUT" && entry["source"] == "USER_EXPLICIT" {
            if let Some(p) = pending.take() {
                if let Some(t) = finish(p, mode) {
                    turns.push(t);
                }
            }
            let content = entry["content"].as_str().unwrap_or("");
            let (raw, clean, quotes) = extract_question(content);
            let media = entry["media"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|m| {
                            Some(MediaRef {
                                mime_type: m["mime_type"].as_str().unwrap_or("").into(),
                                uri: m["uri"].as_str()?.into(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let t = TurnInput {
                conversation_id: conversation_id.into(),
                user_step: step,
                created_at: entry["created_at"].as_str().unwrap_or("").into(),
                model: entry["model"].as_str().unwrap_or("").into(),
                question_raw: raw,
                question_clean: clean,
                quotes,
                media,
                ..Default::default()
            };
            pending = Some(Pending {
                turn: t,
                ..Default::default()
            });
        } else if kind == "PLANNER_RESPONSE" && entry["source"] == "MODEL" {
            if let Some(p) = pending.as_mut() {
                // Never persist a known truncated answer from compact fallback.
                let truncated = entry["truncated_fields"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|x| x == "content"));
                let content = entry["content"].as_str().unwrap_or("");
                let complete = entry["status"].as_str().is_none_or(|s| s == "DONE");
                let tools = entry["tool_calls"]
                    .as_array()
                    .is_some_and(|a| !a.is_empty());
                if truncated || (!complete && !content.is_empty()) {
                    p.unsafe_final = true;
                }
                if !content.trim().is_empty() && !truncated && complete {
                    if !tools {
                        p.unsafe_final = false;
                    }
                    if let Some(old) = p.visible.iter_mut().find(|(_, s, _)| *s == step) {
                        *old = (content.into(), step, tools);
                    } else {
                        p.visible.push((content.into(), step, tools));
                    }
                }
            }
        }
    }
    if let Some(p) = pending {
        if let Some(t) = finish(p, mode) {
            turns.push(t);
        }
    }
    let mut unique: Vec<TurnInput> = Vec::new();
    let mut positions = std::collections::HashMap::new();
    for t in turns {
        if let Some(&index) = positions.get(&t.user_step) {
            unique[index] = t;
        } else {
            positions.insert(t.user_step, unique.len());
            unique.push(t);
        }
    }
    if profiling {
        crate::core::storage::trace_duration("transcript_read", read_time);
        crate::core::storage::trace_duration("transcript_decode", decode_time);
    }
    Ok(unique)
}
