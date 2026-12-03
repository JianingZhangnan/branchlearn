use crate::Result;
use anyhow::{bail, Context};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
pub fn obsidian_config_path() -> PathBuf {
    if let Some(path) = std::env::var_os("BRANCHLEARN_OBSIDIAN_CONFIG") {
        return PathBuf::from(path);
    }
    #[cfg(windows)]
    {
        PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
            .join("obsidian/obsidian.json")
    }
    #[cfg(target_os = "macos")]
    {
        crate::config::home_dir().join("Library/Application Support/obsidian/obsidian.json")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| crate::config::home_dir().join(".config"))
            .join("obsidian/obsidian.json")
    }
}
pub fn obsidian_note(
    session: &Path,
    node_id: &str,
    archive_root: &Path,
    dry_run: bool,
) -> Result<serde_json::Value> {
    use crate::core::{storage, tree};
    if !session.is_dir() || !session.join(".branchlearn/state.json").is_file() {
        bail!("archive session unavailable");
    }
    let _lock = storage::FileLock::acquire(&session.join(".branchlearn/lock"))?;
    storage::recover_transaction(session)?;
    let state = storage::load_state(session)?;
    if !state.nodes.contains_key(node_id) {
        bail!("archive node not found");
    }
    let file = tree::resolve_frontmatter_file(session, node_id)?
        .context("current Markdown file unavailable")?;
    if !crate::config::path_under(&file, session)
        || !crate::config::path_under(session, archive_root)
    {
        bail!("note must remain inside the central archive");
    }
    let registration_message=format!("请先在 Obsidian 中通过“打开本地仓库 / Open folder as vault”将中央归档目录 {} 打开为独立仓库；原有仓库保持不变。",archive_root.display());
    let registry: serde_json::Value = std::fs::read(obsidian_config_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let registered = registry["vaults"]
        .as_object()
        .and_then(|vaults| {
            vaults.values().find_map(|vault| {
                let path = PathBuf::from(vault["path"].as_str()?);
                same_file::is_same_file(&path, archive_root)
                    .ok()
                    .filter(|same| *same)
                    .map(|_| path)
            })
        })
        .context(registration_message)?;
    let physical_root = archive_root.canonicalize()?;
    let physical_file = file.canonicalize()?;
    let relative = physical_file
        .strip_prefix(&physical_root)
        .context("central note path could not be resolved")?;
    let target = registered.join(relative);
    let mut spelling = target
        .to_str()
        .context("Markdown path is not valid UTF-8")?
        .replace('\\', "/");
    if let Some(unc) = spelling.strip_prefix("//?/UNC/") {
        spelling = format!("//{unc}");
    } else if let Some(path) = spelling.strip_prefix("//?/") {
        spelling = path.to_owned();
    }
    let encoded = spelling
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect::<String>();
    let uri = format!("obsidian://open?path={encoded}");
    if !dry_run {
        open_uri(&uri)?;
    }
    Ok(
        serde_json::json!({"dispatched":!dry_run,"filePath":target,"uri":uri,"archiveRoot":archive_root}),
    )
}

fn spawn(mut command: Command) -> Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("desktop launcher could not start")?;
    Ok(())
}
pub fn reveal_file(file: &Path) -> Result<()> {
    #[cfg(windows)]
    let mut command = Command::new("explorer.exe");
    #[cfg(windows)]
    command.arg(format!("/select,{}", file.display()));
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(target_os = "macos")]
    command.arg("-R").arg(file);
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = Command::new("xdg-open");
    #[cfg(all(unix, not(target_os = "macos")))]
    command.arg(file.parent().context("file has no parent")?);
    spawn(command)
}
pub fn open_uri(uri: &str) -> Result<()> {
    if uri.contains('\0') {
        bail!("invalid URI");
    }
    #[cfg(windows)]
    {
        windows::open(uri)
    }
    #[cfg(target_os = "macos")]
    {
        let mut command = Command::new("open");
        command.arg(uri);
        spawn(command)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut command = Command::new("xdg-open");
        command.arg(uri);
        spawn(command)
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{FreeLibrary, HMODULE},
        System::{
            Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE},
            LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
        },
        UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW},
    };
    type RawProc = unsafe extern "system" fn() -> isize;
    type Initialize = unsafe extern "system" fn(*const c_void, u32) -> i32;
    type Uninitialize = unsafe extern "system" fn();
    type Execute = unsafe extern "system" fn(*mut SHELLEXECUTEINFOW) -> i32;
    struct Module(HMODULE);
    impl Module {
        fn load(name: &str) -> Result<Self> {
            let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
            // Load only OS libraries from System32, and only on an explicit open
            // action. Hook startup does not load Shell/COM libraries.
            let handle =
                unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
            if handle.is_null() {
                return Err(std::io::Error::last_os_error())
                    .context("Windows URI library unavailable");
            }
            Ok(Self(handle))
        }
        fn symbol(&self, name: &[u8]) -> Result<RawProc> {
            // The module outlives all uses of its typed function pointers below.
            unsafe { GetProcAddress(self.0, name.as_ptr()) }
                .context("Windows URI dispatch API unavailable")
        }
    }
    impl Drop for Module {
        fn drop(&mut self) {
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }
    struct Apartment(Uninitialize);
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                (self.0)();
            }
        }
    }
    pub fn open(uri: &str) -> Result<()> {
        let shell = Module::load("shell32.dll")?;
        let ole = Module::load("ole32.dll")?;
        // These exact Windows API signatures use the platform system ABI.
        let initialize: Initialize =
            unsafe { std::mem::transmute::<RawProc, Initialize>(ole.symbol(b"CoInitializeEx\0")?) };
        let uninitialize: Uninitialize = unsafe {
            std::mem::transmute::<RawProc, Uninitialize>(ole.symbol(b"CoUninitialize\0")?)
        };
        let execute: Execute =
            unsafe { std::mem::transmute::<RawProc, Execute>(shell.symbol(b"ShellExecuteExW\0")?) };
        let file: Vec<u16> = uri.encode_utf16().chain(Some(0)).collect();
        let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
        let result = unsafe {
            initialize(
                null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        if result < 0 {
            bail!("Windows URI dispatcher initialization failed: {result:#x}");
        }
        let _apartment = Apartment(uninitialize);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            nShow: 1,
            ..Default::default()
        };
        // NOASYNC completes dispatch before this command exits its COM apartment.
        // ShellExecute's result, rather than Explorer process creation, decides success.
        if unsafe { execute(&mut info) } == 0 {
            return Err(std::io::Error::last_os_error())
                .context("Windows could not dispatch the Obsidian URI");
        }
        Ok(())
    }
}
