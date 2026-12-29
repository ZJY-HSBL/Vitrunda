#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod animation;
#[cfg(any(windows, test))]
mod config;
#[cfg(any(windows, test))]
mod layout;

#[cfg(windows)]
mod platform;

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--restore-desktop")) {
        return platform::watch();
    }
    let result = platform::run();
    if let Err(e) = &result {
        use windows::{
            core::{w, HSTRING},
            Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR},
        };
        unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(format!("Vitrunda 运行失败：{e}")),
                w!("Vitrunda"),
                MB_ICONERROR,
            );
        }
    }
    result
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Vitrunda currently targets Windows 10/11 only.");
}
