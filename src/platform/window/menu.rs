use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{HWND, POINT},
        UI::WindowsAndMessaging::*,
    },
};

pub enum Command {
    Toggle,
    Refresh,
    ToggleLive,
    Reset,
    Quit,
}
struct Menu(HMENU);
impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

pub unsafe fn show(owner: HWND, opening: bool, live: bool) -> Result<Option<Command>> {
    let menu = Menu(CreatePopupMenu()?);
    let label = if opening {
        w!("展开桌面")
    } else {
        w!("收起桌面")
    };
    AppendMenuW(menu.0, MF_STRING, 1, label)?;
    let checked = if live { MF_CHECKED } else { MF_UNCHECKED };
    AppendMenuW(
        menu.0,
        MF_STRING | checked,
        5,
        w!("实时折射（截图时请关闭）"),
    )?;
    AppendMenuW(menu.0, MF_STRING, 2, w!("刷新图标"))?;
    AppendMenuW(menu.0, MF_STRING, 3, w!("恢复原始排列"))?;
    AppendMenuW(menu.0, MF_SEPARATOR, 0, None)?;
    AppendMenuW(menu.0, MF_STRING, 4, w!("退出并恢复桌面"))?;
    let mut cursor = POINT::default();
    GetCursorPos(&mut cursor)?;
    let _ = SetForegroundWindow(owner);
    let selected = TrackPopupMenu(
        menu.0,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        cursor.x,
        cursor.y,
        0,
        owner,
        None,
    );
    Ok(match selected.0 {
        1 => Some(Command::Toggle),
        2 => Some(Command::Refresh),
        3 => Some(Command::Reset),
        4 => Some(Command::Quit),
        5 => Some(Command::ToggleLive),
        _ => None,
    })
}
