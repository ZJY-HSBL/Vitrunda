//! Opt-in desktop test. Two small windows model a changing wallpaper and
//! an opaque overlay. The glass shader must see only the wallpaper.
use super::super::{gpu::Pipeline, tiles::Tiles};
use super::{Bitmap, LiveBackdrop, Source};
use crate::layout::{Grid, Point};
use std::time::{Duration, Instant};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Dwm::DwmFlush,
        UI::WindowsAndMessaging::*,
    },
};

const AREA: RECT = RECT {
    left: 410,
    top: 320,
    right: 538,
    bottom: 448,
};
const CENTER: usize = 64 * 128 + 64;

struct Swatch(HWND, Bitmap);

impl Swatch {
    unsafe fn new(color: u32) -> Result<Self> {
        let pixels = Bitmap::new(128, 128)?;
        let window = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("STATIC"),
            None,
            WS_POPUP,
            AREA.left,
            AREA.top,
            128,
            128,
            None,
            None,
            None,
            None,
        )?;
        let mut swatch = Self(window, pixels);
        swatch.paint(color)?;
        let _ = ShowWindow(window, SW_SHOWNA);
        Ok(swatch)
    }

    fn paint(&mut self, color: u32) -> Result<()> {
        self.1.pixels().fill(color);
        self.1.present(self.0, AREA)
    }
}

impl Drop for Swatch {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

unsafe fn check_overlay(buffer: &mut Bitmap, overlay: HWND) -> Result<()> {
    DwmFlush()?;
    DwmFlush()?;
    let mut flags = 0;
    GetWindowDisplayAffinity(overlay, &mut flags)?;
    assert_eq!(flags, WDA_NONE.0);
    buffer.capture(AREA)?;
    let pixel = buffer.pixels()[CENTER];
    assert!(
        (pixel >> 8) & 255 > 180 && pixel & 255 < 60 && (pixel >> 16) & 255 < 60,
        "overlay must be green"
    );
    Ok(())
}

#[test]
#[ignore = "Requires an interactive Windows desktop, D3D11, and capture exclusion"]
fn live_refraction() -> Result<()> {
    unsafe {
        let _ = SetProcessDPIAware();
        let pipeline = Pipeline::new(214)?;
        let grid = Grid {
            width: 128,
            height: 128,
            dpi: 96,
        };
        let tiles = Tiles::new(grid, [Point(40, 34)]);
        let blank = vec![0; 128 * 128];
        let frame = pipeline.prepare(grid, &blank, &blank, &tiles)?;
        let mut output = Bitmap::new(128, 128)?;
        let mut wallpaper = Swatch::new(0xff000000)?;
        let overlay = Swatch::new(0xff00ff00)?;
        check_overlay(&mut output, overlay.0)?;

        for force_gdi in [false, true] {
            let mut live = LiveBackdrop::start(overlay.0, AREA, frame.background()?)?;
            if force_gdi {
                live.source = Source::gdi(AREA)?;
            }
            let dxgi = matches!(live.source, Source::Dxgi { .. });
            for (color, shift) in [(0xffff0000, 16), (0xff0000ff, 0)] {
                wallpaper.paint(color)?;
                let deadline = Instant::now() + Duration::from_secs(2);
                let mut pixel = 0u32;
                loop {
                    DwmFlush()?;
                    if live.refresh()? {
                        pipeline.draw(&frame, &mut output, 1., Point(-100, -100))?;
                        pixel = output.pixels()[CENTER];
                        if (pixel >> shift) & 255u32 > 150
                            && (pixel >> 8) & 255 < 80
                            && (pixel >> (16 - shift)) & 255u32 < 80
                        {
                            break;
                        }
                    }
                    assert!(
                        Instant::now() < deadline,
                        "expected {color:08x}, got {pixel:08x}, DXGI={dxgi}"
                    );
                }
                println!("DXGI={dxgi}, wallpaper {color:08x}, glass {pixel:08x}");
            }
            assert_eq!(dxgi, matches!(live.source, Source::Dxgi { .. }));
            drop(live);
            check_overlay(&mut output, overlay.0)?;
        }
        Ok(())
    }
}
