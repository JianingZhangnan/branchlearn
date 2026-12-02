use crate::Result;
use anyhow::{bail, Context};
use std::{
    path::Path,
    process::{Command, Stdio},
};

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
