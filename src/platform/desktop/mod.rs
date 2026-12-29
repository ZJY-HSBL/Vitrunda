//! Shell ownership and independent icon positions. No drawing or window dispatch.
mod guard;
mod shell;
use crate::{
    config::Config,
    layout::{Grid, Layout, Point},
};
pub use guard::{watch, Guard};
pub use shell::{Action, Apartment, Item};
use std::path::PathBuf;
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::{E_FAIL, HWND, RECT},
        UI::WindowsAndMessaging::GetWindowRect,
    },
};

fn layout_file() -> PathBuf {
    Config::path().with_file_name("layout.json")
}

pub struct Desktop {
    items: Vec<Item>,
    pub grid: Grid,
}

impl Desktop {
    pub fn read(area: RECT, dpi: i32) -> Result<Self> {
        let grid = Grid {
            width: area.right - area.left,
            height: area.bottom - area.top,
            dpi,
        };
        let layout = Layout::read(&layout_file())?;
        let mut native = RECT::default();
        let mut items = unsafe {
            GetWindowRect(shell::list()?, &mut native)?;
            shell::read()?
        };
        for item in &mut items {
            let original = Point(
                item.pos.x + native.left - area.left,
                item.pos.y + native.top - area.top,
            );
            let point = layout.position(&item.key, original, grid);
            if !grid.on_screen(point) {
                return Err(Error::new(
                    E_FAIL,
                    "检测到主屏外的图标，目前仅支持主屏工作区。",
                ));
            }
            item.pos.x = point.0;
            item.pos.y = point.1;
        }
        Ok(Self { items, grid })
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }
    pub fn hit(&self, p: Point) -> Option<usize> {
        self.items
            .iter()
            .rposition(|item| self.grid.contains(Point(item.pos.x, item.pos.y), p))
    }

    pub fn drag(&mut self, index: usize, start: Point, end: Point) -> Result<bool> {
        let Some(item) = self.items.get_mut(index) else {
            return Ok(false);
        };
        let anchor = Point(item.pos.x, item.pos.y);
        let Some(pos) = self.grid.dropped(anchor, start, end) else {
            return Ok(false);
        };
        Layout::save_position(&layout_file(), &item.key, pos)?;
        item.pos.x = pos.0;
        item.pos.y = pos.1;
        Ok(true)
    }

    pub fn reset() -> Result<()> {
        Ok(Layout::reset(&layout_file())?)
    }

    pub fn invoke(&self, owner: HWND, index: usize, action: Action) -> Result<()> {
        if let Some(item) = self.items.get(index) {
            unsafe {
                shell::invoke(owner, &item.shell, action)?;
            }
        }
        Ok(())
    }
}
