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
    pub fn route(&self, cid: &str, cwd: &Path, workspaces: &[String]) -> Option<PathBuf> {
        if !self.enabled {
            return None;
        }
        if let Some(p) = self.conversation_bindings.get(cid) {
            return Some(self.target(p));
        }
        if self.activation_mode != "workspace_allowlist" || self.vault_root.is_empty() {
            return None;
        }
        let paths: Vec<PathBuf> = std::iter::once(cwd.to_path_buf())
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
                .any(|b| path_under(p, &expand_path(b)))
        }) {
            return None;
        }
        if paths.iter().any(|p| {
            self.workspace_allowlist
                .iter()
                .any(|b| path_under(p, &expand_path(b)))
        }) {
            let safe: String = cid
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                .take(8)
                .collect();
            if safe.is_empty() {
                return None;
            }
            Some(
                expand_path(&self.vault_root)
                    .join(&self.default_subdir)
                    .join(format!(
                        "{}_{}",
                        chrono::Local::now().format("%Y-%m-%d"),
                        safe
                    )),
            )
        } else {
            None
        }
    }
}
pub fn config_path(cwd: &Path) -> PathBuf {
    if let Some(p) = env::var_os("BRANCHLEARN_CONFIG") {
        return PathBuf::from(p);
    }
    let local = cwd.join(".branchlearn.json");
    if local.is_file() {
        local
    } else {
        app_home().join("config.json")
    }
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
        let config = serde_json::from_slice(&bytes).context("invalid BranchLearn configuration")?;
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
        serde_json::from_slice(&std::fs::read(path)?)?
    } else {
        Config::default()
    };
    f(&mut c)?;
    c.validate()?;
    atomic_write(path, &serde_json::to_vec_pretty(&c)?)
}
