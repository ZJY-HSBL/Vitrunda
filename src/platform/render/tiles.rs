//! One packed center per 4x4 block. The shader needs only one lookup per pixel.
use crate::layout::{Grid, Point};

pub struct Tiles {
    pub width: u32,
    pub height: u32,
    pub centers: Vec<u32>,
}

const CELL: i32 = 4;
impl Tiles {
    pub fn new(grid: Grid, anchors: impl IntoIterator<Item = Point>) -> Self {
        let width = (grid.width as u32).div_ceil(CELL as u32);
        let height = (grid.height as u32).div_ceil(CELL as u32);
        let mut centers = vec![0; width as usize * height as usize];
        // Include the hover glow beyond the rounded glass edge.
        let radius = grid.px(38);
        for anchor in anchors {
            let Point(x, y) = grid.center(anchor);
            let packed = (x as u32 & 0xffff) | ((y as u32) << 16);
            let left = ((x - radius) / CELL).max(0);
            let top = ((y - radius) / CELL).max(0);
            let right = ((x + radius) / CELL).min(width as i32);
            let bottom = ((y + radius) / CELL).min(height as i32);
            for row in top..bottom {
                for col in left..right {
                    centers[(row * width as i32 + col) as usize] = packed;
                }
            }
        }
        Self {
            width,
            height,
            centers,
        }
    }
}

#[test]
fn partial_edge_cells_and_overlaps_are_safe() {
    let grid = Grid {
        width: 161,
        height: 119,
        dpi: 96,
    };
    let tiles = Tiles::new(grid, [Point(0, 0), Point(3, 4), Point(150, 102)]);
    assert_eq!((tiles.width, tiles.height), (41, 30));
    assert_eq!(tiles.centers[0], 27 | (34 << 16));
    assert_eq!(tiles.centers[20], 0);
    assert_eq!(tiles.centers.last(), Some(&(174 | (132 << 16))));
}
