//! Updates only the glass background texture. The layered overlay must be
//! excluded from the sampled desktop before any live frame can be acquired.
#[cfg(test)]
mod tests;

use super::bitmap::Bitmap;
use std::time::{Duration, Instant};
use windows::{
    core::{Error, Interface, Result},
    Wdk::System::SystemServices::RtlGetVersion,
    Win32::{
        Foundation::{E_FAIL, HWND, RECT},
        Graphics::{
            Direct3D11::{ID3D11Device, ID3D11DeviceContext, ID3D11Resource, D3D11_BOX},
            Dwm::DwmFlush,
            Dxgi::{
                Common::DXGI_MODE_ROTATION_IDENTITY, IDXGIDevice, IDXGIOutput1,
                IDXGIOutputDuplication, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
            },
        },
        System::SystemInformation::OSVERSIONINFOW,
        UI::WindowsAndMessaging::{
            GetWindowDisplayAffinity, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
        },
    },
};

/// Scoped to a visible workspace. Disabling the effect restores screenshots.
struct Exclusion(HWND);

impl Exclusion {
    unsafe fn begin(hwnd: HWND) -> Result<Self> {
        // Older Windows builds interpret exclusion as a black rectangle.
        let mut version = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        RtlGetVersion(&mut version).ok()?;
        if version.dwBuildNumber < 19041 {
            return Err(Error::new(
                E_FAIL,
                "实时折射需要 Windows 10 版本 2004 或更高版本",
            ));
        }
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)?;
        let exclusion = Self(hwnd);
        if !exclusion.active() {
            return Err(Error::new(E_FAIL, "Windows 未能将玻璃层从采样中分离"));
        }
        // Commit the exclusion before the first duplication or GDI read.
        DwmFlush()?;
        Ok(exclusion)
    }

    fn active(&self) -> bool {
        let mut flags = 0;
        unsafe {
            GetWindowDisplayAffinity(self.0, &mut flags).is_ok()
                && flags == WDA_EXCLUDEFROMCAPTURE.0
        }
    }
}

impl Drop for Exclusion {
    fn drop(&mut self) {
        unsafe {
            let _ = SetWindowDisplayAffinity(self.0, WDA_NONE);
        }
    }
}

enum Source {
    Dxgi {
        stream: IDXGIOutputDuplication,
        region: D3D11_BOX,
    },
    Gdi {
        buffer: Bitmap,
        next_read: Instant,
    },
}

impl Source {
    unsafe fn dxgi(device: &ID3D11Device, area: RECT) -> Result<Self> {
        let adapter = device.cast::<IDXGIDevice>()?.GetAdapter()?;
        // On hybrid laptops the rendering adapter may not drive the primary
        // monitor. Only copy from a matching, unrotated desktop output.
        for index in 0.. {
            let output = adapter.EnumOutputs(index)?;
            let desc = output.GetDesc()?;
            let bounds = desc.DesktopCoordinates;
            if !desc.AttachedToDesktop.as_bool()
                || desc.Rotation != DXGI_MODE_ROTATION_IDENTITY
                || area.left < bounds.left
                || area.top < bounds.top
                || area.right > bounds.right
                || area.bottom > bounds.bottom
            {
                continue;
            }
            let region = D3D11_BOX {
                left: (area.left - bounds.left) as u32,
                top: (area.top - bounds.top) as u32,
                right: (area.right - bounds.left) as u32,
                bottom: (area.bottom - bounds.top) as u32,
                front: 0,
                back: 1,
            };
            let stream = output.cast::<IDXGIOutput1>()?.DuplicateOutput(device)?;
            return Ok(Self::Dxgi { stream, region });
        }
        Err(Error::from(E_FAIL))
    }

    fn gdi(area: RECT) -> Result<Self> {
        Ok(Self::Gdi {
            buffer: Bitmap::new(area.right - area.left, area.bottom - area.top)?,
            next_read: Instant::now(),
        })
    }

    unsafe fn copy(
        &mut self,
        area: RECT,
        ctx: &ID3D11DeviceContext,
        dest: &ID3D11Resource,
    ) -> Result<bool> {
        match self {
            Self::Dxgi { stream, region } => {
                let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut resource = None;
                if let Err(e) = stream.AcquireNextFrame(0, &mut info, &mut resource) {
                    if e.code() == DXGI_ERROR_WAIT_TIMEOUT {
                        return Ok(false);
                    }
                    return Err(e);
                }
                // Every successful acquisition requires exactly one ReleaseFrame,
                // including pointer-only frames and interface failures.
                let copied = if info.LastPresentTime == 0 {
                    Ok(false)
                } else {
                    resource
                        .ok_or_else(|| Error::from(E_FAIL))
                        .and_then(|surface| surface.cast::<ID3D11Resource>())
                        .map(|texture| {
                            ctx.CopySubresourceRegion(dest, 0, 0, 0, 0, &texture, 0, Some(region));
                            true
                        })
                };
                stream.ReleaseFrame()?;
                copied
            }
            Self::Gdi { buffer, next_read } => {
                // Bound CPU copies when the GPU cannot duplicate this display.
                let now = Instant::now();
                if now < *next_read {
                    return Ok(false);
                }
                *next_read = now + Duration::from_millis(50);
                buffer.capture(area)?;
                let stride = (area.right - area.left) as u32 * 4;
                ctx.UpdateSubresource(dest, 0, None, buffer.pixels().as_ptr().cast(), stride, 0);
                Ok(true)
            }
        }
    }
}

pub(super) struct LiveBackdrop {
    source: Source,
    exclusion: Exclusion,
    area: RECT,
    context: ID3D11DeviceContext,
    background: ID3D11Resource,
}

impl LiveBackdrop {
    pub(super) fn start(window: HWND, area: RECT, background: ID3D11Resource) -> Result<Self> {
        unsafe {
            let exclusion = Exclusion::begin(window)?;
            let device = background.GetDevice()?;
            let source = Source::dxgi(&device, area).or_else(|_| Source::gdi(area))?;
            let context = device.GetImmediateContext()?;
            Ok(Self {
                source,
                exclusion,
                area,
                context,
                background,
            })
        }
    }

    pub(super) fn refresh(&mut self) -> Result<bool> {
        if !self.exclusion.active() {
            return Err(Error::from(E_FAIL));
        }
        unsafe {
            match self.source.copy(self.area, &self.context, &self.background) {
                Err(_) if matches!(self.source, Source::Dxgi { .. }) => {
                    // Display changes can invalidate the DXGI stream mid-session.
                    self.source = Source::gdi(self.area)?;
                    self.source.copy(self.area, &self.context, &self.background)
                }
                result => result,
            }
        }
    }
}
