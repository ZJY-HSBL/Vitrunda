//! Win32 callbacks can re-enter during COM calls. The callback owns no app
//! state. The message loop routes queued input and timers to the controller.
use windows::{
    core::{w, Error, Result, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
};
const CLASS_NAME: PCWSTR = w!("VitrundaWindowClass");
const OVERLAY_TITLE: PCWSTR = w!("VitrundaOverlay");
const HOT_TITLE: PCWSTR = w!("VitrundaHotCorner");

pub struct Windows {
    pub overlay: HWND,
    pub hot: HWND,
    corner: i32,
}

impl Windows {
    pub unsafe fn activate_existing() -> Result<bool> {
        if let Ok(existing) = FindWindowW(CLASS_NAME, OVERLAY_TITLE) {
            PostMessageW(existing, WM_APP, WPARAM(0), LPARAM(0))?;
            return Ok(true);
        }
        Ok(false)
    }

    pub unsafe fn create(size: i32) -> Result<Self> {
        let instance = GetModuleHandleW(None)?;
        register_window_class(instance.into())?;
        let corner = size.clamp(8, 128);
        let x = GetSystemMetrics(SM_CXSCREEN) - corner;
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
        let overlay = CreateWindowExW(
            style,
            CLASS_NAME,
            OVERLAY_TITLE,
            WS_POPUP,
            x,
            0,
            corner,
            corner,
            None,
            None,
            instance,
            None,
        )?;
        // Keep the corner above the glass even when the overlay is activated
        // asynchronously or its display affinity changes.
        let hot = CreateWindowExW(
            style | WS_EX_NOACTIVATE,
            CLASS_NAME,
            HOT_TITLE,
            WS_POPUP,
            x,
            0,
            corner,
            corner,
            overlay,
            None,
            instance,
            None,
        )?;
        let pair = Self {
            overlay,
            hot,
            corner,
        };
        SetLayeredWindowAttributes(hot, COLORREF(0), 1, LWA_ALPHA)?;
        Ok(pair)
    }

    pub unsafe fn raise_corner(&self) -> Result<()> {
        SetWindowPos(
            self.hot,
            HWND_TOPMOST,
            GetSystemMetrics(SM_CXSCREEN) - self.corner,
            0,
            self.corner,
            self.corner,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    }
}

impl Drop for Windows {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hot);
            let _ = DestroyWindow(self.overlay);
        }
    }
}

pub fn work_area() -> Result<RECT> {
    let mut area = RECT::default();
    unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(std::ptr::addr_of_mut!(area).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default(),
        )?;
    }
    Ok(area)
}

unsafe fn register_window_class(instance: HINSTANCE) -> Result<()> {
    let class = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err(Error::from_win32());
    }
    Ok(())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let _ = BeginPaint(hwnd, &mut paint);
            let _ = EndPaint(hwnd, &paint);
        }
        WM_DESTROY => PostQuitMessage(0),
        WM_CAPTURECHANGED => {
            let _ = PostMessageW(hwnd, CAPTURE_LOST, WPARAM(0), LPARAM(0));
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}
pub const CAPTURE_LOST: u32 = WM_APP + 1;

// Wait on the recovery process and the queue together. No timer runs while idle.
// Sent messages can run callbacks without leaving a queued message to retrieve.
pub unsafe fn next_message(process: Option<HANDLE>) -> Result<Option<MSG>> {
    let mut msg = MSG::default();
    loop {
        let ready = MsgWaitForMultipleObjectsEx(
            Some(process.as_slice()),
            u32::MAX,
            QS_ALLINPUT,
            MWMO_INPUTAVAILABLE,
        );
        if ready == WAIT_FAILED {
            return Err(Error::from_win32());
        }
        if process.is_some() && ready == WAIT_OBJECT_0 {
            return Ok(None);
        }
        if PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            return Ok((msg.message != WM_QUIT).then_some(msg));
        }
    }
}
