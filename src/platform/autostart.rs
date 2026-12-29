use std::{ffi::OsStr, os::windows::ffi::OsStrExt};
use windows::{core::PCWSTR, Win32::System::Registry::*};
pub unsafe fn configure(enabled: bool) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let command = format!("\"{}\" --background", exe.display());
    let mut key = HKEY::default();
    let subkey = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value_name = wide("Vitrunda");

    if RegOpenKeyExW(
        HKEY_CURRENT_USER,
        PCWSTR(subkey.as_ptr()),
        0,
        KEY_SET_VALUE,
        &mut key,
    )
    .is_err()
    {
        return;
    }

    if enabled {
        let data = wide(&command);
        let bytes = std::slice::from_raw_parts(
            data.as_ptr() as *const u8,
            std::mem::size_of_val(data.as_slice()),
        );
        let _ = RegSetValueExW(key, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(bytes));
    } else {
        let _ = RegDeleteValueW(key, PCWSTR(value_name.as_ptr()));
    }

    let _ = RegCloseKey(key);
}

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value).encode_wide().chain(Some(0)).collect()
}
