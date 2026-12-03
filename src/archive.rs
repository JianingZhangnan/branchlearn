//! Copy-and-repoint migration. Original archives, transcripts and unrelated files
//! are never deleted. Plans pin configuration and every selected source byte.
use crate::{
    config,
    core::{
        storage::{self, FileLock},
        tree,
    },
    Result,
};
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlannedFile {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MigrationSession {
    pub source: PathBuf,
    pub destination: PathBuf,
    pub project_key: String,
    pub project_identity: String,
    pub conversations: Vec<String>,
    pub files: Vec<PlannedFile>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct MigrationPlan {
    pub format: u32,
    pub plan_id: String,
    pub config_path: PathBuf,
    pub config_sha256: String,
    pub archive_root: PathBuf,
    pub sessions: Vec<MigrationSession>,
}
fn regular(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        bail!("migration requires a regular file");
    }
    Ok(())
}
fn path_at(root: &Path, name: &str) -> Result<PathBuf> {
    let p = Path::new(name);
    if p.as_os_str().is_empty()
        || p.is_absolute()
        || p.components().any(|c| !matches!(c, Component::Normal(_)))
    {
        bail!("invalid migration relative path");
    }
    let target = root.join(p);
    for ancestor in target.ancestors().take_while(|p| *p != root) {
        if ancestor.exists() && fs::symlink_metadata(ancestor)?.file_type().is_symlink() {
            bail!("migration does not follow symbolic links");
        }
    }
    if target.exists() && !config::path_under(&target, root) {
        bail!("migration file escapes source");
    }
    Ok(target)
}
fn inventory(source: &Path) -> Result<Vec<PlannedFile>> {
    if !fs::metadata(source)?.is_dir() {
        bail!("migration source is not a directory");
    }
    if source.join(".branchlearn/transaction.json").exists() {
        bail!("recover pending source transaction before planning migration");
    }
    regular(&source.join(".branchlearn/state.json"))?;
    let state = storage::load_state(source)?;
    let mut names = BTreeSet::from([".branchlearn/state.json".to_string()]);
    for id in state.nodes.keys() {
        let path = tree::resolve_node_file(source, id).context("managed node is missing")?;
        regular(&path)?;
        let text = fs::read_to_string(&path)?;
        if tree::frontmatter_id(&text).as_ref() != Some(id) {
            bail!("node file identity mismatch");
        }
        names.insert(
            path.file_name()
                .context("node filename")?
                .to_string_lossy()
                .into_owned(),
        );
        // Only locally referenced media inside the managed assets directory.
        let mut rest = text.as_str();
        while let Some(pos) = rest.find("![[assets/") {
            rest = &rest[pos + 3..];
            let end = rest.find("]]").context("unterminated asset link")?;
            let name = rest[..end].split(['|', '#']).next().unwrap();
            if Path::new(name).components().count() != 2 {
                bail!("invalid asset reference");
            }
            regular(&path_at(source, name)?)?;
            names.insert(name.into());
            rest = &rest[end + 2..];
        }
    }
    if source.join("_index.md").exists() {
        names.insert("_index.md".into());
    }
    names
        .into_iter()
        .map(|path| {
            let p = path_at(source, &path)?;
            regular(&p)?;
            let bytes = fs::read(p)?;
            Ok(PlannedFile {
                path,
                sha256: hash(&bytes),
                bytes: bytes.len() as u64,
            })
        })
        .collect()
}
fn plan_identity(plan: &MigrationPlan) -> Result<String> {
    Ok(hash(&serde_json::to_vec(&(
        plan.format,
        &plan.config_path,
        &plan.config_sha256,
        &plan.archive_root,
        &plan.sessions,
    ))?))
}
pub fn plan(config_path: &Path, root: Option<&Path>) -> Result<MigrationPlan> {
    let config_path = config::lexical_path(config_path);
    let bytes =
        fs::read(&config_path).context("persist configuration before creating migration plan")?;
    let c = config::decode_config(&bytes)?;
    c.validate()?;
    let archive_root = root
        .map(config::lexical_path)
        .unwrap_or_else(|| c.archive_root_path());
    let mut desired = c.clone();
    desired.archive_root = archive_root.to_string_lossy().into_owned();
    desired.validate()?;
    let mut sources: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for (cid, value) in &c.conversation_bindings {
        let source = c.legacy_target(value);
        if desired.central_target(&source.to_string_lossy()).is_ok() {
            continue;
        }
        if !source.is_dir() {
            bail!("legacy bound archive is missing; preserve binding for manual recovery");
        }
        sources
            .entry(source.canonicalize()?)
            .or_default()
            .push(cid.clone());
    }
    let mut sessions = Vec::new();
    for (source, conversations) in sources {
        if config::path_under(&archive_root, &source) || config::path_under(&source, &archive_root)
        {
            bail!("archive root and legacy source must not overlap");
        }
        let key = hash(source.to_string_lossy().as_bytes());
        // Old state has no AGY project ID. Record the canonical legacy parent
        // identity explicitly instead of inventing native project metadata.
        let project = source.parent().context("legacy archive parent")?;
        let project_identity = format!("legacy-source-parent:{}", project.display());
        let project_hash = hash(project_identity.as_bytes());
        let label: String = project
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
            .take(32)
            .collect();
        let project_key = format!(
            "legacy-{}-{}",
            if label.is_empty() { "project" } else { &label },
            &project_hash[..16]
        );
        let destination = archive_root
            .join("projects")
            .join(&project_key)
            .join(format!("session-{key}"));
        let files = inventory(&source)?;
        sessions.push(MigrationSession {
            source,
            destination,
            project_key,
            project_identity,
            conversations,
            files,
        });
    }
    let mut plan = MigrationPlan {
        format: 1,
        plan_id: String::new(),
        config_path,
        config_sha256: hash(&bytes),
        archive_root,
        sessions,
    };
    plan.plan_id = plan_identity(&plan)?;
    Ok(plan)
}
fn verify_files(root: &Path, files: &[PlannedFile]) -> Result<()> {
    for file in files {
        let p = path_at(root, &file.path)?;
        regular(&p)?;
        let bytes = fs::read(p)?;
        if bytes.len() as u64 != file.bytes || hash(&bytes) != file.sha256 {
            bail!("migration hash mismatch; source/config retained");
        }
    }
    Ok(())
}
fn copy_files(source: &Path, target: &Path, files: &[PlannedFile]) -> Result<()> {
    for file in files {
        let bytes = fs::read(path_at(source, &file.path)?)?;
        if hash(&bytes) != file.sha256 || bytes.len() as u64 != file.bytes {
            bail!("source changed during migration");
        }
        let dest = path_at(target, &file.path)?;
        if dest.exists() {
            if fs::read(&dest)? != bytes {
                bail!("backup/destination collision");
            }
        } else {
            storage::atomic_write(&dest, &bytes)?;
        }
    }
    verify_files(target, files)
}
fn sync_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    fs::File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
pub fn apply(
    plan: &MigrationPlan,
    backup_dir: &Path,
    expected_config: &Path,
) -> Result<serde_json::Value> {
    if plan.format != 1
        || plan.plan_id != plan_identity(plan)?
        || plan.config_path != config::lexical_path(expected_config)
    {
        bail!("invalid migration plan/configuration identity");
    }
    let _config_lock = FileLock::acquire(&plan.config_path.with_extension("lock"))?;
    let original = fs::read(&plan.config_path)?;
    if hash(&original) != plan.config_sha256 {
        bail!("configuration changed since migration plan");
    }
    let c = config::decode_config(&original)?;
    // Rebuild from trusted current configuration, not caller-authored file lists.
    let actual = self::plan(&plan.config_path, Some(&plan.archive_root))?;
    if plan.plan_id != actual.plan_id {
        bail!("source/configuration changed since migration plan");
    }
    let backup = config::lexical_path(backup_dir).join(&plan.plan_id);
    if config::path_under(&backup, &plan.archive_root)
        || plan.sessions.iter().any(|s| {
            config::path_under(&backup, &s.source) || config::path_under(&s.source, &backup)
        })
    {
        bail!("backup must be outside source and central archive directories");
    }
    fs::create_dir_all(&backup)?;
    let mut locks = Vec::new();
    for s in &plan.sessions {
        locks.push(FileLock::acquire(&s.source.join(".branchlearn/lock"))?);
    }
    for s in &plan.sessions {
        if inventory(&s.source)? != s.files {
            bail!("source changed before migration lock");
        }
    }
    // Full verified backup is complete before publishing any central destination.
    let backup_config = backup.join("config.before.json");
    if backup_config.exists() {
        if fs::read(&backup_config)? != original {
            bail!("backup configuration collision");
        }
    } else {
        storage::atomic_write(&backup_config, &original)?;
    }
    for (i, s) in plan.sessions.iter().enumerate() {
        copy_files(&s.source, &backup.join(format!("session-{i}")), &s.files)?;
    }
    let receipt = serde_json::to_vec_pretty(plan)?;
    storage::atomic_write(&backup.join("plan.json"), &receipt)?;
    fs::create_dir_all(&plan.archive_root)?;
    let _archive_lock = FileLock::acquire(&plan.archive_root.join(".branchlearn-migration.lock"))?;
    for s in &plan.sessions {
        let marker = s.destination.join(".branchlearn/migration.json");
        if s.destination.exists() {
            if fs::read(&marker).ok().as_deref() != Some(receipt.as_slice()) {
                bail!("central destination already exists; original archives/config retained");
            }
            copy_files(&s.source, &s.destination, &s.files)?;
            verify_files(&s.destination, &s.files)?;
            continue;
        }
        let parent = s.destination.parent().context("destination parent")?;
        fs::create_dir_all(parent)?;
        let temp = tempfile::Builder::new()
            .prefix(".migration-")
            .tempdir_in(parent)?;
        copy_files(&s.source, temp.path(), &s.files)?;
        storage::atomic_write(&temp.path().join(".branchlearn/migration.json"), &receipt)?;
        verify_files(&s.source, &s.files)?;
        // Claim a fresh directory atomically: rename could replace an empty
        // concurrently created directory on Unix. Publish the plan marker first
        // so interruption can resume only this exact migration, never clobbering.
        fs::create_dir(&s.destination).context("central destination became occupied")?;
        storage::atomic_write(&marker, &receipt)?;
        copy_files(temp.path(), &s.destination, &s.files)?;
        sync_dir(parent)?;
    }
    let mut next = c;
    next.archive_root = plan.archive_root.to_string_lossy().into_owned();
    for s in &plan.sessions {
        verify_files(&s.source, &s.files)?;
        verify_files(&s.destination, &s.files)?;
        for cid in &s.conversations {
            next.conversation_bindings
                .insert(cid.clone(), s.destination.to_string_lossy().into_owned());
        }
    }
    next.validate()?;
    if fs::read(&plan.config_path)? != original {
        bail!("configuration modified by another writer");
    }
    storage::atomic_write(&plan.config_path, &serde_json::to_vec_pretty(&next)?)?;
    Ok(
        serde_json::json!({"migrated":true,"sessions":plan.sessions.len(),"backupDir":backup,"archiveRoot":plan.archive_root,"sourcesRetained":true,"planId":plan.plan_id}),
    )
}
