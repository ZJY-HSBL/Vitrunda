//! Ownership of a top-down, premultiplied BGRA surface selected into a memory DC.
use std::{mem::size_of, ptr::NonNull};
use windows::{
    core::{Error, Result},
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
};

pub struct Bitmap {
    dc: HDC,
    handle: HBITMAP,
    previous: HGDIOBJ,
    bits: NonNull<u32>,
    width: i32,
    height: i32,
}

impl Bitmap {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        if width <= 0 || height <= 0 {
            return Err(Error::from(E_INVALIDARG));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_win32());
            }
            let mut raw = std::ptr::null_mut();
            let handle = match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut raw, None, 0) {
                Ok(handle) => handle,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let previous = SelectObject(dc, handle);
            if previous.is_invalid() || raw.is_null() {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(handle);
                return Err(Error::new(E_FAIL, "无法创建绘图表面"));
            }
            // A successful CreateDIBSection owns this mapping until DeleteObject.
            Ok(Self {
                dc,
                handle,
                previous,
                bits: NonNull::new_unchecked(raw.cast()),
                width,
                height,
            })
        }
    }

    pub fn dc(&self) -> HDC {
        self.dc
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        // Flush queued GDI commands before granting exclusive CPU access.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(
                self.bits.as_ptr(),
                self.width as usize * self.height as usize,
            )
        }
    }

    pub fn capture(&mut self, area: RECT) -> Result<()> {
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return Err(Error::from_win32());
            }
            let result = BitBlt(
                self.dc,
                0,
                0,
                self.width,
                self.height,
                screen,
                area.left,
                area.top,
                SRCCOPY,
            );
            ReleaseDC(None, screen);
            result
        }
    }

    pub fn present(&self, window: HWND, area: RECT) -> Result<()> {
        let origin = POINT {
            x: area.left,
            y: area.top,
        };
        let size = SIZE {
            cx: self.width,
            cy: self.height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                window,
                None,
                Some(&origin),
                Some(&size),
                self.dc,
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.handle);
            let _ = DeleteDC(self.dc);
        }
    }
}
