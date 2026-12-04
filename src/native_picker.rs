//! Explicit user-requested Windows folder dialog. Separate from UIA navigation.
use anyhow::{ensure, Context, Result};
use std::{ffi::c_void, path::Path};
use windows::{
    core::{PCWSTR, PWSTR},
    Win32::{
        Foundation::CloseHandle,
        System::{
            Com::{
                CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Shell::{
                FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
                FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, IsWindow},
        },
    },
};
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}
struct ShellString(PWSTR);
impl Drop for ShellString {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0 .0 as *const c_void)) }
    }
}
pub fn pick(initial: Option<&Path>) -> Result<()> {
    let owner = unsafe { GetForegroundWindow() };
    ensure!(
        unsafe { IsWindow(Some(owner)).as_bool() },
        "请先返回 AGY 窗口，再点击浏览。"
    );
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(owner, Some(&mut pid));
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }?;
    let mut image = vec![0u16; 32768];
    let mut length = image.len() as u32;
    let identity = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(image.as_mut_ptr()),
            &mut length,
        )
    };
    unsafe {
        let _ = CloseHandle(process);
    }
    identity?;
    let path = String::from_utf16_lossy(&image[..length as usize]);
    ensure!(
        Path::new(&path)
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("Antigravity.exe")),
        "请先返回 AGY 窗口，再点击浏览。"
    );
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    }
    let _apartment = Apartment;
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }?;
    unsafe {
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR,
        )?;
    }
    let title: Vec<_> = "选择 BranchLearn 归档文件夹"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe {
        dialog.SetTitle(PCWSTR(title.as_ptr()))?;
    }
    if let Some(initial) = initial {
        if let Some(parent) = initial.ancestors().find(|p| p.is_dir()) {
            let wide: Vec<_> = parent
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain(Some(0))
                .collect();
            if let Ok(item) = unsafe {
                SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide.as_ptr()), None)
            } {
                unsafe {
                    dialog.SetFolder(&item)?;
                }
            }
        }
    }
    ensure!(
        unsafe { GetForegroundWindow() } == owner,
        "AGY 窗口已离开前台，请重新点击浏览。"
    );
    // Never make another process modal: terminating this helper must not leave
    // AGY disabled. The foreground identity above still scopes the request.
    match unsafe { dialog.Show(None) } {
        Ok(()) => {}
        Err(e) if e.code().0 as u32 == 0x800704c7 => {
            println!("{}", serde_json::json!({"cancelled":true}));
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    }
    let item = unsafe { dialog.GetResult() }?;
    let name = ShellString(unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }?);
    let path = unsafe { name.0.to_string() }.context("folder path is not valid UTF-16")?;
    println!("{}", serde_json::json!({"cancelled":false,"path":path}));
    Ok(())
}
