use super::{
    blocks::{code_ranges, math_ranges, verify_math_integrity},
    injector::safe_summary,
    models::{NodeMeta, QuoteMatch, State, TurnInput},
    tree,
};
use crate::Result;
use anyhow::{bail, Context};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Component, Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

pub struct FileLock {
    _file: File,
}
impl FileLock {
    pub fn acquire(path: &Path) -> Result<Self> {
        Self::acquire_mode(path, false)
    }
    pub fn acquire_shared(path: &Path) -> Result<Self> {
        Self::acquire_mode(path, true)
    }
    fn acquire_mode(path: &Path, shared: bool) -> Result<Self> {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p)?;
        }
        let f = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        let start = Instant::now();
        loop {
            match if shared {
                FileExt::try_lock_shared(&f)
            } else {
                f.try_lock_exclusive()
            } {
                Ok(()) => return Ok(Self { _file: f }),
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock
                        || e.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {}
                Err(e) => return Err(e.into()),
            }
            if start.elapsed() >= Duration::from_secs(2) {
                bail!("lock timeout");
            }
            thread::sleep(Duration::from_millis(25));
        }
    }
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("atomic target has no parent")?;
    fs::create_dir_all(parent)?;
    // Use a physical parent for both sides of publication. On Windows this
    // also supplies the extended-length spelling needed by MoveFileEx.
    let parent = parent
        .canonicalize()
        .context("resolve atomic write parent")?;
    let destination = parent.join(path.file_name().context("atomic target filename")?);
    let mut temp = tempfile::Builder::new()
        .prefix(".tmp.")
        .tempfile_in(&parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(&destination)
        .map_err(|e| e.error)
        .context("publish atomic write")?;
    #[cfg(unix)]
    File::open(&parent)?.sync_all()?;
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct Journal {
    writes: BTreeMap<String, String>,
    removes: Vec<String>,
    #[serde(default)]
    renames: Vec<CaseRename>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseRename {
    pub from: String,
    pub to: String,
    pub via: String,
    pub original_sha256: String,
}
pub fn plan_case_rename(dir: &Path, from: &str, to: &str) -> Result<CaseRename> {
    let original = fs::read(relative_target(dir, from)?)?;
    let temp = tempfile::Builder::new()
        .prefix(".branchlearn-rename-")
        .tempfile_in(dir)?;
    let via = temp
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    temp.close()?;
    sync_directory(dir)?;
    Ok(CaseRename {
        from: from.into(),
        to: to.into(),
        via,
        original_sha256: format!("{:x}", Sha256::digest(original)),
    })
}
fn relative_target(dir: &Path, name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        bail!("invalid transaction path");
    }
    Ok(dir.join(p))
}
fn validate_journal(dir: &Path, j: &Journal) -> Result<()> {
    for name in j.writes.keys().chain(j.removes.iter()) {
        relative_target(dir, name)?;
    }
    let mut used = std::collections::HashSet::new();
    for r in &j.renames {
        for name in [&r.from, &r.to, &r.via] {
            relative_target(dir, name)?;
            if Path::new(name).components().count() != 1 || !used.insert(name) {
                bail!("invalid rename transaction paths");
            }
            if j.removes.contains(name) {
                bail!("rename alias must not be removed");
            }
        }
        if !r.via.starts_with(".branchlearn-rename-")
            || !j.writes.contains_key(&r.to)
            || r.original_sha256.len() != 64
            || !r.original_sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            bail!("invalid rename transaction");
        }
    }
    Ok(())
}
fn exact_entry(dir: &Path, name: &str) -> Result<bool> {
    for entry in fs::read_dir(dir)? {
        if entry?.file_name() == name {
            return Ok(true);
        }
    }
    Ok(false)
}
fn verify_rename_content(path: &Path, r: &CaseRename, j: &Journal) -> Result<()> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        bail!("rename recovery found an unexpected file type");
    }
    let hash = format!("{:x}", Sha256::digest(fs::read(path)?));
    let target_hash = format!("{:x}", Sha256::digest(j.writes[&r.to].as_bytes()));
    if hash != r.original_sha256 && hash != target_hash {
        bail!("rename recovery found modified content; preserved file and journal");
    }
    Ok(())
}
fn sync_directory(dir: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}
fn apply_case_renames(dir: &Path, j: &Journal) -> Result<()> {
    for r in &j.renames {
        let from = relative_target(dir, &r.from)?;
        let to = relative_target(dir, &r.to)?;
        let via = relative_target(dir, &r.via)?;
        let source_present = exact_entry(dir, &r.from)?;
        let target_present = exact_entry(dir, &r.to)?;
        let via_present = exact_entry(dir, &r.via)?;
        if (source_present && target_present) || (via_present && (source_present || target_present))
        {
            bail!("rename recovery found conflicting directory entries");
        }
        if target_present {
            verify_rename_content(&to, r, j)?;
            continue;
        }
        if via_present {
            verify_rename_content(&via, r, j)?;
        } else if source_present {
            verify_rename_content(&from, r, j)?;
            fs::rename(&from, &via)?;
            sync_directory(dir)?;
        } else {
            // All entries missing can be restored from the durable journal payload.
            if from.exists() || to.exists() || via.exists() {
                bail!("rename recovery found a different filename spelling");
            }
            continue;
        }
        // The old entry has actually left the namespace, so this creates the
        // requested spelling even on APFS where overwrite preserves target case.
        if to.exists() {
            bail!("rename destination became occupied");
        }
        fs::rename(&via, &to)?;
        sync_directory(dir)?;
        if !exact_entry(dir, &r.to)? {
            bail!("filesystem did not publish the requested filename");
        }
    }
    Ok(())
}
fn verify_case_targets(dir: &Path, j: &Journal) -> Result<()> {
    for r in &j.renames {
        if !exact_entry(dir, &r.to)? {
            bail!("rename transaction has not published requested spelling");
        }
    }
    Ok(())
}
type Staged = Vec<(PathBuf, tempfile::NamedTempFile)>;
/// Empty same-directory files may be prepared while a transcript is being read.
/// They carry no transaction data until staging and follow the same flush barrier.
#[derive(Default)]
pub(crate) struct PreparedFiles {
    root: Vec<tempfile::NamedTempFile>,
    metadata: Vec<tempfile::NamedTempFile>,
}
impl PreparedFiles {
    pub(crate) fn prepare(dir: &Path) -> Result<Self> {
        let mut files = Self::default();
        for _ in 0..2 {
            files.root.push(new_temp(dir)?);
            files.metadata.push(new_temp(&dir.join(".branchlearn"))?);
        }
        Ok(files)
    }
    fn take(&mut self, dir: &Path, parent: &Path) -> Result<tempfile::NamedTempFile> {
        let prepared = if parent == dir {
            self.root.pop()
        } else if parent == dir.join(".branchlearn") {
            self.metadata.pop()
        } else {
            None
        };
        match prepared {
            Some(file) => Ok(file),
            None => new_temp(parent),
        }
    }
}
fn new_temp(parent: &Path) -> Result<tempfile::NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".tmp.");
    // Normal attributes are flushed together with the contents, avoiding a
    // post-flush TEMPORARY -> NORMAL attribute mutation during publication.
    #[cfg(windows)]
    let temp = builder.make_in(parent, |path| {
        OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(path)
    })?;
    #[cfg(not(windows))]
    let temp = builder.tempfile_in(parent)?;
    Ok(temp)
}
fn persist_transaction_temp(temp: tempfile::NamedTempFile, target: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        // Only files from new_temp enter a transaction. They already have normal
        // attributes: std::fs::rename uses the same replacing MoveFileExW as
        // tempfile::persist, without its redundant SetFileAttributesW call.
        let (_file, mut path) = temp.into_parts();
        fs::rename(&path, target)?;
        path.disable_cleanup(true);
    }
    #[cfg(not(windows))]
    temp.persist(target).map_err(|e| e.error)?;
    Ok(())
}
fn stage_writes(dir: &Path, writes: &BTreeMap<String, String>) -> Result<Staged> {
    stage_prepared(dir, writes, &mut PreparedFiles::default())
}
fn stage_prepared(
    dir: &Path,
    writes: &BTreeMap<String, String>,
    prepared: &mut PreparedFiles,
) -> Result<Staged> {
    let mut staged = Vec::new();
    let mut parents = std::collections::HashSet::new();
    // Lock acquisition/recovery or the public commit entry establishes both.
    parents.insert(dir.to_path_buf());
    parents.insert(dir.join(".branchlearn"));
    for (name, text) in writes {
        let target = relative_target(dir, name)?;
        let parent = target.parent().context("transaction target parent")?;
        if parents.insert(parent.to_path_buf()) {
            fs::create_dir_all(parent)?;
        }
        let mut temp = prepared.take(dir, parent)?;
        temp.write_all(text.as_bytes())?;
        staged.push((target, temp));
    }
    Ok(staged)
}
fn flush_staged(staged: &Staged) -> Result<()> {
    // Four flush lanes, including the calling thread. Every file still gets its
    // own sync_all; all lanes finish before the journal can be published.
    let lanes = staged.len().clamp(1, 4);
    let profiling = std::env::var_os("BRANCHLEARN_TRACE_TIMING").is_some();
    let start = profiling.then(Instant::now);
    thread::scope(|scope| -> Result<()> {
        let flush_lane = |lane| -> std::io::Result<Vec<(String, f64)>> {
            let mut metrics = Vec::new();
            for (path, temp) in staged.iter().skip(lane).step_by(lanes) {
                let timing = profiling.then(Instant::now);
                temp.as_file().sync_all()?;
                if let Some(timing) = timing {
                    let kind = if path.ends_with(".branchlearn/state.json") {
                        "state"
                    } else if path.ends_with(".branchlearn/transaction.json") {
                        "journal"
                    } else if path.ends_with("_index.md") {
                        "index"
                    } else {
                        "node"
                    };
                    metrics.push((
                        format!("fsync_{lane}_{kind}"),
                        timing.elapsed().as_secs_f64() * 1000.0,
                    ));
                    metrics.push((
                        format!("fsync_start_{lane}_{kind}"),
                        timing.duration_since(start.unwrap()).as_secs_f64() * 1000.0,
                    ));
                }
            }
            Ok(metrics)
        };
        let mut handles = Vec::new();
        for lane in 1..lanes {
            handles.push(thread::Builder::new().spawn_scoped(scope, move || flush_lane(lane))?);
        }
        if let Some(start) = start {
            trace_timing("flush_spawn", start);
        }
        let caller_result = flush_lane(0);
        for handle in handles {
            let metrics = handle
                .join()
                .map_err(|_| anyhow::anyhow!("file flush worker failed"))??;
            if profiling {
                extend_timings(metrics);
            }
        }
        let metrics = caller_result?;
        if profiling {
            extend_timings(metrics);
        }
        Ok(())
    })
}
fn publish_staged(dir: &Path, mut staged: Staged, j: &Journal) -> Result<()> {
    apply_case_renames(dir, j)?;
    // Publish the cursor/topology last; viewers use it as the commit boundary.
    staged.sort_by_key(|(p, _)| p.ends_with(".branchlearn/state.json"));
    for (target, temp) in staged {
        if target.ends_with(".branchlearn/state.json") {
            verify_case_targets(dir, j)?;
        }
        persist_transaction_temp(temp, &target)?;
    }
    verify_case_targets(dir, j)?;
    #[cfg(unix)]
    for folder in [dir.to_path_buf(), dir.join(".branchlearn")] {
        File::open(folder)?.sync_all()?;
    }
    for name in &j.removes {
        let p = relative_target(dir, name)?;
        if p.exists() {
            fs::remove_file(p)?;
        }
    }
    fs::remove_file(dir.join(".branchlearn/transaction.json"))?;
    #[cfg(unix)]
    File::open(dir.join(".branchlearn"))?.sync_all()?;
    Ok(())
}
/// All callers hold the session lock. Replay makes a crash between file replacements idempotent.
pub fn recover_transaction(dir: &Path) -> Result<()> {
    let path = dir.join(".branchlearn/transaction.json");
    if !path.exists() {
        return Ok(());
    }
    let j: Journal = serde_json::from_slice(&fs::read(&path)?)?;
    validate_journal(dir, &j)?;
    let staged = stage_writes(dir, &j.writes)?;
    flush_staged(&staged)?;
    publish_staged(dir, staged, &j)?;
    record_diagnostic_commit(&j);
    Ok(())
}
pub fn commit(dir: &Path, writes: BTreeMap<String, String>, removes: Vec<String>) -> Result<()> {
    commit_with_renames(dir, writes, removes, vec![])
}
pub fn commit_with_renames(
    dir: &Path,
    writes: BTreeMap<String, String>,
    removes: Vec<String>,
    renames: Vec<CaseRename>,
) -> Result<()> {
    // Direct storage callers need the directories; Session callers already hold
    // the lock inside .branchlearn and can use commit_prepared without rechecks.
    fs::create_dir_all(dir.join(".branchlearn"))?;
    commit_prepared(dir, writes, removes, renames, PreparedFiles::default())
}
pub(crate) fn commit_prepared(
    dir: &Path,
    writes: BTreeMap<String, String>,
    removes: Vec<String>,
    renames: Vec<CaseRename>,
    mut prepared: PreparedFiles,
) -> Result<()> {
    let timing = Instant::now();
    let j = Journal {
        writes,
        removes,
        renames,
    };
    validate_journal(dir, &j)?;
    let mut staged = stage_prepared(dir, &j.writes, &mut prepared)?;
    let journal_path = dir.join(".branchlearn/transaction.json");
    let mut journal = prepared.take(dir, journal_path.parent().unwrap())?;
    journal.write_all(&serde_json::to_vec(&j)?)?;
    staged.push((journal_path.clone(), journal));
    trace_timing("stage", timing);
    let timing = Instant::now();
    // Flush journal and payload together, then publish the journal before any target.
    // A crash before journal publication leaves existing notes and state untouched.
    flush_staged(&staged)?;
    trace_timing("flush", timing);
    let timing = Instant::now();
    let (_, journal) = staged.pop().unwrap();
    persist_transaction_temp(journal, &journal_path)?;
    #[cfg(unix)]
    File::open(journal_path.parent().unwrap())?.sync_all()?;
    let result = publish_staged(dir, staged, &j);
    trace_timing("publish", timing);
    if result.is_ok() {
        record_diagnostic_commit(&j);
    }
    result
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCommit {
    pub commit_id: String,
    pub state_version: String,
    pub node_versions: BTreeMap<String, String>,
    pub completed_epoch_ms: f64,
    pub process_id: u32,
}
thread_local! {static DIAGNOSTIC_COMMIT:std::cell::RefCell<Option<DiagnosticCommit>>=const {std::cell::RefCell::new(None)};}
fn record_diagnostic_commit(j: &Journal) {
    if std::env::var_os("BRANCHLEARN_DIAGNOSTICS").as_deref() != Some(std::ffi::OsStr::new("1")) {
        return;
    }
    // Capture completion after every durable publication/cleanup step. Hashing
    // and optional reporting happen after durable completion.
    let Ok(completed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        return;
    };
    let Some(state) = j.writes.get(".branchlearn/state.json") else {
        return;
    };
    let state_version = format!("{:x}", Sha256::digest(state.as_bytes()));
    let mut hash = Sha256::new();
    hash.update(state_version.as_bytes());
    hash.update(completed.as_nanos().to_le_bytes());
    hash.update(std::process::id().to_le_bytes());
    let node_versions = j
        .writes
        .values()
        .filter_map(|text| {
            tree::frontmatter_id(text)
                .map(|id| (id, format!("{:x}", Sha256::digest(text.as_bytes()))))
        })
        .collect();
    DIAGNOSTIC_COMMIT.with(|slot| {
        *slot.borrow_mut() = Some(DiagnosticCommit {
            commit_id: format!("{:x}", hash.finalize()),
            state_version,
            node_versions,
            completed_epoch_ms: completed.as_secs_f64() * 1000.0,
            process_id: std::process::id(),
        })
    });
}
pub fn take_diagnostic_commit() -> Option<DiagnosticCommit> {
    DIAGNOSTIC_COMMIT.with(|slot| slot.borrow_mut().take())
}
pub fn trace_timing(label: &str, start: Instant) {
    trace_duration(label, start.elapsed());
}
pub fn trace_duration(label: &str, duration: Duration) {
    if std::env::var_os("BRANCHLEARN_TRACE_TIMING").is_some() {
        TIMINGS.with(|v| {
            v.borrow_mut()
                .push((label.to_owned(), duration.as_secs_f64() * 1000.0))
        });
    }
}
thread_local! {static TIMINGS:std::cell::RefCell<Vec<(String,f64)>>=const {std::cell::RefCell::new(Vec::new())};}
pub(crate) fn take_timings() -> Vec<(String, f64)> {
    TIMINGS.with(|v| std::mem::take(&mut *v.borrow_mut()))
}
pub(crate) fn extend_timings(values: Vec<(String, f64)>) {
    TIMINGS.with(|v| v.borrow_mut().extend(values));
}
pub fn flush_timing() {
    if std::env::var_os("BRANCHLEARN_TRACE_TIMING").is_some() {
        let values = take_timings();
        if let Ok(json) = serde_json::to_string(&values) {
            log(&crate::config::app_home(), &format!("timing {json}"));
        }
    }
}
pub fn load_state(dir: &Path) -> Result<State> {
    let path = dir.join(".branchlearn/state.json");
    if !path.exists() {
        return Ok(State {
            topic_name: dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        });
    }
    let state: State = serde_json::from_slice(&fs::read(path)?)?;
    if state.schema_version != 1 {
        bail!("unsupported state schema");
    }
    Ok(state)
}
pub fn log(dir: &Path, message: &str) {
    let _ = (|| -> Result<()> {
        let p = dir.join("hook.log");
        fs::create_dir_all(dir)?;
        if fs::metadata(&p)
            .map(|m| m.len() > 1_048_576)
            .unwrap_or(false)
        {
            let backup = dir.join("hook.log.1");
            if backup.exists() {
                fs::remove_file(&backup)?;
            }
            fs::rename(&p, backup)?;
        }
        let mut f = OpenOptions::new().create(true).append(true).open(p)?;
        writeln!(f, "{} {message}", chrono::Utc::now().to_rfc3339())?;
        Ok(())
    })();
}
pub fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap()
}
pub fn render_node(
    t: &TurnInput,
    n: &NodeMeta,
    matches: &[QuoteMatch],
    files: &BTreeMap<String, PathBuf>,
    media: &[String],
) -> String {
    let parents: Vec<String> = n
        .parent_ids
        .iter()
        .filter_map(|id| files.get(id).map(|p| format!("[[{}]]", stem(p))))
        .collect();
    let mut doc=format!("---\nbranchlearn: true\nschema_version: 1\nnode_id: {}\nmount_parent: {}\nparent_ids: {}\nparents: {}\nchildren: []\nconversation_id: {}\nparent_conversation_id: {}\nuser_step: {}\nassistant_step: {}\nmodel: {}\ncreated_at: {}\nmatch_confidence: {}\n---\n\n> [!info] 节点导航\n> 归属：[[_index|总览]] ｜ 来源：{}\n\n## Question\n\n",
        json(&n.node_id),json(&n.mount_parent),json(&n.parent_ids),json(&parents),json(&t.conversation_id),json(&t.parent_conversation_id),t.user_step,t.assistant_step,json(&t.model),json(&t.created_at),n.match_confidence,parents.join(" · "));
    for (q, m) in t.quotes.iter().zip(matches) {
        let source = m
            .source_node_id
            .as_ref()
            .and_then(|id| files.get(id))
            .map(|p| format!("[[{}]]", stem(p)))
            .unwrap_or_else(|| "未定位引用".into());
        doc.push_str(&format!("> [!quote] 引用自 {source}\n"));
        for line in q.text.lines() {
            doc.push_str(&format!("> {line}\n"));
        }
        doc.push('\n');
    }
    for asset in media {
        doc.push_str(&format!("![[{asset}]]\n\n"));
    }
    doc.push_str(&t.question_clean);
    doc.push_str("\n\n## Answer\n\n");
    doc.push_str(&t.answer_markdown);
    doc
}
/// Replace only the managed children field inside the initial YAML header.
pub fn update_children(doc: &str, children: &[String]) -> String {
    if !doc.starts_with("---\n") && !doc.starts_with("---\r\n") {
        return doc.into();
    }
    let lines: Vec<&str> = doc.split_inclusive('\n').collect();
    let mut start = 0;
    let mut range = None;
    for (i, line) in lines.iter().enumerate().skip(1) {
        start += lines[i - 1].len();
        if line.trim() == "---" {
            break;
        }
        if line.starts_with("children:") {
            let mut end = start + line.len();
            let mut j = i + 1;
            while j < lines.len() && (lines[j].starts_with("  ") || lines[j].starts_with("- ")) {
                end += lines[j].len();
                j += 1;
            }
            range = Some(start..end);
            break;
        }
    }
    if let Some(r) = range {
        let nl = if doc.contains("\r\n") { "\r\n" } else { "\n" };
        format!(
            "{}children: {}{nl}{}",
            &doc[..r.start],
            json(&children),
            &doc[r.end..]
        )
    } else {
        doc.into()
    }
}
/// Retarget actual wikilinks, leaving math and code bytes unchanged.
pub fn rewrite_links(doc: &str, old: &str, new: &str) -> Result<String> {
    if old == new {
        return Ok(doc.into());
    }
    let mut protected = math_ranges(doc);
    protected.extend(code_ranges(doc));
    let re = regex::Regex::new(r"\[\[([^\]|#]+)([^\]]*)\]\]").unwrap();
    let mut out = String::new();
    let mut pos = 0;
    for c in re.captures_iter(doc) {
        let m = c.get(0).unwrap();
        if &c[1] != old
            || protected
                .iter()
                .any(|r| r.start < m.end() && m.start() < r.end)
        {
            continue;
        }
        out.push_str(&doc[pos..m.start()]);
        out.push_str(&format!("[[{new}{}]]", &c[2]));
        pos = m.end();
    }
    out.push_str(&doc[pos..]);
    if !verify_math_integrity(doc, &out) {
        bail!("link rewrite changed math");
    }
    Ok(out)
}
pub fn render_index(state: &State, files: &BTreeMap<String, PathBuf>) -> String {
    let mut nodes: Vec<_> = state
        .nodes
        .values()
        .filter(|n| files.contains_key(&n.node_id))
        .collect();
    nodes.sort_by_key(|n| tree::parse_id(&n.node_id));
    let mut out = format!("# {}\n\n", safe_summary(&state.topic_name));
    for n in &nodes {
        let merges = if n.parent_ids.len() > 1 {
            format!(
                " *(联合引用: {})*",
                n.parent_ids
                    .iter()
                    .filter_map(|id| files.get(id).map(|p| format!("[[{}]]", stem(p))))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        } else {
            String::new()
        };
        out.push_str(&format!(
            "{}- [[{}]]{} — *{}*\n",
            "  ".repeat(tree::depth(&n.node_id).saturating_sub(1)),
            stem(&files[&n.node_id]),
            merges,
            safe_summary(&n.question_summary)
        ));
    }
    out.push_str("\n```mermaid\nflowchart TD\n");
    for n in &nodes {
        let label = stem(&files[&n.node_id])
            .replace('&', "&amp;")
            .replace('#', "&#35;")
            .replace('"', "&quot;")
            .replace('[', "&#91;")
            .replace(']', "&#93;")
            .replace(['\r', '\n'], " ");
        out.push_str(&format!(
            "  n{}[\"{}\"]\n",
            n.node_id.replace('.', "_"),
            label
        ));
    }
    for n in &nodes {
        if !n.mount_parent.is_empty() && files.contains_key(&n.mount_parent) {
            out.push_str(&format!(
                "  n{} --> n{}\n",
                n.mount_parent.replace('.', "_"),
                n.node_id.replace('.', "_")
            ));
        }
        for p in &n.parent_ids {
            if p != &n.mount_parent && files.contains_key(p) {
                out.push_str(&format!(
                    "  n{} -.-> n{}\n",
                    p.replace('.', "_"),
                    n.node_id.replace('.', "_")
                ));
            }
        }
    }
    out.push_str("```\n");
    out
}
