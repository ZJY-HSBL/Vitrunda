use std::mem::size_of;
use windows::{
    core::{w, Interface, Result, PCSTR, PCWSTR, VARIANT},
    Win32::{
        Foundation::*,
        System::{
            Com::*,
            Ole::{OleInitialize, OleUninitialize},
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};

pub struct Apartment;
impl Apartment {
    pub unsafe fn start() -> Result<Self> {
        OleInitialize(None)?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            OleUninitialize();
        }
    }
}

pub struct Item {
    pub pos: POINT,
    pub name: String,
    pub key: String,
    pub icon: HICON,
    pub shell: IShellItem,
}
impl Drop for Item {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyIcon(self.icon);
        }
    }
}

unsafe fn view() -> Result<IShellView> {
    let shell: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let mut id = 0;
    let dispatch = shell.FindWindowSW(
        &VARIANT::from(0i32),
        &VARIANT::default(),
        SWC_DESKTOP,
        &mut id,
        SWFO_NEEDDISPATCH,
    )?;
    let provider: IServiceProvider = dispatch.cast()?;
    let browser: IShellBrowser = provider.QueryService(&SID_STopLevelBrowser)?;
    browser.QueryActiveShellView()
}
pub unsafe fn list() -> Result<HWND> {
    let host = view()?.GetWindow()?;
    FindWindowExW(host, None, w!("SysListView32"), None)
}
unsafe fn name(obj: &IShellItem, kind: SIGDN) -> Result<String> {
    let s = obj.GetDisplayName(kind)?;
    let text = s.to_string();
    CoTaskMemFree(Some(s.0.cast()));
    Ok(text?)
}
pub unsafe fn read() -> Result<Vec<Item>> {
    let folder: IFolderView = view()?.cast()?;
    let parent: IShellFolder = folder.GetFolder()?;
    let mut items = Vec::new();
    for i in 0..folder.ItemCount(SVGIO_ALLVIEW)? {
        let pidl = folder.Item(i)?;
        let pos = folder.GetItemPosition(pidl);
        let item: Result<IShellItem> = SHCreateItemWithParent(None, &parent, pidl);
        CoTaskMemFree(Some(pidl.cast()));
        let pos = pos?;
        let shell = item?;
        let name_str = name(&shell, SIGDN_NORMALDISPLAY)?;
        let key = name(&shell, SIGDN_DESKTOPABSOLUTEPARSING)?;
        let full = SHGetIDListFromObject(&shell)?;
        let mut info = SHFILEINFOW::default();
        SHGetFileInfoW(
            PCWSTR(full.cast()),
            Default::default(),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON | SHGFI_ADDOVERLAYS,
        );
        CoTaskMemFree(Some(full.cast()));
        items.push(Item {
            pos,
            name: name_str,
            key,
            icon: info.hIcon,
            shell,
        });
    }
    Ok(items)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Open,
    Menu,
}

pub unsafe fn invoke(hwnd: HWND, obj: &IShellItem, action: Action) -> Result<()> {
    let context = action == Action::Menu;
    let menu: IContextMenu = obj.BindToHandler(None, &BHID_SFUIObject)?;
    let popup = CreatePopupMenu()?;
    let result = menu.QueryContextMenu(
        popup,
        0,
        1,
        0x7fff,
        if context { CMF_NORMAL } else { CMF_DEFAULTONLY },
    );
    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    let action = if context {
        TrackPopupMenu(
            popup,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            None,
        )
        .0 as u32
    } else {
        GetMenuDefaultItem(popup, 0, Default::default())
    };
    let _ = DestroyMenu(popup);
    result?;
    if action > 0 && action <= 0x7fff {
        menu.InvokeCommand(&CMINVOKECOMMANDINFO {
            cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd,
            lpVerb: PCSTR((action - 1) as *const u8),
            nShow: SW_SHOW.0,
            ..Default::default()
        })?;
    }
    Ok(())
}
