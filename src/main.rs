use anyhow::{bail, Context};
use branchlearn::{
    adapter::{hook, installer, transcript},
    config::{self, Config},
    core::{engine, storage},
    Result,
};
use clap::{Parser, Subcommand};
use serde_json::json;
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Hook,
    Import {
        transcript_path: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long,value_parser=["lca","first_quote","last_quote"])]
        policy: Option<String>,
        #[arg(long)]
        no_media: bool,
        #[arg(long)]
        conversation_id: Option<String>,
    },
    Bind {
        conversation_id: String,
        target_dir: String,
        #[arg(long)]
        import_existing: bool,
        #[arg(long)]
        transcript: Option<PathBuf>,
    },
    Unbind {
        conversation_id: String,
    },
    Rename {
        session_dir: PathBuf,
        node_id: String,
        #[arg(allow_hyphen_values = true)]
        new_title: String,
    },
    Sync {
        session_dir: PathBuf,
    },
    RebuildIndex {
        session_dir: PathBuf,
    },
    Install {
        #[arg(long)]
        plugin_dir: Option<PathBuf>,
        #[arg(long)]
        hooks_file: Option<PathBuf>,
        #[arg(long)]
        plugin_source: Option<PathBuf>,
    },
    Doctor {
        #[arg(long)]
        plugin_dir: Option<PathBuf>,
        #[arg(long)]
        hooks_file: Option<PathBuf>,
    },
    #[command(hide = true)]
    Resolve {
        conversation_id: String,
        #[arg(long)]
        workspace: Vec<String>,
    },
    #[command(hide = true)]
    Open {
        session_dir: PathBuf,
        node_id: String,
        #[arg(long,default_value="obsidian",value_parser=["obsidian","reveal"])]
        mode: String,
    },
}
fn validate_cid(cid: &str) -> Result<()> {
    if cid.is_empty()
        || cid.len() > 200
        || !cid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    {
        bail!("invalid conversation ID");
    }
    Ok(())
}
fn transcript_for(cid: &str) -> PathBuf {
    config::agy_home()
        .join("brain")
        .join(cid)
        .join(".system_generated/logs/transcript.jsonl")
}
fn obsidian_uri(c: &Config, dir: &Path, file: &Path) -> String {
    let vault = config::vault_for(dir, &c.vault_root);
    let full = config::lexical_path(file);
    let rel = full
        .strip_prefix(&vault)
        .unwrap_or(&full)
        .to_string_lossy()
        .replace('\\', "/");
    let mut uri = url::Url::parse("obsidian://open").unwrap();
    uri.query_pairs_mut()
        .append_pair(
            "vault",
            &vault.file_name().unwrap_or_default().to_string_lossy(),
        )
        .append_pair("file", &rel);
    uri.to_string()
}
fn run(cli: Cli) -> Result<()> {
    if let Some(path) = cli.config {
        std::env::set_var("BRANCHLEARN_CONFIG", config::lexical_path(&path));
    }
    if let Command::Hook = cli.command {
        return run_hook();
    }
    let cwd = std::env::current_dir()?;
    let (mut c, config_path) = config::load_config(&cwd)?;
    let output = match cli.command {
        Command::Hook => unreachable!(),
        Command::Import {
            transcript_path,
            out,
            policy,
            no_media,
            conversation_id,
        } => {
            if let Some(p) = policy {
                c.multi_quote_policy = p;
            }
            if no_media {
                c.copy_media = false;
            }
            serde_json::to_value(engine::import_transcript(
                &config::lexical_path(&transcript_path),
                &config::lexical_path(&out),
                &c,
                conversation_id.as_deref(),
            )?)?
        }
        Command::Bind {
            conversation_id,
            target_dir,
            import_existing,
            transcript: source,
        } => {
            validate_cid(&conversation_id)?;
            let dir = c.target(&target_dir);
            let source = source
                .map(|p| config::lexical_path(&p))
                .unwrap_or_else(|| transcript_for(&conversation_id));
            if import_existing && !transcript::preferred_transcript(&source).is_file() {
                bail!("transcript unavailable for import-existing; supply --transcript or bind before importing");
            }
            let report = if import_existing {
                Some(engine::import_transcript(
                    &source,
                    &dir,
                    &c,
                    Some(&conversation_id),
                )?)
            } else {
                None
            };
            config::update_config(&config_path, |c| {
                c.conversation_bindings
                    .insert(conversation_id.clone(), dir.to_string_lossy().into_owned());
                Ok(())
            })?;
            json!({"bound":true,"conversationId":conversation_id,"sessionDir":dir,"report":report})
        }
        Command::Unbind { conversation_id } => {
            config::update_config(&config_path, |c| {
                c.conversation_bindings.remove(&conversation_id);
                Ok(())
            })?;
            json!({"bound":false})
        }
        Command::Rename {
            session_dir,
            node_id,
            new_title,
        } => {
            json!({"filePath":engine::rename_node(&config::lexical_path(&session_dir),&node_id,&new_title)?})
        }
        Command::Sync { session_dir } => serde_json::to_value(engine::sync_session(
            &config::lexical_path(&session_dir),
            &c,
        )?)?,
        Command::RebuildIndex { session_dir } => {
            engine::rebuild_index(&config::lexical_path(&session_dir))?;
            json!({"rebuilt":true})
        }
        Command::Install {
            plugin_dir,
            hooks_file,
            plugin_source,
        } => installer::install(
            &plugin_dir.unwrap_or_else(installer::default_plugin_dir),
            &hooks_file.unwrap_or_else(installer::default_hooks_file),
            plugin_source.as_deref(),
        )?,
        Command::Doctor {
            plugin_dir,
            hooks_file,
        } => installer::doctor(
            &cwd,
            &plugin_dir.unwrap_or_else(installer::default_plugin_dir),
            &hooks_file.unwrap_or_else(installer::default_hooks_file),
        )?,
        Command::Resolve {
            conversation_id,
            workspace,
        } => {
            validate_cid(&conversation_id)?;
            let target = c.route(&conversation_id, &cwd, &workspace);
            let suggested = if c.vault_root.is_empty() {
                config::app_home().join("topics")
            } else {
                config::expand_path(&c.vault_root).join(&c.default_subdir)
            }
            .join(conversation_id.chars().take(8).collect::<String>());
            let vault = target
                .as_ref()
                .map(|p| config::vault_for(p, &c.vault_root))
                .or_else(|| (!c.vault_root.is_empty()).then(|| config::expand_path(&c.vault_root)));
            json!({"bound":target.is_some(),"sessionDir":target,"suggestedDir":suggested,"vaultRoot":vault,"configPath":config_path})
        }
        Command::Open {
            session_dir,
            node_id,
            mode,
        } => {
            let file = branchlearn::core::tree::resolve_node_file(&session_dir, &node_id)
                .context("node file not found")?;
            let uri = obsidian_uri(&c, &session_dir, &file);
            let mut command;
            #[cfg(windows)]
            {
                command = std::process::Command::new("explorer.exe");
                if mode == "reveal" {
                    command.arg(format!("/select,{}", file.display()));
                } else {
                    command.arg(&uri);
                }
            }
            #[cfg(target_os = "macos")]
            {
                command = std::process::Command::new("open");
                if mode == "reveal" {
                    command.arg("-R").arg(&file);
                } else {
                    command.arg(&uri);
                }
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                command = std::process::Command::new("xdg-open");
                if mode == "reveal" {
                    command.arg(file.parent().unwrap());
                } else {
                    command.arg(&uri);
                }
            }
            command
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()?;
            json!({"opened":true,"obsidianUri":uri})
        }
    };
    println!("{}", serde_json::to_string(&output)?);
    Ok(())
}
fn run_hook() -> Result<()> {
    let mut input = String::new();
    io::stdin()
        .take(32 * 1024 * 1024)
        .read_to_string(&mut input)?;
    hook::run_json(&input)
}
fn hook_requested() -> bool {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--config" {
            args.next();
            continue;
        }
        if arg.starts_with("--config=") {
            continue;
        }
        return arg == "hook";
    }
    false
}
fn main() {
    let timing = std::time::Instant::now();
    if hook_requested() {
        std::panic::set_hook(Box::new(|_| {
            storage::log(&config::app_home(), "error: hook panic")
        }));
        let result = std::panic::catch_unwind(|| -> Result<()> {
            if std::env::args().skip(1).eq(["hook"]) {
                return run_hook();
            }
            let cli = Cli::try_parse()?;
            run(cli)
        });
        match result {
            Ok(Err(e)) => storage::log(&config::app_home(), &format!("error: {e:#}")),
            Err(_) => {}
            _ => {}
        }
        storage::trace_timing("hook_native_total", timing);
        storage::flush_timing();
        println!("{{}}");
        return;
    }
    if let Err(e) = run(Cli::parse()) {
        eprintln!("branchlearn: {e:#}");
        std::process::exit(1);
    }
}
