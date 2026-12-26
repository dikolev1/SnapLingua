//! Per-user Windows sign-in preference. The Run entry is the source of truth.
use crate::wide;
use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
use windows_sys::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "SnapLingua";
pub const FLAG: &str = "--startup";

fn command(path: &std::path::Path) -> Vec<u16> {
    let mut value = vec![b'"' as u16];
    value.extend(path.as_os_str().encode_wide());
    value.extend(wide(&format!("\" {FLAG}")));
    value
}

pub fn enabled() -> bool {
    let Ok(path) = std::env::current_exe() else {
        return false;
    };
    let expected = command(&path);
    let mut actual = vec![0u16; expected.len()];
    let mut bytes = (actual.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide(NAME).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            actual.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    status == ERROR_SUCCESS && actual == expected
}

pub fn toggle() -> Result<(), &'static str> {
    let key = wide(RUN);
    let name = wide(NAME);
    let status = if enabled() {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
    } else {
        let exe = std::env::current_exe().map_err(|_| "Cannot locate SnapLingua.exe")?;
        let value = command(&exe);
        if value.len() > 260 {
            return Err("Move SnapLingua to a shorter path first.");
        }
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                (value.len() * 2) as u32,
            )
        }
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err("Windows could not change the startup setting.")
    }
}

#[test]
fn quoted_startup_path() {
    let path = std::path::Path::new(r"C:\Программы\My Apps\SnapLingua.exe");
    assert_eq!(
        command(path),
        wide(r#""C:\Программы\My Apps\SnapLingua.exe" --startup"#)
    );
}
