use crate::{
    core::storage::{atomic_write, FileLock},
    Result,
};
use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env,
    path::{Component, Path, PathBuf},
};

pub fn home_dir() -> PathBuf {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}
pub fn app_home() -> PathBuf {
    env::var_os("BRANCHLEARN_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".branchlearn"))
}
pub fn agy_home() -> PathBuf {
    env::var_os("BRANCHLEARN_AGY_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".gemini/antigravity"))
}
pub fn default_archive_root() -> String {
    if cfg!(windows) {
        "D:/learn/Branchlearn".into()
    } else {
        app_home().join("archive").to_string_lossy().into_owned()
    }
}
fn expand_variables(input: &str) -> String {
    let mut s = input.to_string();
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        s = format!("{}{}", home_dir().display(), &s[1..]);
    }
    if !s.contains(['$', '%']) {
        return s;
    }
    for (k, v) in env::vars() {
        s = s
            .replace(&format!("${{{k}}}"), &v)
            .replace(&format!("%{k}%"), &v);
    }
    // $NAME (with lexical boundaries, so $HOME_EXTRA is not treated as $HOME).
    let re = regex::Regex::new(r"\$([A-Za-z_][A-Za-z0-9_]*)").unwrap();
    s = re
        .replace_all(&s, |c: &regex::Captures| {
            env::var(&c[1]).unwrap_or_else(|_| c[0].to_string())
        })
        .into_owned();
    s
}
pub fn expand_path(input: &str) -> PathBuf {
    lexical_path(Path::new(&expand_variables(input)))
}
pub fn lexical_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir().unwrap_or_default().join(path)
    };
    let mut out = PathBuf::new();
    for c in absolute.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            _ => out.push(c.as_os_str()),
        }
    }
    out
}
fn normalized(path: &Path) -> String {
    let real = path.canonicalize().unwrap_or_else(|_| lexical_path(path));
    let s = real
        .to_string_lossy()
        .replace('\\', "/")
        .trim_start_matches("//?/")
        .trim_end_matches('/')
        .to_string();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}
pub fn path_under(path: &Path, parent: &Path) -> bool {
    let (p, b) = (normalized(path), normalized(parent));
    p == b || p.starts_with(&(b + "/"))
}
pub fn vault_for(session: &Path, configured: &str) -> PathBuf {
    let session = lexical_path(session);
    if !configured.is_empty() {
        let root = expand_path(configured);
        if path_under(&session, &root) {
            return root;
        }
    }
    session
        .ancestors()
        .find(|p| p.join(".obsidian").is_dir())
        .unwrap_or(&session)
        .to_path_buf()
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub archive_root: String,
    pub disabled_conversations: Vec<String>,
    pub enabled: bool,
    pub vault_root: String,
    pub default_subdir: String,
    pub activation_mode: String,
    pub workspace_allowlist: Vec<String>,
    pub workspace_denylist: Vec<String>,
    pub conversation_bindings: BTreeMap<String, String>,
    pub allowed_termination_reasons: Vec<String>,
    pub multi_quote_policy: String,
    pub display_anchor_layout: String,
    pub match_threshold: f32,
    pub answer_capture_mode: String,
    pub copy_media: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            archive_root: default_archive_root(),
            disabled_conversations: vec![],
            enabled: true,
            vault_root: String::new(),
            default_subdir: "_BranchLearn".into(),
            activation_mode: "bound_only".into(),
            workspace_allowlist: vec![],
            workspace_denylist: vec![],
            conversation_bindings: BTreeMap::new(),
            allowed_termination_reasons: vec!["NO_TOOL_CALL".into()],
            multi_quote_policy: "lca".into(),
            display_anchor_layout: "lines".into(),
            match_threshold: 0.68,
            answer_capture_mode: "final_only".into(),
            copy_media: true,
        }
    }
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        if self.archive_root.trim().is_empty() {
            bail!("archive_root must not be empty");
        }
        if !Path::new(&expand_variables(&self.archive_root)).is_absolute() {
            bail!("archive_root must be an absolute central directory");
        }
        if !["lca", "first_quote", "last_quote"].contains(&self.multi_quote_policy.as_str()) {
            bail!("invalid multi_quote_policy");
        }
        if !["lines", "inline"].contains(&self.display_anchor_layout.as_str()) {
            bail!("invalid display_anchor_layout");
        }
        if !["final_only", "concat_visible"].contains(&self.answer_capture_mode.as_str()) {
            bail!("invalid answer_capture_mode");
        }
        if !["bound_only", "workspace_allowlist"].contains(&self.activation_mode.as_str()) {
            bail!("invalid activation_mode");
        }
        if !(0.0..=1.0).contains(&self.match_threshold) {
            bail!("invalid match_threshold");
        }
        Ok(())
    }
    pub fn target(&self, value: &str) -> PathBuf {
        let value = expand_variables(value);
        if Path::new(&value).is_absolute() {
            lexical_path(Path::new(&value))
        } else if !self.vault_root.is_empty() {
            expand_path(&self.vault_root).join(value)
        } else {
            expand_path(&value)
        }
    }
    pub fn archive_root_path(&self) -> PathBuf {
        expand_path(&self.archive_root)
    }
    pub fn central_target(&self, value: &str) -> Result<PathBuf> {
        let raw = expand_variables(value);
        let p = if Path::new(&raw).is_absolute() {
            lexical_path(Path::new(&raw))
        } else {
            lexical_path(&self.archive_root_path().join(raw))
        };
        if p == self.archive_root_path() || !path_under(&p, &self.archive_root_path()) {
            bail!("archive destination must be below archive_root; migrate legacy bindings first");
        }
        // Resolve the nearest existing ancestor too, so a junction cannot route
        // an otherwise central-looking destination back into a project.
        if let Some(parent) = p.ancestors().find(|a| a.exists()) {
            if self.archive_root_path().exists() && !path_under(parent, &self.archive_root_path()) {
                bail!("archive destination escapes archive_root through filesystem alias");
            }
        }
        Ok(p)
    }
    pub fn default_session(&self, cid: &str, cwd: &Path, workspaces: &[String]) -> PathBuf {
        use sha2::{Digest, Sha256};
        let project = workspaces
            .first()
            .map(|p| {
                url::Url::parse(p)
                    .ok()
                    .and_then(|u| u.to_file_path().ok())
                    .unwrap_or_else(|| expand_path(p))
            })
            .unwrap_or_else(|| lexical_path(cwd));
        let label: String = project
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
            .take(40)
            .collect();
        let key = format!("{:x}", Sha256::digest(normalized(&project).as_bytes()));
        let session = format!("{:x}", Sha256::digest(cid.as_bytes()));
        self.archive_root_path()
            .join("projects")
            .join(format!(
                "{}-{}",
                if label.is_empty() { "project" } else { &label },
                &key[..16]
            ))
            .join(format!("session-{session}"))
    }
    pub fn route(&self, cid: &str, cwd: &Path, workspaces: &[String]) -> Option<PathBuf> {
        if !self.enabled || self.disabled_conversations.iter().any(|c| c == cid) || cid.is_empty() {
            return None;
        }
        if let Some(p) = self.conversation_bindings.get(cid) {
            return self.central_target(p).ok();
        }
        if self.activation_mode != "workspace_allowlist" {
            return None;
        }
        let paths: Vec<_> = std::iter::once(lexical_path(cwd))
            .chain(workspaces.iter().map(|p| {
                url::Url::parse(p)
                    .ok()
                    .and_then(|u| u.to_file_path().ok())
                    .unwrap_or_else(|| expand_path(p))
            }))
            .collect();
        if paths.iter().any(|p| {
            self.workspace_denylist
                .iter()
                .any(|d| path_under(p, &expand_path(d)))
        }) {
            return None;
        }
        if !paths.iter().any(|p| {
            self.workspace_allowlist
                .iter()
                .any(|d| path_under(p, &expand_path(d)))
        }) {
            return None;
        }
        self.central_target(&self.default_session(cid, cwd, workspaces).to_string_lossy())
            .ok()
    }
    pub fn legacy_target(&self, value: &str) -> PathBuf {
        let expanded = expand_variables(value);
        if Path::new(&expanded).is_absolute() {
            lexical_path(Path::new(&expanded))
        } else {
            lexical_path(&self.archive_root_path().join(expanded))
        }
    }
    pub fn bind_default(
        &mut self,
        cid: &str,
        cwd: &Path,
        workspaces: &[String],
    ) -> Result<PathBuf> {
        if let Some(value) = self.conversation_bindings.get(cid) {
            return self.central_target(value);
        }
        let dir = self.default_session(cid, cwd, workspaces);
        self.central_target(&dir.to_string_lossy())?;
        self.conversation_bindings
            .insert(cid.into(), dir.to_string_lossy().into_owned());
        Ok(dir)
    }
}
pub fn config_path(cwd: &Path) -> PathBuf {
    if let Some(p) = env::var_os("BRANCHLEARN_CONFIG") {
        return PathBuf::from(p);
    }
    let _ = cwd;
    app_home().join("config.json")
}
pub fn decode_config(bytes: &[u8]) -> Result<Config> {
    let raw: serde_json::Value = serde_json::from_slice(bytes)?;
    let mut c: Config = serde_json::from_value(raw.clone())?;
    if raw.get("archive_root").is_none() {
        let bindings = c
            .conversation_bindings
            .iter()
            .map(|(id, p)| (id.clone(), c.target(p).to_string_lossy().into_owned()))
            .collect();
        c.conversation_bindings = bindings;
    }
    c.validate()?;
    Ok(c)
}
pub fn load_config(cwd: &Path) -> Result<(Config, PathBuf)> {
    let timing = std::time::Instant::now();
    let p = config_path(cwd);
    crate::core::storage::trace_timing("config_select", timing);
    let config = if p.exists() {
        let timing = std::time::Instant::now();
        let bytes = std::fs::read(&p)?;
        crate::core::storage::trace_timing("config_read", timing);
        let timing = std::time::Instant::now();
        let config = decode_config(&bytes).context("invalid BranchLearn configuration")?;
        crate::core::storage::trace_timing("config_decode", timing);
        config
    } else {
        Config::default()
    };
    config.validate()?;
    Ok((config, p))
}
pub fn update_config(path: &Path, f: impl FnOnce(&mut Config) -> Result<()>) -> Result<()> {
    let _lock = FileLock::acquire(&path.with_extension("lock"))?;
    let mut c: Config = if path.exists() {
        decode_config(&std::fs::read(path)?)?
    } else {
        Config::default()
    };
    f(&mut c)?;
    c.validate()?;
    atomic_write(path, &serde_json::to_vec_pretty(&c)?)
}
