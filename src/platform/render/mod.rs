//! Render lifetime: one device per application, one background per opening,
//! one icon layer per layout change. Mouse movement only updates shader constants.
mod bitmap;
mod fallback;
mod gpu;
mod icons;
#[cfg(test)]
mod preview;
mod tiles;

use crate::{
    layout::{Grid, Point},
    platform::desktop::Item,
};
use bitmap::Bitmap;
use gpu::{Frame, Pipeline};
use tiles::Tiles;
use windows::{
    core::Result,
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Gdi::SetWindowRgn,
    },
};

struct Glass {
    frame: Frame,
    output: Bitmap,
}

pub struct Scene {
    area: RECT,
    icons: Bitmap,
    glass: Option<Glass>,
}

pub struct Renderer {
    pipeline: Option<Pipeline>,
}

fn tile_map(grid: Grid, items: &[Item]) -> Tiles {
    Tiles::new(grid, items.iter().map(|item| Point(item.pos.x, item.pos.y)))
}

impl Renderer {
    pub fn new(alpha: u8) -> Self {
        let pipeline = unsafe { Pipeline::new(alpha) }
            .map_err(|e| eprintln!("D3D11 unavailable: {e}"))
            .ok();
        Self { pipeline }
    }

    /// Called only while the overlay and native icons are hidden. The sampled
    /// background is overwritten by the first frame and never written to disk.
    pub fn open(&self, area: RECT, grid: Grid, items: &[Item]) -> Result<Scene> {
        let mut icons = icons::rasterize(items, grid)?;
        let glass = self.pipeline.as_ref().and_then(|pipeline| {
            Glass::capture(pipeline, area, grid, items, &mut icons)
                .map_err(|e| eprintln!("Glass background unavailable: {e}"))
                .ok()
        });
        Ok(Scene { area, icons, glass })
    }

    pub fn update(&self, scene: &mut Scene, grid: Grid, items: &[Item]) -> Result<()> {
        let mut icons = icons::rasterize(items, grid)?;
        if let (Some(pipeline), Some(glass)) = (&self.pipeline, &mut scene.glass) {
            let tiles = tile_map(grid, items);
            if let Err(e) = unsafe { pipeline.update(&mut glass.frame, icons.pixels(), &tiles) } {
                eprintln!("Icon upload failed: {e}");
                scene.glass = None;
            }
        }
        scene.icons = icons;
        Ok(())
    }

    pub fn draw(
        &self,
        scene: &mut Scene,
        window: HWND,
        progress: f32,
        cursor: Point,
    ) -> Result<()> {
        if let (Some(pipeline), Some(glass)) = (&self.pipeline, &mut scene.glass) {
            let result =
                unsafe { pipeline.draw(&glass.frame, &mut glass.output, progress, cursor) };
            match result {
                Ok(()) => return glass.output.present(window, scene.area),
                Err(e) => {
                    eprintln!("GPU frame failed: {e}");
                    scene.glass = None;
                }
            }
        }
        scene.icons.present(window, scene.area)?;
        fallback::clip(window, scene.area, progress)
    }
}

impl Glass {
    fn capture(
        pipeline: &Pipeline,
        area: RECT,
        grid: Grid,
        items: &[Item],
        icons: &mut Bitmap,
    ) -> Result<Self> {
        let tiles = tile_map(grid, items);
        let mut output = Bitmap::new(grid.width, grid.height)?;
        output.capture(area)?;
        let frame = unsafe { pipeline.prepare(grid, output.pixels(), icons.pixels(), &tiles)? };
        Ok(Self { frame, output })
    }
}

impl Scene {
    pub fn is_liquid(&self) -> bool {
        self.glass.is_some()
    }
    pub fn reset_clip(&self, window: HWND) {
        unsafe {
            let _ = SetWindowRgn(window, None, false);
        }
    }
}
