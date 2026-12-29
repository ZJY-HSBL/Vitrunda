//! Exercise the production shader against a synthetic striped background.
//! The optional test export contains desktop icons but never captures the screen.
use super::{bitmap::Bitmap, gpu::Pipeline, icons, tile_map};
use crate::{
    layout::Point,
    platform::desktop::{Apartment, Desktop},
};
use std::path::Path;
use windows::Win32::{
    Foundation::RECT,
    UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*},
};

fn background(w: i32, h: i32) -> Vec<u32> {
    let mut scene = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / 380.;
            let v = y as f32 / 420.;
            let f = (v + u * 0.6 + (u * 1.9).sin() * 0.28) * 4.;
            let a = (0.5 + 0.5 * f.cos()).powi(2);
            let b = (0.5 + 0.5 * (f + 1.2).cos()).powi(6);
            let line = if (f * 2.).sin().abs() < 0.055 {
                0.42
            } else {
                0.
            };
            let c = |x: f32| ((x + line).min(1.) * 255.) as u32;
            scene.push(
                (c(0.14 + 0.45 * a + 0.24 * b) << 16)
                    | (c(0.19 + 0.26 * a + 0.56 * b) << 8)
                    | c(0.43 + 0.48 * a + 0.45 * b),
            );
        }
    }

    scene
}

fn write_preview(path: &Path, width: i32, height: i32, pixels: &[u32], scene: &[u32]) {
    // Windows top-down 32-bit BMP, composited over the synthetic scene.
    let mut bytes = Vec::with_capacity(54 + pixels.len() * 4);
    bytes.extend_from_slice(b"BM");
    let header = [
        54 + pixels.len() as i32 * 4,
        0,
        54,
        40,
        width,
        -height,
        (32 << 16) | 1,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    for field in header {
        bytes.extend_from_slice(&field.to_le_bytes());
    }
    for (&pixel, &bg) in pixels.iter().zip(scene) {
        let remaining = 255 - (pixel >> 24);
        for shift in [0, 8, 16] {
            let channel = ((pixel >> shift) & 255u32) + ((bg >> shift) & 255u32) * remaining / 255;
            bytes.push(channel.min(255) as u8);
        }
        bytes.push(255);
    }
    std::fs::write(path, bytes).unwrap();
}

#[test]
#[ignore = "Requires an interactive Windows desktop and D3D11"]
fn glass_frames() {
    unsafe {
        let _ = SetProcessDPIAware();
        let _ole = Apartment::start().unwrap();
        let mut area = RECT::default();
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(std::ptr::addr_of_mut!(area).cast()),
            Default::default(),
        )
        .unwrap();
        let desktop = Desktop::read(area, GetDpiForSystem() as i32).unwrap();
        let grid = desktop.grid;
        let (w, h) = (grid.width, grid.height);
        let mut icons = icons::rasterize(desktop.items(), grid).unwrap();
        let tiles = tile_map(grid, desktop.items());
        let engine = Pipeline::new(214).unwrap();
        let scene = background(w, h);
        let frame = engine
            .prepare(grid, &scene, icons.pixels(), &tiles)
            .unwrap();
        let mut output = Bitmap::new(w, h).unwrap();
        let mut full = None;
        for (index, progress) in [0., 0.45, 1., 1.].into_iter().enumerate() {
            let cursor = if index == 3 {
                Point(w - 30, h - 50)
            } else {
                Point(186, 70)
            };
            engine.draw(&frame, &mut output, progress, cursor).unwrap();
            let pixels = output.pixels();
            match index {
                0 => assert!(pixels.iter().all(|p| *p == 0)),
                1 => {
                    assert_eq!(pixels[0], 0);
                    assert_ne!(pixels[(w * (h / 5) + w * 4 / 5) as usize], 0);
                }
                2 => {
                    assert!(pixels.iter().any(|p| p >> 24 == 255));
                    assert!(pixels.iter().any(|p| p >> 24 == 222));
                    // Every pixel outside tile bounds must preserve the original
                    // icon layer, even with a high-contrast sampled backdrop.
                    for (index, (&pixel, &icon)) in
                        pixels.iter().zip(icons.pixels().iter()).enumerate()
                    {
                        let x = index % w as usize;
                        let y = index / w as usize;
                        if tiles.centers[(y / 4) * tiles.width as usize + x / 4] == 0 {
                            assert_eq!(pixel, icon, "frozen backdrop at ({x},{y})");
                        }
                    }
                    full = Some(pixels.to_vec());
                }
                _ => assert!(
                    pixels
                        .iter()
                        .zip(full.as_ref().unwrap())
                        .any(|(a, b)| a != b),
                    "cursor must change highlights"
                ),
            }
            if let Some(dir) = std::env::var_os("VITRUNDA_PREVIEW_DIR") {
                if index == 1 || index == 2 {
                    let name = if index == 1 {
                        "opening.bmp"
                    } else {
                        "open.bmp"
                    };
                    write_preview(&Path::new(&dir).join(name), w, h, pixels, &scene);
                }
            }
        }
    }
}
