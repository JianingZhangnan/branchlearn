use crate::{
    config,
    core::storage::{self, FileLock},
    Result,
};
use anyhow::{bail, Context};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
include!(concat!(env!("OUT_DIR"), "/plugin_files.rs"));

pub fn ui_payload_version(payload: &BTreeMap<String, Vec<u8>>) -> Result<String> {
    let bytes = payload
        .get("sidecars/tree/ui_assets.json")
        .context("UI asset manifest missing")?;
    let manifest: Value = serde_json::from_slice(bytes)?;
    if manifest["format"] != 1 {
        bail!("unsupported UI asset manifest");
    }
    let names = manifest["files"]
        .as_array()
        .context("UI asset list missing")?;
    let mut hash = Sha256::new();
    hash.update(b"branchlearn-ui-v1\0");
    hash.update(bytes);
    hash.update([0]);
    let mut seen = std::collections::HashSet::new();
    for value in names {
        let name = value.as_str().context("invalid UI asset name")?;
        if name.is_empty()
            || [".", ".."].contains(&name)
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || !seen.insert(name)
        {
            bail!("invalid UI asset name");
        }
        let file = payload
            .get(&format!("sidecars/tree/{name}"))
            .context("UI asset missing")?;
        hash.update(name.as_bytes());
        hash.update([0]);
        hash.update(file);
        hash.update([0]);
    }
    Ok(format!("{:x}", hash.finalize())[..16].into())
}

fn read_payload(root: &Path) -> Result<BTreeMap<String, Vec<u8>>> {
    fn visit(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) -> Result<()> {
        for e in fs::read_dir(dir)? {
            let e = e?;
            let kind = e.file_type()?;
            if kind.is_symlink() {
                bail!("plugin payload contains symlink");
            }
            if kind.is_dir() {
                visit(root, &e.path(), out)?;
            } else if kind.is_file() {
                out.insert(
                    e.path()
                        .strip_prefix(root)?
                        .to_string_lossy()
                        .replace('\\', "/"),
                    fs::read(e.path())?,
                );
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    if root.exists() {
        visit(root, root, &mut out)?;
    }
    Ok(out)
}
fn apply_payload(
    dir: &Path,
    payload: &BTreeMap<String, Vec<u8>>,
    previous: &BTreeMap<String, Vec<u8>>,
) -> Result<()> {
    let mut names: Vec<_> = payload.keys().collect();
    // Existing AGY processes can hold their cwd open on Windows. Replace files
    // atomically in that directory, and publish discovery manifests last.
    names.sort_by_key(|name| name.ends_with("sidecar.json") || *name == "plugin.json");
    for name in names {
        if previous.get(name) != payload.get(name) {
            storage::atomic_write(&dir.join(name), &payload[name])?;
        }
    }
    for name in previous.keys().filter(|n| !payload.contains_key(*n)) {
        let p = dir.join(name);
        if p.exists() {
            fs::remove_file(p)?;
        }
    }
    Ok(())
}

pub fn default_plugin_dir() -> PathBuf {
    config::home_dir().join(".gemini/config/plugins/conversation-tree")
}
pub fn default_hooks_file() -> PathBuf {
    config::home_dir().join(".gemini/config/hooks.json")
}
pub fn tree_plugins(parent: &Path) -> Result<Vec<PathBuf>> {
    let mut found = vec![];
    if !parent.is_dir() {
        return Ok(found);
    }
    for e in fs::read_dir(parent)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name.starts_with('.') {
            continue;
        }
        let manifest = e.path().join("plugin.json");
        if !manifest.is_file() {
            continue;
        }
        let v: Value = serde_json::from_slice(&fs::read(manifest)?)?;
        let label = format!(
            "{} {} {}",
            name,
            v["name"].as_str().unwrap_or(""),
            v["displayName"].as_str().unwrap_or("")
        )
        .to_lowercase();
        let compact: String = label.chars().filter(|c| c.is_alphanumeric()).collect();
        if compact.contains("conversationtree")
            || compact.contains("quotetree")
            || compact.contains("branchlearn")
            || compact.contains("对话树")
        {
            found.push(e.path());
        }
    }
    Ok(found)
}
pub fn install(plugin_dir: &Path, hooks_file: &Path, source: Option<&Path>) -> Result<Value> {
    let parent = plugin_dir.parent().context("plugin directory parent")?;
    fs::create_dir_all(parent)?;
    let _lock = FileLock::acquire(&parent.join(".branchlearn-install.lock"))?;
    for p in tree_plugins(parent)? {
        if p != plugin_dir {
            bail!("conflicting conversation-tree plugin; remove the duplicate before installing");
        }
    }
    // Validate existing hook JSON before changing either installation component.
    let mut hooks: Value = if hooks_file.exists() {
        serde_json::from_slice(&fs::read(hooks_file)?)?
    } else {
        json!({})
    };
    if !hooks.is_object() {
        bail!("hooks configuration must be an object");
    }
    let binary = if cfg!(windows) {
        "branchlearn.exe"
    } else {
        "branchlearn"
    };
    // A running AGY process may still have the old PATH after first installation.
    // Use AGY's documented portable home expansion when the standard binary exists.
    let command = if config::home_dir()
        .join(".branchlearn/bin")
        .join(binary)
        .is_file()
    {
        format!("~/.branchlearn/bin/{binary} hook")
    } else {
        "branchlearn hook".into()
    };
    hooks["branchlearn"] =
        json!({"enabled":true,"Stop":[{"type":"command","command":command,"timeout":10}]});
    let mut payload = if let Some(source) = source {
        read_payload(source)?
    } else {
        PLUGIN_FILES
            .iter()
            .map(|(n, b)| (n.to_string(), b.to_vec()))
            .collect()
    };
    for required in [
        "plugin.json",
        "sidecars/tree/sidecar.json",
        "sidecars/tree/main.mjs",
        "sidecars/tree/branch_service.mjs",
        "sidecars/tree/app.js",
    ] {
        if !payload.contains_key(required) {
            bail!("plugin payload missing required file");
        }
    }
    let manifest: Value = serde_json::from_slice(&payload["plugin.json"])?;
    if manifest["name"] != "conversation-tree" {
        bail!("plugin payload must replace conversation-tree");
    }
    let ui_version = ui_payload_version(&payload)?;
    let view_path = format!("/ui/{ui_version}/");
    let mut sidecar: Value = serde_json::from_slice(&payload["sidecars/tree/sidecar.json"])?;
    let views = sidecar["ui_config"]["views"]
        .as_array_mut()
        .context("sidecar UI views missing")?;
    if views.len() != 1 || !views[0].is_object() {
        bail!("conversation-tree must expose one UI view");
    }
    views[0]["path"] = json!(view_path);
    payload.insert(
        "sidecars/tree/sidecar.json".into(),
        serde_json::to_vec_pretty(&sidecar)?,
    );
    let previous = read_payload(plugin_dir)?;
    let result = (|| -> Result<()> {
        apply_payload(plugin_dir, &payload, &previous)?;
        storage::atomic_write(hooks_file, &serde_json::to_vec_pretty(&hooks)?)?;
        Ok(())
    })();
    if let Err(error) = result {
        // Compare against the actual partially applied tree when rolling back.
        let partial = read_payload(plugin_dir)?;
        apply_payload(plugin_dir, &previous, &partial)
            .context("plugin installation rollback failed")?;
        return Err(error);
    }
    // Persist the central root in the global/explicit configuration. Workspace
    // files never participate in automatic archive routing.
    config::update_config(&config::config_path(&std::env::current_dir()?), |_| Ok(()))?;
    Ok(
        json!({"installed":true,"pluginDir":plugin_dir,"hooksFile":hooks_file,"uiVersion":ui_version,"viewPath":view_path}),
    )
}
pub fn doctor(cwd: &Path, plugin_dir: &Path, hooks_file: &Path) -> Result<Value> {
    let (c, path) = config::load_config(cwd)?;
    let plugins = tree_plugins(plugin_dir.parent().context("plugin parent")?)?;
    let hooks: Value = if hooks_file.exists() {
        serde_json::from_slice(&fs::read(hooks_file)?)?
    } else {
        Value::Null
    };
    let hook_ok = hooks["branchlearn"]["enabled"] != false
        && hooks["branchlearn"]["Stop"].as_array().is_some_and(|a| {
            a.iter().any(|h| {
                h["command"]
                    .as_str()
                    .is_some_and(|s| s.contains("branchlearn") && s.ends_with(" hook"))
            })
        });
    let files_ok = PLUGIN_FILES
        .iter()
        .all(|(name, _)| plugin_dir.join(name).is_file());
    let installed_ui_version = read_payload(plugin_dir)
        .ok()
        .and_then(|p| ui_payload_version(&p).ok());
    let installed_sidecar: Value = fs::read(plugin_dir.join("sidecars/tree/sidecar.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    let ui_view_path = installed_sidecar["ui_config"]["views"][0]["path"].as_str();
    let versioned_assets = installed_ui_version
        .as_ref()
        .is_some_and(|v| ui_view_path == Some(format!("/ui/{v}/").as_str()));
    let vault_writable = {
        let p = c.archive_root_path();
        Some(
            (!p.exists() || p.is_dir())
                && (!p.exists()
                    || tempfile::Builder::new()
                        .prefix(".branchlearn-doctor-")
                        .tempfile_in(p)
                        .is_ok()),
        )
    };
    let log = config::app_home().join("hook.log");
    let recent_log = fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .rev()
        .take(10)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    let ok = hook_ok
        && plugins.len() == 1
        && plugins[0] == plugin_dir
        && files_ok
        && versioned_assets
        && vault_writable != Some(false);
    Ok(
        json!({"ok":ok,"binary":std::env::current_exe()?,"config":path,"configExists":path.exists(),"archiveRoot":c.archive_root_path(),"archiveWritable":vault_writable,"migrationRequired":c.conversation_bindings.values().any(|p|c.central_target(p).is_err()),"hookConfigured":hook_ok,"pluginComplete":files_ok,"treePlugins":plugins,"recentLog":recent_log,"installedUiVersion":installed_ui_version,"uiViewPath":ui_view_path,"versionedAssets":versioned_assets}),
    )
}
