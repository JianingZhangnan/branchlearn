//! One-case repair for the pre-1.1 cross-process picker timeout. Normal builds
//! have no recovery authority. QA's private build pins one receipt's SHA-256;
//! the receipt contains no executable instructions and expires automatically.
use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use windows::core::BOOL;
use windows::Win32::{
    Foundation::LPARAM,
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    },
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Receipt {
    hwnd: usize,
    pid: u32,
    process_created: u64,
    executable_path: String,
    executable_sha256: String,
    conversation_id: String,
    window_title: String,
    expires_at_ms: u64,
}

fn no_picker_process() -> Result<()> {
    let snapshot = Process(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)? });
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe { Process32FirstW(snapshot.0, &mut entry)? };
    loop {
        let len = entry
            .szExeFile
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
        ensure!(
            entry.th32ProcessID == std::process::id()
                || !name.eq_ignore_ascii_case("branchlearn-native.exe"),
            "another native helper is active; recovery refused"
        );
        match unsafe { Process32NextW(snapshot.0, &mut entry) } {
            Ok(()) => {}
            Err(e) if e.code().0 as u32 == 0x80070012 => break,
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> BOOL {
    // Synchronous EnumWindows callback; the Vec remains live for this call.
    unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(hwnd);
    BOOL(1)
}

fn check(uia: &Uia, receipt: &Receipt) -> Result<()> {
    uia.identity.check(true)?;
    ensure!(
        uia.identity.pid == receipt.pid && uia.identity.created == receipt.process_created,
        "affected process identity does not match"
    );
    let hwnd = uia.identity.hwnd;
    ensure!(
        unsafe {
            IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && !IsWindowEnabled(hwnd).as_bool()
        },
        "affected window must be visible and disabled"
    );
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    ensure!(
        now < receipt.expires_at_ms as u128,
        "recovery receipt expired"
    );
    let mut image = vec![0u16; 32768];
    let mut len = image.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            uia.identity.process.0,
            PROCESS_NAME_WIN32,
            PWSTR(image.as_mut_ptr()),
            &mut len,
        )?
    };
    let image = String::from_utf16(&image[..len as usize])?;
    ensure!(
        image.eq_ignore_ascii_case(&receipt.executable_path),
        "affected executable path changed"
    );
    ensure!(
        format!("{:x}", Sha256::digest(std::fs::read(&image)?)) == receipt.executable_sha256,
        "affected executable hash changed"
    );
    let mut title = vec![0u16; 32768];
    let len = unsafe { GetWindowTextW(hwnd, &mut title) };
    ensure!(
        len > 0 && String::from_utf16(&title[..len as usize])? == receipt.window_title,
        "affected window title changed"
    );
    no_picker_process()?;
    let mut windows = Vec::<HWND>::new();
    unsafe {
        EnumWindows(
            Some(collect_window),
            LPARAM(&mut windows as *mut _ as isize),
        )?
    };
    for other in windows {
        ensure!(
            other == hwnd
                || !unsafe { IsWindowVisible(other).as_bool() }
                || unsafe { GetAncestor(other, GA_ROOTOWNER) } != hwnd,
            "an owned window is still visible; recovery refused"
        );
    }
    // Disabled ancestry must not be interpreted as hidden content. Only read
    // native document identity and geometry, never composer values or input.
    let document = uia.document(&receipt.conversation_id)?;
    let r = rect(&document)?;
    ensure!(
        !unsafe { document.CurrentIsOffscreen()? }.as_bool()
            && r.right > r.left
            && r.bottom > r.top,
        "affected native conversation is not visible"
    );
    uia.identity.check(true)?;
    Ok(())
}

pub fn recover_picker_owner(path: &Path, apply: bool) -> Result<()> {
    let pinned = option_env!("BRANCHLEARN_PICKER_RECOVERY_SHA256")
        .filter(|v| v.len() == 64)
        .context("this build has no picker recovery authority")?;
    let bytes = std::fs::read(path)?;
    ensure!(
        format!("{:x}", Sha256::digest(&bytes)) == pinned,
        "receipt does not match this case-pinned build"
    );
    let receipt: Receipt = serde_json::from_slice(&bytes)?;
    let _apartment = Apartment::new()?;
    let uia = Uia::new(HWND(receipt.hwnd as *mut _))?;
    let _lease = WindowLease::acquire(&uia.identity)?;
    check(&uia, &receipt)?;
    if apply {
        // Recheck the full preconditions after the read-only pass, then alter
        // only this exact surviving owner. No focus, input or file changes.
        check(&uia, &receipt)?;
        unsafe {
            let _ = EnableWindow(uia.identity.hwnd, true);
        }
        uia.identity.check(true)?;
        ensure!(
            unsafe { IsWindowEnabled(uia.identity.hwnd).as_bool() },
            "owner did not become enabled"
        );
    }
    emit(
        json!({"recovered":apply,"readOnly":!apply,"hwnd":receipt.hwnd,
        "pid":receipt.pid,"processCreated":receipt.process_created}),
    )
}
