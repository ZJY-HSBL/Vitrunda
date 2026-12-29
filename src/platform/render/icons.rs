//! Rasterize labels and Shell icons once per layout, independently of the animation.
use super::bitmap::Bitmap;
use crate::{layout::Grid, platform::desktop::Item};
use std::mem::size_of;
use windows::{
    core::Result,
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
};

pub fn rasterize(items: &[Item], grid: Grid) -> Result<Bitmap> {
    let mut layer = Bitmap::new(grid.width, grid.height)?;
    layer.pixels().fill(0);
    unsafe {
        labels(layer.dc(), items, grid);
    }
    shade_labels(layer.pixels(), grid.width as usize);
    unsafe {
        draw_icons(layer.dc(), items, grid);
    }
    Ok(layer)
}

unsafe fn labels(dc: HDC, items: &[Item], grid: Grid) {
    let px = |n| grid.px(n);
    let mut font = LOGFONTW {
        lfHeight: -px(12),
        lfWeight: 500,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: ANTIALIASED_QUALITY,
        ..Default::default()
    };
    for (dst, c) in font
        .lfFaceName
        .iter_mut()
        .zip("Microsoft YaHei UI".encode_utf16())
    {
        *dst = c;
    }
    let face = CreateFontIndirectW(&font);
    let old = SelectObject(dc, face);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, COLORREF(0xffffff));

    for item in items {
        let p = item.pos;
        let mut rect = RECT {
            left: p.x - px(13),
            right: p.x + px(61),
            top: p.y + px(60),
            bottom: p.y + px(96),
        };
        DrawTextW(
            dc,
            &mut item.name.encode_utf16().collect::<Vec<_>>(),
            &mut rect,
            DT_WORDBREAK | DT_CENTER | DT_END_ELLIPSIS | DT_NOPREFIX | DT_EDITCONTROL,
        );
    }
    SelectObject(dc, old);
    let _ = DeleteObject(face);
}

fn shade_labels(pixels: &mut [u32], stride: usize) {
    // Darken just behind the glyphs so labels remain readable on bright wallpaper.
    let mut shadow = vec![0u8; pixels.len()];
    if stride < 3 || pixels.len() < 3 * stride {
        return;
    }
    for (i, &c) in pixels.iter().enumerate() {
        if c & 255 > 32 && i > stride && i + 3 * stride + 1 < pixels.len() {
            for dy in 0..=3 {
                let start = i + dy * stride - 1;
                for value in &mut shadow[start..start + 3] {
                    *value = (*value).max(((c & 255) * 158 / 255) as u8);
                }
            }
        }
    }
    for _ in 0..2 {
        for i in 1..shadow.len() - 1 {
            shadow[i] =
                ((shadow[i - 1] as u16 + 2 * shadow[i] as u16 + shadow[i + 1] as u16) / 4) as u8;
        }
        for i in stride..shadow.len() - stride {
            shadow[i] = ((shadow[i - stride] as u16
                + 2 * shadow[i] as u16
                + shadow[i + stride] as u16)
                / 4) as u8;
        }
    }
    // Convert monochrome text coverage to premultiplied white with a nonzero hit-test alpha.
    for (pixel, shade) in pixels.iter_mut().zip(shadow) {
        let coverage = *pixel & 255;
        let rest = 255 - coverage;
        *pixel = ((coverage + rest * (1 + shade as u32) / 255) << 24)
            | (coverage << 16)
            | (coverage << 8)
            | coverage;
    }
}

unsafe fn draw_icons(dc: HDC, items: &[Item], grid: Grid) {
    let px = |n| grid.px(n);
    for item in items {
        let p = item.pos;
        let p = POINT {
            x: p.x + px(4),
            y: p.y + px(10),
        };

        let source = if missing_steam_icon(&item.key) {
            items
                .iter()
                .find(|entry| {
                    std::path::Path::new(&entry.key)
                        .file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case("steam.lnk"))
                })
                .unwrap_or(item)
        } else {
            item
        };
        // Shell image factories may return a successful generic page for folders and Internet shortcuts.
        if !source.key.to_ascii_lowercase().ends_with(".lnk") || !large_icon(dc, source, p, px(40))
        {
            let _ = DrawIconEx(
                dc,
                p.x,
                p.y,
                source.icon,
                px(40),
                px(40),
                0,
                None,
                DI_NORMAL,
            );
        }
    }
}

unsafe fn large_icon(dc: HDC, item: &Item, p: POINT, size: i32) -> bool {
    use windows::{
        core::Interface,
        Win32::UI::Shell::{IShellItemImageFactory, SIIGBF_ICONONLY, SIIGBF_SCALEUP},
    };
    let Ok(factory) = item.shell.cast::<IShellItemImageFactory>() else {
        return false;
    };

    let Ok(image) = factory.GetImage(
        SIZE { cx: size, cy: size },
        SIIGBF_ICONONLY | SIIGBF_SCALEUP,
    ) else {
        return false;
    };
    let mut bm = BITMAP::default();
    GetObjectW(
        image,
        size_of::<BITMAP>() as i32,
        Some((&mut bm as *mut BITMAP).cast()),
    );
    let src = CreateCompatibleDC(dc);
    let old = SelectObject(src, image);
    let ok = AlphaBlend(
        dc,
        p.x,
        p.y,
        size,
        size,
        src,
        0,
        0,
        bm.bmWidth,
        bm.bmHeight,
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        },
    );
    SelectObject(src, old);
    let _ = DeleteDC(src);
    let _ = DeleteObject(image);
    ok.as_bool()
}

fn missing_steam_icon(key: &str) -> bool {
    if !key.to_ascii_lowercase().ends_with(".url") {
        return false;
    }
    let Ok(data) = std::fs::read_to_string(key) else {
        return false;
    };
    if !data
        .lines()
        .any(|s| s.to_ascii_lowercase().starts_with("url=steam://"))
    {
        return false;
    }
    let Some(icon) = data.lines().find_map(|s| s.strip_prefix("IconFile=")) else {
        return true;
    };
    let path = std::path::Path::new(icon);
    matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        && !path.is_file()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_preserve_opaque_glyphs_and_clickable_background() {
        let mut pixels = [0u32; 400];
        pixels[210] = 0xffffff;
        shade_labels(&mut pixels, 20);
        assert_eq!(pixels[0] >> 24, 1);
        assert_eq!(pixels[210], 0xffffffff);
        assert!((2..255).contains(&(pixels[230] >> 24)));
    }
}
