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
    pub root_identity: String,
    pub config_exists: bool,
    pub retained_sessions: Vec<MigrationSession>,
    pub protected_roots: Vec<PathBuf>,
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
    if !config::path_under(&target, root) {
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
        &plan.root_identity,
        plan.config_exists,
        &plan.retained_sessions,
        &plan.protected_roots,
        &plan.config_path,
        &plan.config_sha256,
        &plan.archive_root,
        &plan.sessions,
    ))?))
}
fn config_bytes(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn config_digest(bytes: &Option<Vec<u8>>) -> String {
    hash(bytes.as_deref().unwrap_or(b"branchlearn:missing-config:v1"))
}
fn configuration(bytes: &Option<Vec<u8>>) -> Result<config::Config> {
    bytes.as_ref().map_or_else(
        || Ok(config::Config::default()),
        |b| config::decode_config(b),
    )
}
pub fn validate_root(input: &Path, c: &config::Config, protected: &[PathBuf]) -> Result<PathBuf> {
    let raw = config::expand_variables(input.to_str().context("archive root must be UTF-8")?);
    if raw.trim().is_empty() || raw.contains('\0') || !Path::new(&raw).is_absolute() {
        bail!("archive_root must be a nonempty absolute directory");
    }
    let physical =
        config::physical_path(Path::new(&raw)).context("resolve archive root ancestors")?;
    if physical.parent().is_none() {
        bail!("请选择具体的归档子文件夹，不能使用磁盘或卷的根目录。");
    }
    let root = config::lexical_path(Path::new(&raw));
    if !config::path_under(&root, Path::new(&raw)) || !config::path_under(Path::new(&raw), &root) {
        bail!("archive root traversal changes the physical destination");
    }
    if !config::directory_writable(&root) {
        bail!("archive root or its existing ancestor is not a writable directory");
    }
    let mut forbidden = vec![
        config::agy_home(),
        config::home_dir().join(".gemini/config/plugins"),
    ];
    forbidden.extend(protected.iter().cloned());
    forbidden.extend(
        c.workspace_allowlist
            .iter()
            .chain(&c.workspace_denylist)
            .map(|p| config::expand_path(p)),
    );
    if !c.vault_root.is_empty() && !same_path(&root, &c.archive_root_path()) {
        let vault = config::expand_path(&c.vault_root);
        if !same_path(&vault, &c.archive_root_path()) {
            forbidden.push(vault);
        }
    }
    if forbidden.iter().any(|p| config::path_under(&root, p)) {
        bail!("archive root must be outside AGY, SDK, and project/workspace directories");
    }
    for p in root.ancestors() {
        if p.join(".obsidian").is_dir() && !same_path(p, &c.archive_root_path()) {
            bail!("choose an independent archive directory outside existing unrelated Obsidian vaults");
        }
    }
    Ok(root)
}
fn same_path(a: &Path, b: &Path) -> bool {
    config::path_under(a, b) && config::path_under(b, a)
}
pub fn plan(config_path: &Path, root: Option<&Path>) -> Result<MigrationPlan> {
    plan_scoped(config_path, root, &[])
}
pub fn plan_scoped(
    config_path: &Path,
    root: Option<&Path>,
    protected: &[PathBuf],
) -> Result<MigrationPlan> {
    let config_path = config::lexical_path(config_path);
    let bytes = config_bytes(&config_path)?;
    let c = configuration(&bytes)?;
    c.validate()?;
    let archive_root = validate_root(root.unwrap_or(&c.archive_root_path()), &c, protected)?;
    let mut sources: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for (cid, value) in &c.conversation_bindings {
        let source = c.legacy_target(value);
        if !source.is_dir() {
            bail!("bound archive is missing; original configuration retained");
        }
        sources
            .entry(source.canonicalize()?)
            .or_default()
            .push(cid.clone());
    }
    let mut sessions = Vec::new();
    let mut retained_sessions = Vec::new();
    for (source, conversations) in sources {
        if config::path_under(&archive_root, &source) {
            bail!("archive root must not equal or be inside a source session");
        }
        let files = inventory(&source)?;
        let already_inside = config::path_under(&source, &archive_root);
        let relative = config::physical_path(&c.archive_root_path())
            .ok()
            .and_then(|old| source.strip_prefix(old).ok().map(Path::to_path_buf));
        let central_parts = relative.as_ref().and_then(|p| {
            let parts: Vec<_> = p.components().collect();
            // A legitimate ancestor no-op leaves the old central root as a
            // prefix. Preserve the same projects/key/session suffix on later
            // moves so retained originals still participate in collision checks.
            (parts.len() >= 3
                && parts[parts.len() - 3].as_os_str() == "projects"
                && parts[parts.len() - 1]
                    .as_os_str()
                    .to_string_lossy()
                    .starts_with("session-")
                && parts.iter().all(|p| matches!(p, Component::Normal(_))))
            .then(|| parts[parts.len() - 3..].iter().collect::<PathBuf>())
        });
        let (project_key, project_identity, destination) = if let Some(relative) = central_parts {
            let key = relative
                .components()
                .nth(1)
                .unwrap()
                .as_os_str()
                .to_string_lossy()
                .into_owned();
            (
                key.clone(),
                format!("central-project:{key}"),
                archive_root.join(relative),
            )
        } else {
            let parent = source.parent().context("legacy archive parent")?;
            let identity = format!("legacy-source-parent:{}", parent.display());
            let digest = hash(identity.as_bytes());
            let label: String = parent
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
                .take(32)
                .collect();
            let key = format!(
                "legacy-{}-{}",
                if label.is_empty() { "project" } else { &label },
                &digest[..16]
            );
            let destination = archive_root.join("projects").join(&key).join(format!(
                "session-{}",
                hash(source.to_string_lossy().as_bytes())
            ));
            (key, identity, destination)
        };
        let session = MigrationSession {
            source: source.clone(),
            destination: if already_inside { source } else { destination },
            project_key,
            project_identity,
            conversations,
            files,
        };
        if already_inside {
            retained_sessions.push(session)
        } else {
            sessions.push(session)
        }
    }
    let mut destinations = BTreeSet::new();
    for s in &sessions {
        if !destinations.insert(config::path_identity(&s.destination)?) {
            bail!("multiple source sessions map to the same central destination");
        }
        let mut desired = c.clone();
        desired.archive_root = archive_root.to_string_lossy().into_owned();
        desired.central_target(&s.destination.to_string_lossy())?;
        if sessions.iter().chain(&retained_sessions).any(|other| {
            config::path_under(&s.destination, &other.source)
                || config::path_under(&other.source, &s.destination)
        }) {
            bail!("migration destination overlaps an existing source session");
        }
    }
    let mut plan = MigrationPlan {
        root_identity: config::path_identity(&archive_root)?,
        format: 2,
        config_exists: bytes.is_some(),
        retained_sessions,
        protected_roots: protected.to_vec(),
        plan_id: String::new(),
        config_path,
        config_sha256: config_digest(&bytes),
        archive_root,
        sessions,
    };
    plan.plan_id = plan_identity(&plan)?;
    Ok(plan)
}
fn note_count(files: &[PlannedFile]) -> usize {
    files
        .iter()
        .filter(|f| {
            f.path.ends_with(".md")
                && f.path != "_index.md"
                && Path::new(&f.path).components().count() == 1
        })
        .count()
}
pub fn summary(plan: &MigrationPlan) -> serde_json::Value {
    serde_json::json!({"valid":true,"needsMigration":!plan.sessions.is_empty(),
        "sessionsCount":plan.sessions.len(),
        "notesCount":plan.sessions.iter().map(|s|note_count(&s.files)).sum::<usize>(),
        "filesCount":plan.sessions.iter().map(|s|s.files.len()).sum::<usize>(),
        "destinationPreview":plan.archive_root,"archiveRoot":plan.archive_root})
}
pub fn settings(config_path: &Path) -> Result<serde_json::Value> {
    let bytes = config_bytes(config_path)?;
    let c = configuration(&bytes)?;
    let mut paths = BTreeSet::new();
    let mut notes = 0;
    let mut unavailable = false;
    for p in c.conversation_bindings.values() {
        let source = c.legacy_target(p);
        if paths.insert(config::physical_path(&source).unwrap_or(source.clone())) {
            match inventory(&source) {
                Ok(files) => notes += note_count(&files),
                Err(_) => unavailable = true,
            }
        }
    }
    Ok(
        serde_json::json!({"archiveRoot":c.archive_root_path(),"defaultArchiveRoot":config::default_archive_root(),
        "configured":bytes.is_some(),"boundSessionsCount":paths.len(),"boundNotesCount":notes,
        "canSaveWithoutMigration":c.conversation_bindings.values().all(|p|c.central_target(p).is_ok()),
        "writable":config::directory_writable(&c.archive_root_path()),"sourcesUnavailable":unavailable}),
    )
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
        let bytes = fs::read(path_at(source, &file.path)?).context("read migration source file")?;
        if hash(&bytes) != file.sha256 || bytes.len() as u64 != file.bytes {
            bail!("source changed during migration");
        }
        let dest = path_at(target, &file.path)?;
        if dest.exists() {
            if fs::read(&dest)? != bytes {
                bail!("backup/destination collision");
            }
        } else {
            storage::atomic_write(&dest, &bytes).context("persist migration file")?;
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
fn preflight_destinations(plan: &MigrationPlan, receipt: &[u8]) -> Result<()> {
    if config::path_identity(&plan.archive_root)? != plan.root_identity {
        bail!("archive root identity changed; preview again");
    }
    for session in &plan.sessions {
        if !config::path_under(&session.destination, &plan.archive_root) {
            bail!("migration destination escaped archive root");
        }
        if matches!(fs::symlink_metadata(&session.destination), Err(e) if e.kind()==std::io::ErrorKind::NotFound)
        {
            continue;
        }
        if fs::read(session.destination.join(".branchlearn/migration.json"))
            .ok()
            .as_deref()
            != Some(receipt)
        {
            bail!("central destination already exists; original archives/config retained");
        }
        for file in &session.files {
            let path = path_at(&session.destination, &file.path)?;
            if path.exists() {
                regular(&path)?;
                let bytes = fs::read(path)?;
                if hash(&bytes) != file.sha256 || bytes.len() as u64 != file.bytes {
                    bail!("destination changed since migration; original files/config retained");
                }
            }
        }
    }
    Ok(())
}
pub fn apply(
    plan: &MigrationPlan,
    backup_dir: &Path,
    expected_config: &Path,
) -> Result<serde_json::Value> {
    if plan.format != 2
        || plan.plan_id != plan_identity(plan)?
        || plan.config_path != config::lexical_path(expected_config)
    {
        bail!("invalid migration plan/configuration identity");
    }
    let _routing_gate = FileLock::acquire(&config::archive_gate(&plan.config_path))?;
    let _config_lock = FileLock::acquire(&plan.config_path.with_extension("lock"))?;
    let original = config_bytes(&plan.config_path)?;
    if original.is_some() != plan.config_exists || config_digest(&original) != plan.config_sha256 {
        bail!("configuration changed since migration plan");
    }
    let c = configuration(&original)?;
    // Rebuild from trusted current configuration, not caller-authored file lists.
    let actual = self::plan_scoped(
        &plan.config_path,
        Some(&plan.archive_root),
        &plan.protected_roots,
    )?;
    if plan.plan_id != actual.plan_id {
        bail!("source/configuration changed since migration plan");
    }
    let all: Vec<_> = plan
        .sessions
        .iter()
        .chain(&plan.retained_sessions)
        .collect();
    let mut locks = Vec::new();
    for s in &all {
        locks.push(FileLock::acquire(&s.source.join(".branchlearn/lock"))?);
    }
    let receipt = serde_json::to_vec_pretty(plan)?;
    // Reject an occupied destination before creating even a root lock file.
    preflight_destinations(plan, &receipt)?;
    for s in &all {
        if inventory(&s.source)? != s.files {
            bail!("source changed before migration lock; preview again");
        }
    }
    let backup = config::lexical_path(backup_dir).join(&plan.plan_id);
    if config::path_under(&backup, &plan.archive_root)
        || config::path_under(&backup, &c.archive_root_path())
        || plan.sessions.iter().any(|s| {
            config::path_under(&backup, &s.source) || config::path_under(&s.source, &backup)
        })
    {
        bail!("backup must be outside source and central archive directories");
    }
    if !plan.sessions.is_empty() {
        fs::create_dir_all(&backup)?;
        // Full verified backup is complete before publishing any central destination.
        let backup_config = backup.join("config.before.json");
        if backup_config.exists() {
            if fs::read(&backup_config)? != original.as_deref().unwrap_or_default() {
                bail!("backup configuration collision");
            }
        } else {
            storage::atomic_write(&backup_config, original.as_deref().unwrap_or_default())?;
        }
        for (i, s) in plan.sessions.iter().enumerate() {
            copy_files(&s.source, &backup.join(format!("session-{i}")), &s.files)
                .context("create verified migration backup")?;
        }
        storage::atomic_write(&backup.join("plan.json"), &receipt)?;
        fs::create_dir_all(&plan.archive_root)?;
        let _archive_lock =
            FileLock::acquire(&plan.archive_root.join(".branchlearn-migration.lock"))?;
        preflight_destinations(plan, &receipt)?;
        for s in &plan.sessions {
            preflight_destinations(plan, &receipt)?;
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
            copy_files(&s.source, temp.path(), &s.files)
                .context("prepare migration destination")?;
            storage::atomic_write(&temp.path().join(".branchlearn/migration.json"), &receipt)?;
            verify_files(&s.source, &s.files)?;
            preflight_destinations(plan, &receipt)?;
            // Claim a fresh directory atomically: rename could replace an empty
            // concurrently created directory on Unix. Publish the plan marker first
            // so interruption can resume only this exact migration, never clobbering.
            fs::create_dir(&s.destination).context("central destination became occupied")?;
            storage::atomic_write(&marker, &receipt)?;
            copy_files(temp.path(), &s.destination, &s.files)
                .context("publish migration destination")?;
            sync_dir(parent)?;
        }
    }
    fs::create_dir_all(&plan.archive_root)?;
    preflight_destinations(plan, &receipt)?;
    if !config::directory_writable(&plan.archive_root) {
        bail!("archive root is no longer writable");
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
    for s in &plan.retained_sessions {
        verify_files(&s.source, &s.files)?;
    }
    next.validate()?;
    if config_bytes(&plan.config_path)? != original {
        bail!("configuration modified by another writer");
    }
    storage::atomic_write(&plan.config_path, &serde_json::to_vec_pretty(&next)?)?;
    Ok(
        serde_json::json!({"migrated":true,"sessions":plan.sessions.len(),"backupDir":backup,"archiveRoot":plan.archive_root,"sourcesRetained":true,"planId":plan.plan_id}),
    )
}
