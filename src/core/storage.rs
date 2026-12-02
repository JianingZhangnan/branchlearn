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
            match f.try_lock_exclusive() {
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
    let mut temp = tempfile::Builder::new()
        .prefix(".tmp.")
        .tempfile_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    File::open(parent)?.sync_all()?;
    Ok(())
}
#[derive(Serialize, Deserialize)]
struct Journal {
    writes: BTreeMap<String, String>,
    removes: Vec<String>,
}
fn relative_target(dir: &Path, name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    if p.is_absolute() || p.components().any(|c| !matches!(c, Component::Normal(_))) {
        bail!("invalid transaction path");
    }
    Ok(dir.join(p))
}
type Staged = Vec<(PathBuf, tempfile::NamedTempFile)>;
fn stage_writes(dir: &Path, writes: &BTreeMap<String, String>) -> Result<Staged> {
    let mut staged = Vec::new();
    for (name, text) in writes {
        let target = relative_target(dir, name)?;
        let parent = target.parent().context("transaction target parent")?;
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::Builder::new()
            .prefix(".tmp.")
            .tempfile_in(parent)?;
        temp.write_all(text.as_bytes())?;
        staged.push((target, temp));
    }
    Ok(staged)
}
fn flush_staged(staged: &Staged) -> Result<()> {
    // At most four threads even during a large offline import.
    let chunk = staged.len().div_ceil(4).max(1);
    thread::scope(|scope| -> Result<()> {
        let handles: Vec<_> = staged
            .chunks(chunk)
            .map(|batch| {
                scope.spawn(move || -> std::io::Result<()> {
                    for (_, temp) in batch {
                        temp.as_file().sync_all()?;
                    }
                    Ok(())
                })
            })
            .collect();
        for handle in handles {
            handle
                .join()
                .map_err(|_| anyhow::anyhow!("file flush worker failed"))??;
        }
        Ok(())
    })
}
fn publish_staged(dir: &Path, mut staged: Staged, j: &Journal) -> Result<()> {
    // Publish the cursor/topology last; viewers use it as the commit boundary.
    staged.sort_by_key(|(p, _)| p.ends_with(".branchlearn/state.json"));
    for (target, temp) in staged {
        temp.persist(&target).map_err(|e| e.error)?;
    }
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
    let staged = stage_writes(dir, &j.writes)?;
    flush_staged(&staged)?;
    publish_staged(dir, staged, &j)
}
pub fn commit(dir: &Path, writes: BTreeMap<String, String>, removes: Vec<String>) -> Result<()> {
    let timing = Instant::now();
    for name in writes.keys().chain(removes.iter()) {
        relative_target(dir, name)?;
    }
    let j = Journal { writes, removes };
    let mut staged = stage_writes(dir, &j.writes)?;
    let journal_path = dir.join(".branchlearn/transaction.json");
    fs::create_dir_all(journal_path.parent().unwrap())?;
    let mut journal = tempfile::Builder::new()
        .prefix(".tmp.")
        .tempfile_in(journal_path.parent().unwrap())?;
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
    journal.persist(&journal_path).map_err(|e| e.error)?;
    #[cfg(unix)]
    File::open(journal_path.parent().unwrap())?.sync_all()?;
    let result = publish_staged(dir, staged, &j);
    trace_timing("publish", timing);
    result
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
pub fn flush_timing() {
    if std::env::var_os("BRANCHLEARN_TRACE_TIMING").is_some() {
        let values = TIMINGS.with(|v| std::mem::take(&mut *v.borrow_mut()));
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
