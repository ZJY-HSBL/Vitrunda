//! A child holds the other end of the pipe. EOF restores Explorer even if
//! the main process terminates without running Drop.
use super::shell;
use std::{
    io::{Read, Write},
    os::windows::{io::AsRawHandle, process::CommandExt},
    process::{Child, Command, Stdio},
    time::Duration,
};
use windows::{
    core::{Error, Result},
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
};

const CREATE_NO_WINDOW: u32 = 0x08000000;
unsafe fn set_visible(h: HWND, show: bool) -> bool {
    let _ = ShowWindowAsync(h, if show { SW_SHOWNA } else { SW_HIDE });
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        if IsWindowVisible(h).as_bool() == show {
            return true;
        }
    }
    false
}
pub struct Guard {
    child: Child,
    hwnd: HWND,
}
impl Guard {
    pub fn process(&self) -> HANDLE {
        HANDLE(self.child.as_raw_handle())
    }
    pub unsafe fn owns_hidden_list(&self) -> bool {
        IsWindow(self.hwnd).as_bool() && !IsWindowVisible(self.hwnd).as_bool()
    }
    pub unsafe fn start() -> Result<Option<Self>> {
        let h = shell::list()?;
        if !IsWindowVisible(h).as_bool() {
            return Ok(None);
        }
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--restore-desktop")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        // Both processes must agree on the same Explorer list before we hide it.
        let mut ack = [0; std::mem::size_of::<usize>()];
        child
            .stdout
            .take()
            .ok_or_else(|| Error::new(E_FAIL, "恢复进程未提供确认管道"))?
            .read_exact(&mut ack)?;
        let guard = Self { child, hwnd: h };
        if usize::from_le_bytes(ack) != h.0 as usize || !set_visible(h, false) {
            return Err(Error::new(E_FAIL, "无法安全隐藏桌面图标"));
        }
        Ok(Some(guard))
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
        unsafe {
            if !IsWindowVisible(self.hwnd).as_bool() && shell::list().ok() == Some(self.hwnd) {
                set_visible(self.hwnd, true);
            }
        }
    }
}
pub unsafe fn watch() -> Result<()> {
    let _ole = shell::Apartment::start()?;
    let h = shell::list()?;
    if !IsWindowVisible(h).as_bool() {
        return Ok(());
    }
    let mut out = std::io::stdout().lock();
    out.write_all(&(h.0 as usize).to_le_bytes())?;
    out.flush()?;
    let _ = std::io::stdin().read(&mut [0]);
    if shell::list().ok() == Some(h) && !IsWindowVisible(h).as_bool() {
        set_visible(h, true);
    }
    Ok(())
}
