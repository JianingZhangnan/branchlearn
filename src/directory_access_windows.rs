//! Read-only directory creation-rights check for the effective Windows token.
//! A backup-semantics directory handle alone can bypass an administrator's
//! DACL; AccessCheck must independently grant both child-creation rights.
use std::{
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
};
use windows::{
    core::{Result, BOOL},
    Win32::{
        Foundation::{CloseHandle, LocalFree, ERROR_NO_TOKEN, HANDLE, HLOCAL},
        Security::{
            AccessCheck,
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            DuplicateToken, SecurityImpersonation, DACL_SECURITY_INFORMATION, GENERIC_MAPPING,
            GROUP_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PRIVILEGE_SET,
            PSECURITY_DESCRIPTOR, TOKEN_DUPLICATE, TOKEN_QUERY,
        },
        Storage::FileSystem::{
            FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_ALL_ACCESS, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
        },
        System::Threading::{
            GetCurrentProcess, GetCurrentThread, OpenProcessToken, OpenThreadToken,
        },
    },
};

struct Token(HANDLE);
impl Drop for Token {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
struct Descriptor(PSECURITY_DESCRIPTOR);
impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0 .0)));
        }
    }
}

pub(super) fn writable(path: &Path) -> Result<bool> {
    // Keep this exact directory open while reading its descriptor. No probe,
    // create, ACL mutation, token privilege change or impersonation occurs.
    let file = std::fs::OpenOptions::new()
        .access_mode(0x0002_0000 | FILE_ADD_FILE.0 | FILE_ADD_SUBDIRECTORY.0) // READ_CONTROL
        .share_mode(7)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)?;
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    unsafe {
        GetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            None,
            None,
            None,
            None,
            Some(&mut descriptor),
        )
        .ok()?;
    }
    let descriptor = Descriptor(descriptor);
    let mut token = HANDLE::default();
    match unsafe {
        OpenThreadToken(
            GetCurrentThread(),
            TOKEN_QUERY | TOKEN_DUPLICATE,
            true,
            &mut token,
        )
    } {
        Ok(()) => {}
        Err(error) if error.code() == ERROR_NO_TOKEN.to_hresult() => unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY | TOKEN_DUPLICATE,
                &mut token,
            )?;
        },
        Err(error) => return Err(error),
    }
    let token = Token(token);
    let mut effective = HANDLE::default();
    unsafe {
        DuplicateToken(token.0, SecurityImpersonation, &mut effective)?;
    }
    let effective = Token(effective);
    let mapping = GENERIC_MAPPING {
        GenericRead: FILE_GENERIC_READ.0,
        GenericWrite: FILE_GENERIC_WRITE.0,
        GenericExecute: FILE_GENERIC_EXECUTE.0,
        GenericAll: FILE_ALL_ACCESS.0,
    };
    let desired = FILE_ADD_FILE.0 | FILE_ADD_SUBDIRECTORY.0;
    // These two specific rights use the DACL, not backup/restore privileges.
    // Any API/descriptor/token/buffer failure is conservatively rejected.
    let mut privileges = PRIVILEGE_SET::default();
    let mut size = std::mem::size_of::<PRIVILEGE_SET>() as u32;
    let mut granted = 0;
    let mut allowed = BOOL::default();
    unsafe {
        AccessCheck(
            descriptor.0,
            effective.0,
            desired,
            &mapping,
            Some(&mut privileges),
            &mut size,
            &mut granted,
            &mut allowed,
        )?;
    }
    Ok(allowed.as_bool() && granted & desired == desired)
}
