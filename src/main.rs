use anyhow::{bail, Context};
use branchlearn::{
    adapter::{hook, installer, transcript},
    archive, config,
    core::{engine, storage},
    Result,
};
use clap::{Parser, Subcommand};
use serde_json::json;
use std::{
    io::{self, Read},
    path::PathBuf,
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
        out: Option<PathBuf>,
        #[arg(long,value_parser=["lca","first_quote","last_quote"])]
        policy: Option<String>,
        #[arg(long)]
        no_media: bool,
        #[arg(long)]
        conversation_id: Option<String>,
    },
    Bind {
        conversation_id: String,
        target_dir: Option<String>,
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
    Archive {
        #[command(subcommand)]
        command: ArchiveCommand,
    },
    #[command(hide = true)]
    Resolve {
        conversation_id: String,
        #[arg(long)]
        workspace: Vec<String>,
    },
    #[command(hide = true)]
    SourceTarget {
        session_dir: PathBuf,
        node_id: String,
    },
    #[command(hide = true)]
    OpenNote {
        session_dir: PathBuf,
        node_id: String,
        #[arg(long)]
        dry_run: bool,
    },
}
#[derive(Subcommand)]
enum ArchiveCommand {
    Settings,
    Preview {
        root: PathBuf,
        #[arg(long)]
        workspace: Vec<PathBuf>,
    },
    Configure {
        root: PathBuf,
    },
    MigratePlan {
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        archive_root: Option<PathBuf>,
    },
    MigrateApply {
        plan: PathBuf,
        #[arg(long)]
        backup_dir: PathBuf,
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
fn run(cli: Cli) -> Result<()> {
    if let Some(path) = cli.config {
        std::env::set_var("BRANCHLEARN_CONFIG", config::lexical_path(&path));
    }
    if let Command::Hook = cli.command {
        return run_hook();
    }
    let cwd = std::env::current_dir()?;
    let (mut c, config_path) = config::load_config(&cwd)?;
    let _archive_gate = if matches!(
        &cli.command,
        Command::Import { .. }
            | Command::Bind { .. }
            | Command::Rename { .. }
            | Command::Sync { .. }
            | Command::RebuildIndex { .. }
            | Command::OpenNote { .. }
    ) {
        let gate = storage::FileLock::acquire_shared(&config::archive_gate(&config_path))?;
        c = config::load_config(&cwd)?.0;
        Some(gate)
    } else {
        None
    };
    let mut output = match cli.command {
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
            let cid = conversation_id
                .clone()
                .unwrap_or_else(|| transcript::infer_conversation_id(&transcript_path));
            validate_cid(&cid)?;
            let dir = match out {
                Some(p) => c.central_target(&p.to_string_lossy())?,
                None => c
                    .route(&cid, &cwd, &[])
                    .context("legacy binding requires archive migration")?,
            };
            serde_json::to_value(engine::import_transcript(
                &config::lexical_path(&transcript_path),
                &dir,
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
            let dir = if let Some(target) = target_dir {
                c.central_target(&target)?
            } else if c.conversation_bindings.contains_key(&conversation_id) {
                c.central_target(&c.conversation_bindings[&conversation_id])?
            } else {
                c.central_target(
                    &c.default_session(&conversation_id, &cwd, &[])
                        .to_string_lossy(),
                )?
            };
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
                c.disabled_conversations.retain(|id| id != &conversation_id);
                Ok(())
            })?;
            json!({"bound":true,"conversationId":conversation_id,"sessionDir":dir,"report":report})
        }
        Command::Unbind { conversation_id } => {
            config::update_config(&config_path, |c| {
                // Keep stable archive identity while disabling future automatic
                // writes; re-enabling must return to the same existing archive.
                if !c.disabled_conversations.contains(&conversation_id) {
                    c.disabled_conversations.push(conversation_id.clone());
                }
                Ok(())
            })?;
            json!({"bound":false})
        }
        Command::Rename {
            session_dir,
            node_id,
            new_title,
        } => {
            let session_dir = c.central_target(&session_dir.to_string_lossy())?;
            json!({"filePath":engine::rename_node(&session_dir,&node_id,&new_title)?})
        }
        Command::Sync { session_dir } => serde_json::to_value(engine::sync_session(
            &c.central_target(&session_dir.to_string_lossy())?,
            &c,
        )?)?,
        Command::RebuildIndex { session_dir } => {
            engine::rebuild_index(&c.central_target(&session_dir.to_string_lossy())?)?;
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
            let migration_required = c
                .conversation_bindings
                .get(&conversation_id)
                .is_some_and(|p| c.central_target(p).is_err());
            let suggested = c
                .conversation_bindings
                .get(&conversation_id)
                .and_then(|value| c.central_target(value).ok())
                .unwrap_or_else(|| c.default_session(&conversation_id, &cwd, &workspace));
            json!({"bound":target.is_some(),"sessionDir":target,"suggestedDir":suggested,"archiveRoot":c.archive_root_path(),"migrationRequired":migration_required,"disabled":c.disabled_conversations.contains(&conversation_id),"configPath":config_path})
        }
        Command::Archive { command } => match command {
            ArchiveCommand::Settings => archive::settings(&config_path)?,
            ArchiveCommand::Preview { root, workspace } => {
                let plan = archive::plan_scoped(&config_path, Some(&root), &workspace)?;
                json!({"summary":archive::summary(&plan),"plan":plan})
            }
            ArchiveCommand::Configure { root } => {
                let plan = archive::plan(&config_path, Some(&root))?;
                if !plan.sessions.is_empty() {
                    bail!("use archive migrate-plan/apply to change an archive root with bindings");
                }
                archive::apply(&plan, &config::app_home().join("backups"), &config_path)?;
                json!({"archiveRoot":plan.archive_root,"configured":true})
            }
            ArchiveCommand::MigratePlan { out, archive_root } => {
                let plan = archive::plan(&config_path, archive_root.as_deref())?;
                if out.exists() {
                    bail!("migration plan output already exists");
                }
                storage::atomic_write(&out, &serde_json::to_vec_pretty(&plan)?)?;
                json!({"plan":out,"planId":plan.plan_id,"sessions":plan.sessions.len(),"sourcesRetained":true})
            }
            ArchiveCommand::MigrateApply { plan, backup_dir } => {
                let bytes = if plan == std::path::Path::new("-") {
                    let mut b = Vec::new();
                    io::stdin().read_to_end(&mut b)?;
                    b
                } else {
                    std::fs::read(plan)?
                };
                let plan: archive::MigrationPlan = serde_json::from_slice(&bytes)?;
                archive::apply(&plan, &backup_dir, &config_path)?
            }
        },
        Command::SourceTarget {
            session_dir,
            node_id,
        } => {
            let mut result = serde_json::to_value(branchlearn::navigation::target(
                &session_dir,
                &node_id,
                &c.answer_capture_mode,
            )?)?;
            result["navigation"] = json!({"conversationSwitch":true,"exactPosition":false,
                "reason":"requires-native-helper-receipt","nativeHelper":cfg!(windows),
                "stepBridge":"sidecar.ui.navigateToStep","receipt":"native-scroll-highlight",
                "bridge":"sidecar.ui.toggleConversation","options":{"openSidePanel":false}});
            result
        }
        Command::OpenNote {
            session_dir,
            node_id,
            dry_run,
        } => {
            let session = c.central_target(&session_dir.to_string_lossy())?;
            branchlearn::desktop::obsidian_note(
                &session,
                &node_id,
                &c.archive_root_path(),
                dry_run,
            )?
        }
    };
    if let Some(commit) = storage::take_diagnostic_commit() {
        output["diagnosticCommit"] = serde_json::to_value(commit)?;
    }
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
        if let Some(commit) = storage::take_diagnostic_commit() {
            if let Ok(json) = serde_json::to_string(&commit) {
                storage::log(&config::app_home(), &format!("diagnostic_commit {json}"));
            }
        }
        println!("{{}}");
        return;
    }
    if let Err(e) = run(Cli::parse()) {
        eprintln!("branchlearn: {e:#}");
        std::process::exit(1);
    }
}
