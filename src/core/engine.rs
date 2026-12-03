use super::{
    injector::{answer_offset, inject_link},
    matcher::{match_quote, MatchCandidate},
    models::*,
    storage::{self, FileLock},
    tree,
};
use crate::{adapter::transcript, config::Config, Result};
use anyhow::{bail, Context};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Default, Serialize)]
pub struct SyncReport {
    pub added: usize,
    pub skipped: usize,
    pub nodes: usize,
    pub warnings: Vec<String>,
}
struct Session {
    dir: PathBuf,
    _lock: FileLock,
    state: State,
    files: BTreeMap<String, PathBuf>,
    disk_ids: Vec<String>,
    docs: BTreeMap<String, String>,
    dirty: bool,
    forced_docs: HashSet<String>,
    case_renames: Vec<storage::CaseRename>,
    prepared: storage::PreparedFiles,
}
impl Session {
    fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let lock = FileLock::acquire(&dir.join(".branchlearn/lock"))?;
        storage::recover_transaction(dir)?;
        let state = storage::load_state(dir)?;
        let mut files = tree::scan_node_files(dir)?;
        let disk_ids = files.keys().cloned().collect();
        for id in state.nodes.keys() {
            if files.contains_key(id) {
                continue;
            }
            if let Some(path) = tree::resolve_frontmatter_file(dir, id)? {
                let aliases: Vec<_> = files
                    .iter()
                    .filter(|(_, p)| **p == path)
                    .map(|(id, _)| id.clone())
                    .collect();
                for alias in aliases {
                    if state.nodes.contains_key(&alias) {
                        bail!("two state nodes resolve to the same file");
                    }
                    files.remove(&alias);
                }
                files.insert(id.clone(), path);
            }
        }
        let mut s = Self {
            dir: dir.into(),
            _lock: lock,
            state,
            files,
            disk_ids,
            docs: BTreeMap::new(),
            dirty: false,
            forced_docs: HashSet::new(),
            case_renames: vec![],
            prepared: storage::PreparedFiles::default(),
        };
        s.reconcile_names()?;
        Ok(s)
    }
    fn load_docs(&mut self) -> Result<()> {
        for (id, p) in &self.files {
            if !self.docs.contains_key(id) {
                self.docs.insert(id.clone(), fs::read_to_string(p)?);
            }
        }
        Ok(())
    }
    fn reconcile_names(&mut self) -> Result<()> {
        let mut renames = vec![];
        for (id, p) in &self.files {
            let name = storage::stem(p);
            let old = self
                .state
                .filenames
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.clone());
            if self.state.nodes.contains_key(id) {
                if old != name {
                    renames.push((old, name.clone()));
                }
                if self.state.filenames.get(id) != Some(&name) {
                    self.state.filenames.insert(id.clone(), name);
                    self.dirty = true;
                }
            }
        }
        if !renames.is_empty() {
            self.load_docs()?;
        }
        for (old, new) in renames {
            for text in self.docs.values_mut() {
                let next = storage::rewrite_links(text, &old, &new)?;
                if *text != next {
                    *text = next;
                    self.dirty = true;
                }
            }
        }
        Ok(())
    }
    fn save(&mut self, removes: Vec<String>, force: bool) -> Result<()> {
        if !self.dirty && !force {
            return Ok(());
        }
        let timing = std::time::Instant::now();
        let mut writes = BTreeMap::new();
        for (id, doc) in &self.docs {
            let p = &self.files[id];
            if self.forced_docs.contains(id) || !p.exists() || fs::read_to_string(p)? != *doc {
                writes.insert(
                    p.file_name()
                        .context("node filename")?
                        .to_string_lossy()
                        .into_owned(),
                    doc.clone(),
                );
            }
        }
        writes.insert(
            "_index.md".into(),
            storage::render_index(&self.state, &self.files),
        );
        writes.insert(
            ".branchlearn/state.json".into(),
            serde_json::to_string_pretty(&self.state)?,
        );
        storage::trace_timing("save_plan", timing);
        storage::commit_prepared(
            &self.dir,
            writes,
            removes,
            std::mem::take(&mut self.case_renames),
            std::mem::take(&mut self.prepared),
        )?;
        self.dirty = false;
        Ok(())
    }
    fn candidates(&mut self) -> Result<Vec<MatchCandidate>> {
        self.load_docs()?;
        let mut ids: Vec<_> = self.state.nodes.keys().cloned().collect();
        ids.sort_by(|a, b| {
            self.state.nodes[b]
                .created_at
                .cmp(&self.state.nodes[a].created_at)
                .then_with(|| {
                    let ai = self
                        .state
                        .node_order
                        .iter()
                        .position(|x| x == a)
                        .unwrap_or(0);
                    let bi = self
                        .state
                        .node_order
                        .iter()
                        .position(|x| x == b)
                        .unwrap_or(0);
                    bi.cmp(&ai)
                })
        });
        Ok(ids
            .into_iter()
            .filter_map(|id| {
                let doc = self.docs.get(&id)?;
                let offset = answer_offset(doc)?;
                Some(MatchCandidate {
                    node_id: id,
                    answer: doc[offset..].into(),
                })
            })
            .collect())
    }
}
fn copy_media(dir: &Path, refs: &[MediaRef], warnings: &mut Vec<String>) -> Result<Vec<String>> {
    let mut names = vec![];
    for media in refs {
        let p = if media.uri.starts_with("file:") {
            url::Url::parse(&media.uri)
                .ok()
                .and_then(|u| u.to_file_path().ok())
        } else {
            Some(PathBuf::from(&media.uri))
        };
        let Some(path) = p.filter(|p| p.is_file()) else {
            warnings.push("media source is unavailable".into());
            continue;
        };
        let bytes = fs::read(&path)?;
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .filter(|s| s.len() <= 10 && s.bytes().all(|b| b.is_ascii_alphanumeric()))
            .map(|s| format!(".{}", s.to_lowercase()))
            .unwrap_or_else(|| {
                match media.mime_type.as_str() {
                    "image/jpeg" => ".jpg",
                    "image/webp" => ".webp",
                    "image/gif" => ".gif",
                    _ => ".png",
                }
                .into()
            });
        let mut name = format!("assets/media_{}{ext}", &hash[..10]);
        if dir.join(&name).exists() && fs::read(dir.join(&name))? != bytes {
            name = format!("assets/media_{hash}{ext}");
        }
        if !dir.join(&name).exists() {
            storage::atomic_write(&dir.join(&name), &bytes)?;
        }
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}
/// Frontend-independent entry point. One session lock and recoverable transaction per batch.
pub fn sync_turns(
    dir: &Path,
    turns: &[TurnInput],
    config: &Config,
    transcript_path: Option<&Path>,
) -> Result<SyncReport> {
    let timing = std::time::Instant::now();
    config.validate()?;
    let session = Session::open(dir)?;
    storage::trace_timing("session_open", timing);
    apply_turns(dir, turns, config, transcript_path, session, None)
}
/// Parse a source concurrently with lock/recovery/state loading. The producer
/// must succeed before any new note is published; source size is allocation-only.
pub fn sync_produced_turns<F>(
    dir: &Path,
    config: &Config,
    transcript_path: &Path,
    conversation_id: &str,
    producer: F,
) -> Result<SyncReport>
where
    F: FnOnce() -> Result<Vec<TurnInput>> + Send,
{
    config.validate()?;
    let length = fs::metadata(transcript_path).ok().map(|m| m.len());
    std::thread::scope(|scope| {
        let source = std::thread::Builder::new().spawn_scoped(scope, || {
            let result = producer();
            (result, storage::take_timings())
        })?;
        let opened = (|| -> Result<Session> {
            let timing = std::time::Instant::now();
            let mut session = Session::open(dir)?;
            storage::trace_timing("session_open", timing);
            let previous_length = session
                .state
                .conversations
                .get(conversation_id)
                .and_then(|c| c.last_transcript_bytes);
            if length.is_some() && length != previous_length {
                let timing = std::time::Instant::now();
                session.prepared = storage::PreparedFiles::prepare(dir)?;
                storage::trace_timing("prepare", timing);
            }
            Ok(session)
        })();
        // Explicitly join even if opening/preparing the session failed, so a
        // producer panic is converted into an error rather than escaping scope.
        let (turns, timings) = source
            .join()
            .map_err(|_| anyhow::anyhow!("transcript reader failed"))?;
        storage::extend_timings(timings);
        let turns = turns?;
        apply_turns(
            dir,
            &turns,
            config,
            Some(transcript_path),
            opened?,
            Some((conversation_id, length)),
        )
    })
}
fn apply_turns(
    dir: &Path,
    turns: &[TurnInput],
    config: &Config,
    transcript_path: Option<&Path>,
    mut session: Session,
    source_hint: Option<(&str, Option<u64>)>,
) -> Result<SyncReport> {
    let timing = std::time::Instant::now();
    let mut report = SyncReport::default();
    for t in turns {
        let c = session
            .state
            .conversations
            .entry(t.conversation_id.clone())
            .or_default();
        if let Some(path) = transcript_path {
            let p = path.to_string_lossy().into_owned();
            if c.transcript_path != p {
                c.transcript_path = p;
                session.dirty = true;
            }
        }
        if c.parent_conversation_id != t.parent_conversation_id {
            c.parent_conversation_id = t.parent_conversation_id.clone();
            session.dirty = true;
        }
        if c.processed_user_steps.contains(&t.user_step) {
            report.skipped += 1;
            continue;
        }
        if t.answer_markdown.trim().is_empty() {
            continue;
        }
        let candidates = if t.quotes.is_empty() {
            vec![]
        } else {
            session.candidates()?
        };
        let latest = candidates.first().map(|c| c.node_id.clone());
        let mut matches: Vec<_> = t
            .quotes
            .iter()
            .map(|q| match_quote(q, &candidates, config.match_threshold))
            .collect();
        for m in &mut matches {
            if !m.matched {
                m.source_node_id = latest.clone();
                report
                    .warnings
                    .push("quote fallback to latest available node".into());
            }
        }
        let mut seen = HashSet::new();
        let parents: Vec<_> = matches
            .iter()
            .filter_map(|m| m.source_node_id.clone())
            .filter(|id| seen.insert(id.clone()))
            .collect();
        let mount = tree::mount_parent(&parents, &config.multi_quote_policy);
        let all: Vec<&str> = session
            .state
            .nodes
            .keys()
            .chain(session.files.keys())
            .chain(session.disk_ids.iter())
            .map(String::as_str)
            .collect();
        let id = tree::next_child_id(&mount, all)?;
        let confidence = if matches.is_empty() {
            1.0
        } else {
            matches.iter().map(|m| m.confidence).fold(1.0, f32::min)
        };
        let node = NodeMeta {
            node_id: id.clone(),
            mount_parent: mount.clone(),
            parent_ids: parents.clone(),
            conversation_id: t.conversation_id.clone(),
            parent_conversation_id: t.parent_conversation_id.clone(),
            user_step: t.user_step,
            assistant_step: t.assistant_step,
            question_summary: t.question_clean.chars().take(60).collect(),
            created_at: t.created_at.clone(),
            match_confidence: confidence,
            fallback: matches.iter().any(|m| !m.matched),
            ..Default::default()
        };
        let media = if config.copy_media {
            copy_media(dir, &t.media, &mut report.warnings)?
        } else {
            vec![]
        };
        let doc = storage::render_node(t, &node, &matches, &session.files, &media);
        // Parent files are patched in place; user additions and formatting remain intact.
        for parent in &parents {
            let m = matches
                .iter()
                .find(|m| m.source_node_id.as_ref() == Some(parent))
                .unwrap();
            let p = session
                .state
                .nodes
                .get_mut(parent)
                .context("matched node missing from state")?;
            if !p.injected_links.iter().any(|l| l.target_node_id == id) {
                let text = session
                    .docs
                    .get_mut(parent)
                    .context("matched node file missing")?;
                *text = inject_link(
                    text,
                    m,
                    &id,
                    &id,
                    &node.question_summary,
                    &config.display_anchor_layout,
                );
                p.injected_links.push(InjectedLink {
                    target_node_id: id.clone(),
                    block_kind: m.block_kind,
                    confidence: m.confidence,
                });
            }
        }
        let mut adjacent = parents.clone();
        if !mount.is_empty() && !adjacent.contains(&mount) {
            adjacent.push(mount.clone());
        }
        for parent in adjacent {
            if let Some(p) = session.state.nodes.get_mut(&parent) {
                if !p.children.contains(&id) {
                    p.children.push(id.clone());
                }
                if let Some(text) = session.docs.get_mut(&parent) {
                    *text = storage::update_children(text, &p.children);
                }
            }
        }
        session
            .files
            .insert(id.clone(), dir.join(format!("{id}.md")));
        session.docs.insert(id.clone(), doc);
        session.state.filenames.insert(id.clone(), id.clone());
        session.state.node_order.push(id.clone());
        session.state.nodes.insert(id, node);
        session
            .state
            .conversations
            .get_mut(&t.conversation_id)
            .unwrap()
            .processed_user_steps
            .push(t.user_step);
        session.dirty = true;
        report.added += 1;
    }
    report.nodes = session.state.nodes.len();
    if report.added > 0 {
        if let Some((cid, length)) = source_hint {
            if let Some(c) = session.state.conversations.get_mut(cid) {
                c.last_transcript_bytes = length;
            }
        }
    }
    storage::trace_timing("turns", timing);
    session.save(vec![], false)?;
    for message in &report.warnings {
        storage::log(&dir.join(".branchlearn"), &format!("warning: {message}"));
    }
    Ok(report)
}
pub fn import_transcript(
    path: &Path,
    out: &Path,
    config: &Config,
    conversation_id: Option<&str>,
) -> Result<SyncReport> {
    let preferred = transcript::preferred_transcript(path);
    let cid = conversation_id
        .map(str::to_owned)
        .unwrap_or_else(|| transcript::infer_conversation_id(&preferred));
    let turns = transcript::parse_transcript(&preferred, &cid, &config.answer_capture_mode)?;
    let report = sync_turns(out, &turns, config, Some(&preferred))?;
    // Keep routing metadata even when no visible turn exists yet.
    let mut s = Session::open(out)?;
    let c = s.state.conversations.entry(cid).or_default();
    let p = preferred.to_string_lossy().into_owned();
    if c.transcript_path != p {
        c.transcript_path = p;
        s.dirty = true;
    }
    s.save(vec![], false)?;
    Ok(report)
}
pub fn sync_session(dir: &Path, config: &Config) -> Result<SyncReport> {
    let sources = {
        let s = Session::open(dir)?;
        s.state.conversations.clone()
    };
    let mut result = SyncReport::default();
    for (cid, c) in sources {
        if c.transcript_path.is_empty() {
            continue;
        }
        let mut turns = transcript::parse_transcript(
            Path::new(&c.transcript_path),
            &cid,
            &config.answer_capture_mode,
        )?;
        for t in &mut turns {
            t.parent_conversation_id = c.parent_conversation_id.clone();
        }
        let r = sync_turns(
            dir,
            &turns,
            config,
            Some(&transcript::preferred_transcript(Path::new(
                &c.transcript_path,
            ))),
        )?;
        result.added += r.added;
        result.skipped += r.skipped;
        result.nodes = r.nodes;
        result.warnings.extend(r.warnings);
    }
    Ok(result)
}
pub fn rebuild_index(dir: &Path) -> Result<()> {
    let mut s = Session::open(dir)?;
    s.save(vec![], true)
}
pub fn rename_node(dir: &Path, node_id: &str, title: &str) -> Result<PathBuf> {
    tree::validate_title(title)?;
    if tree::parse_id(node_id).is_none() {
        bail!("invalid node ID");
    }
    let mut s = Session::open(dir)?;
    s.load_docs()?;
    let old = s.files.get(node_id).context("node file not found")?.clone();
    let new_stem = if title.is_empty() {
        node_id.into()
    } else {
        format!("{node_id} {title}")
    };
    let new = dir.join(format!("{new_stem}.md"));
    if old == new {
        s.save(vec![], true)?;
        return Ok(new);
    }
    let destination_exists = new.exists();
    // Filesystem identity, rather than the compilation OS, determines whether
    // the destination is another spelling of this entry (APFS, NTFS, etc.).
    let mut destination_alias = false;
    if destination_exists && same_file::is_same_file(&old, &new)? {
        let mut distinct_entry = false;
        for entry in fs::read_dir(dir)? {
            if entry?.file_name() == new.file_name().unwrap() {
                distinct_entry = true;
                break;
            }
        }
        // A separately listed hard link/symlink is still an occupied destination.
        destination_alias = !distinct_entry;
    }
    if destination_exists && !destination_alias {
        bail!("destination already exists");
    }
    let old_stem = storage::stem(&old);
    for doc in s.docs.values_mut() {
        *doc = storage::rewrite_links(doc, &old_stem, &new_stem)?;
    }
    s.files.insert(node_id.into(), new.clone());
    s.state.filenames.insert(node_id.into(), new_stem);
    s.dirty = true;
    if destination_alias {
        s.forced_docs.insert(node_id.into());
        s.case_renames.push(storage::plan_case_rename(
            dir,
            &old.file_name().unwrap().to_string_lossy(),
            &new.file_name().unwrap().to_string_lossy(),
        )?);
    }
    s.save(
        if destination_alias {
            vec![]
        } else {
            vec![old.file_name().unwrap().to_string_lossy().into_owned()]
        },
        true,
    )?;
    Ok(new)
}
