//! Layout uses physical pixels relative to the work area. Windows desktop coordinates
//! are read once at the boundary. The saved overrides never change Explorer's layout.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point(pub i32, pub i32);

#[derive(Debug, Clone, Copy)]
pub struct Grid {
    pub width: i32,
    pub height: i32,
    pub dpi: i32,
}

impl Grid {
    pub fn px(self, dip: i32) -> i32 {
        dip * self.dpi / 96
    }
    pub fn center(self, anchor: Point) -> Point {
        Point(anchor.0 + self.px(24), anchor.1 + self.px(30))
    }
    pub fn contains(self, anchor: Point, pointer: Point) -> bool {
        (anchor.0 - self.px(12)..anchor.0 + self.px(60)).contains(&pointer.0)
            && (anchor.1..anchor.1 + self.px(96)).contains(&pointer.1)
    }
    pub fn on_screen(self, Point(x, y): Point) -> bool {
        (-self.px(24)..self.width).contains(&x) && (-self.px(24)..self.height).contains(&y)
    }
    pub fn dropped(self, anchor: Point, start: Point, end: Point) -> Option<Point> {
        let dx = end.0 - start.0;
        let dy = end.1 - start.1;
        if dx.abs() + dy.abs() < self.px(5) {
            return None;
        }
        let left = self.px(12);
        let right = (self.width - self.px(60)).max(left);
        let bottom = (self.height - self.px(96)).max(0);
        Some(Point(
            (anchor.0 + dx).clamp(left, right),
            (anchor.1 + dy).clamp(0, bottom),
        ))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Layout(BTreeMap<String, Point>);
impl Layout {
    pub fn read(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn position(&self, key: &str, native: Point, grid: Grid) -> Point {
        self.0
            .get(key)
            .copied()
            .filter(|p| grid.on_screen(*p))
            .unwrap_or(native)
    }

    pub fn save_position(path: &Path, key: &str, position: Point) -> io::Result<()> {
        let mut layout = Self::read(path)?;
        layout.0.insert(key.to_owned(), position);
        // Keep the previous layout if the write fails (e.g. disk full).
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec(&layout)?)?;
        fs::rename(tmp, path)
    }

    pub fn reset(path: &Path) -> io::Result<()> {
        match fs::remove_file(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GRID: Grid = Grid {
        width: 800,
        height: 600,
        dpi: 144,
    };
    #[test]
    fn saved_positions_survive_restart_and_reset() {
        let dir = std::env::temp_dir().join(format!("vitrunda-layout-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("layout.json");
        let native = Point(10, 10);
        Layout::save_position(&file, "first", Point(40, 50)).unwrap();
        Layout::save_position(&file, "second", Point(75, 90)).unwrap();
        let layout = Layout::read(&file).unwrap();
        assert_eq!(layout.position("first", native, GRID), Point(40, 50));
        assert_eq!(layout.position("second", native, GRID), Point(75, 90));
        Layout::reset(&file).unwrap();
        let empty = Layout::read(&file).unwrap();
        assert_eq!(empty.position("first", native, GRID), native);
        fs::remove_dir(&dir).unwrap();
    }
    #[test]
    fn click_does_not_move_an_icon() {
        let p = Point(100, 100);
        assert_eq!(GRID.dropped(p, p, Point(103, 102)), None);
        assert!(GRID.contains(p, GRID.center(p)));
        assert!(!GRID.contains(p, Point(99, 99)));
    }
    #[test]
    fn drag_stays_in_work_area() {
        let p = Point(100, 100);
        assert_eq!(GRID.dropped(p, p, Point(-50, 900)), Some(Point(18, 456)));
    }
    #[test]
    fn existing_json_is_compatible_and_stale_positions_are_ignored() {
        let layout: Layout = serde_json::from_str(r#"{"a":[15,20],"b":[5000,0]}"#).unwrap();
        let native = Point(10, 10);
        assert_eq!(layout.position("a", native, GRID), Point(15, 20));
        assert_eq!(layout.position("b", native, GRID), native);
        assert_eq!(layout.position("unknown", native, GRID), native);
    }
}
