use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[cfg(windows)]
#[path = "../native_picker.rs"]
mod native_picker;
#[cfg(windows)]
#[path = "../native_windows.rs"]
mod native_windows;

#[derive(Parser)]
#[command(about = "BranchLearn native Windows timeline helper", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Case-pinned repair for the old cross-process picker timeout. Read-only unless --apply.
    RecoverPickerOwner {
        #[arg(long)]
        receipt: PathBuf,
        #[arg(long)]
        apply: bool,
    },
    /// Native Windows directory dialog; does not initialize navigation/UIA.
    PickFolder {
        #[arg(long)]
        initial: Option<PathBuf>,
    },
    /// Read-only, scoped to one explicitly selected AGY window.
    Probe {
        #[arg(long)]
        hwnd: usize,
    },
    /// Authenticated sidecar child protocol; never accepts a client turn index.
    Run {
        session_dir: PathBuf,
        node_id: String,
        #[arg(long)]
        owner: String,
        #[arg(long)]
        request: String,
    },
}
fn main() {
    let cli = Cli::parse();
    #[cfg(windows)]
    let result = match cli.command {
        Command::RecoverPickerOwner { receipt, apply } => {
            native_windows::recover_picker_owner(&receipt, apply)
        }
        Command::PickFolder { initial } => native_picker::pick(initial.as_deref()),
        Command::Probe { hwnd } => native_windows::probe(hwnd),
        Command::Run {
            session_dir,
            node_id,
            owner,
            request,
        } => native_windows::run(&session_dir, &node_id, &owner, &request),
    };
    #[cfg(not(windows))]
    let result: anyhow::Result<()> = {
        let _ = cli;
        Err(anyhow::anyhow!(
            "native timeline navigation requires Windows"
        ))
    };
    if let Err(error) = result {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}
