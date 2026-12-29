//! GDI clipping for machines without Direct3D 11 or after a graphics device error.
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, SetWindowRgn},
    },
};

pub(super) fn clip(window: HWND, area: RECT, progress: f32) -> Result<()> {
    let width = area.right - area.left;
    let height = area.bottom - area.top;
    unsafe {
        if progress >= 1. {
            let _ = SetWindowRgn(window, None, true);
            return Ok(());
        }
        let w = lerp_i32(1, width, spring_progress(progress));
        let h = lerp_i32(
            1,
            height,
            spring_progress(((progress - 0.035) / 0.965).clamp(0., 1.)),
        );
        let radius = liquid_corner_radius(w, h, progress);
        let region = CreateRoundRectRgn(width - w, 0, width + 1, h + 1, radius, radius);
        if region.is_invalid() {
            return Err(Error::from_win32());
        }
        // The window owns this region only when SetWindowRgn succeeds.
        if SetWindowRgn(window, region, true) == 0 {
            let err = Error::from_win32();
            let _ = DeleteObject(region);
            return Err(err);
        }
        Ok(())
    }
}

fn spring_progress(t: f32) -> f32 {
    let overshoot = 1.0 + 0.018 * (t * std::f32::consts::PI).sin() * (1.0 - t);
    (t * overshoot).clamp(0.0, 1.0)
}

fn lerp_i32(a: i32, b: i32, t: f32) -> i32 {
    (a as f32 + (b - a) as f32 * t).round() as i32
}

fn liquid_corner_radius(width: i32, height: i32, progress: f32) -> i32 {
    let short_edge = width.min(height).max(0);
    let cap = (short_edge / 2).max(0);
    let wave = (progress * std::f32::consts::PI).sin().abs();
    let desired = (short_edge as f32 * (0.18 + 0.14 * wave)).round() as i32;
    if progress >= 1.0 {
        0
    } else {
        desired.clamp(0, cap)
    }
}

#[cfg(test)]
mod liquid_shape_tests {
    use super::liquid_corner_radius;

    #[test]
    fn radius_is_bounded_by_window_size() {
        for width in [8, 14, 80, 320, 1920] {
            for height in [8, 14, 90, 480, 1080] {
                for i in 0..=100 {
                    let radius = liquid_corner_radius(width, height, i as f32 / 100.0);
                    assert!(radius >= 0);
                    assert!(radius <= width.min(height) / 2);
                }
            }
        }
    }

    #[test]
    fn fully_open_overlay_has_no_rounded_clip() {
        assert_eq!(liquid_corner_radius(1920, 1080, 1.0), 0);
    }
}
