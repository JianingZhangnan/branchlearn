use crate::{
    config::{self, Config},
    core::{engine, storage},
    Result,
};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HookInput {
    pub conversation_id: String,
    pub workspace_paths: Vec<String>,
    pub transcript_path: String,
    pub artifact_directory_path: String,
    pub model_name: String,
    pub hook_event_name: String,
    pub cwd: String,
    pub termination_reason: String,
    pub error: String,
    pub fully_idle: bool,
    pub continuation_active: bool,
}
pub fn handle(input: &HookInput, config: &Config) -> Result<()> {
    if !config
        .allowed_termination_reasons
        .contains(&input.termination_reason)
        || input.conversation_id.is_empty()
    {
        return Ok(());
    }
    if !input.hook_event_name.is_empty() && input.hook_event_name != "Stop" {
        return Ok(());
    }
    let Some(dir) = config.route(
        &input.conversation_id,
        Path::new(&input.cwd),
        &input.workspace_paths,
    ) else {
        return Ok(());
    };
    let selection = std::time::Instant::now();
    if input.transcript_path.is_empty() {
        return Ok(());
    }
    let input_path = Path::new(&input.transcript_path);
    let path = super::transcript::preferred_transcript(input_path);
    if !path.is_file() {
        return Ok(());
    }
    storage::trace_timing("source_selection", selection);
    if path == input_path
        && path
            .file_name()
            .is_some_and(|n| n != "transcript_full.jsonl")
    {
        storage::log(
            &dir.join(".branchlearn"),
            "warning: full transcript unavailable; compact fallback",
        );
    }
    engine::sync_produced_turns(&dir, config, &path, &input.conversation_id, || {
        let timing = std::time::Instant::now();
        let mut turns = super::transcript::parse_resolved_transcript(
            &path,
            &input.conversation_id,
            &config.answer_capture_mode,
        )?;
        storage::trace_timing("parse", timing);
        for t in &mut turns {
            if t.model.is_empty() {
                t.model = input.model_name.clone();
            }
        }
        Ok(turns)
    })?;
    Ok(())
}
pub fn run_json(json: &str) -> Result<()> {
    let timing = std::time::Instant::now();
    let input: HookInput = serde_json::from_str(json)?;
    let cwd = if input.cwd.is_empty() {
        std::env::current_dir()?
    } else {
        PathBuf::from(&input.cwd)
    };
    let (mut c, path) = config::load_config(&cwd)?;
    storage::trace_timing("hook_config", timing);
    // Unbound/default-only reads stay completely non-mutating. Once activated,
    // serialize routing selection with archive relocation and reload after wait.
    if !c
        .allowed_termination_reasons
        .contains(&input.termination_reason)
        || (!input.hook_event_name.is_empty() && input.hook_event_name != "Stop")
        || c.route(&input.conversation_id, &cwd, &input.workspace_paths)
            .is_none()
    {
        return Ok(());
    }
    let _routing_gate = storage::FileLock::acquire_shared(&config::archive_gate(&path))?;
    c = config::load_config(&cwd)?.0;
    if c.enabled
        && !input.conversation_id.is_empty()
        && (input.hook_event_name.is_empty() || input.hook_event_name == "Stop")
        && c.allowed_termination_reasons
            .contains(&input.termination_reason)
        && !c.disabled_conversations.contains(&input.conversation_id)
        && !c.conversation_bindings.contains_key(&input.conversation_id)
        && c.route(&input.conversation_id, &cwd, &input.workspace_paths)
            .is_some()
    {
        config::update_config(&path, |latest| {
            if latest
                .route(&input.conversation_id, &cwd, &input.workspace_paths)
                .is_some()
            {
                latest.bind_default(&input.conversation_id, &cwd, &input.workspace_paths)?;
            }
            Ok(())
        })?;
        c = config::load_config(&cwd)?.0;
    }
    handle(&input, &c)
}
