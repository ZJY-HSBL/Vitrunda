//! The controller and all HWND / COM resources stay on the message-loop thread.
mod menu;
mod native;

use super::{
    autostart,
    desktop::{Action, Apartment, Desktop, Guard},
    render::{Renderer, Scene},
};
use crate::{animation::Motion, config::Config, layout::Point};
use menu::Command;
use native::{work_area, Windows};
use std::time::{Duration, Instant};
use windows::{
    core::{w, Error, Result, HSTRING},
    Win32::{
        Foundation::{E_FAIL, HANDLE, HWND, POINT, RECT},
        UI::{
            HiDpi::GetDpiForSystem,
            Input::KeyboardAndMouse::{ReleaseCapture, SetCapture},
            WindowsAndMessaging::*,
        },
    },
};

const ANIMATE: usize = 1;
const HOVER: usize = 2;
const LIVE: usize = 3;
const LIVE_INTERVAL_MS: u32 = 33;
const GPU_MARKER: windows::core::PCWSTR = w!("Vitrunda.LiquidGlass");

pub fn run() -> Result<()> {
    // Destruction order matters: release all Shell objects before OleUninitialize.
    unsafe {
        if Windows::activate_existing()? {
            return Ok(());
        }
        let _ = SetProcessDPIAware();
        let _ole = Apartment::start()?;
        let config = Config::load();
        if !Config::path().exists() {
            config.save()?;
        }
        autostart::configure(config.autostart);
        let windows = Windows::create(config.hot_corner_size)?;
        // Validate layout and Shell access before hiding anything. No screen sampling here.
        Desktop::read(work_area()?, GetDpiForSystem() as i32)?;
        let renderer = Renderer::new(config.glass_alpha);
        let mut app = App {
            windows,
            renderer,
            config,
            motion: Motion::Hidden,
            workspace: None,
            hover_pending: false,
        };
        app.windows.raise_corner()?;
        let guard = Guard::start()?;
        let result = app.run(guard.as_ref());
        app.stop_live();
        result
    }
}

struct Drag {
    index: usize,
    start: Point,
}

/// All per-opening resources are released together when the window retracts.
struct Workspace {
    area: RECT,
    desktop: Desktop,
    scene: Scene,
    drag: Option<Drag>,
}

struct App {
    windows: Windows,
    config: Config,
    renderer: Renderer,
    workspace: Option<Workspace>,
    motion: Motion,
    hover_pending: bool,
}

impl App {
    unsafe fn run(&mut self, guard: Option<&Guard>) -> Result<()> {
        let process = guard.map(Guard::process);
        while let Some(msg) = native::next_message(process)? {
            if guard.is_some_and(|g| !g.owns_hidden_list()) {
                break;
            }
            if !self.handle(&msg)? {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        Ok(())
    }

    unsafe fn handle(&mut self, msg: &MSG) -> Result<bool> {
        let hot = msg.hwnd == self.windows.hot;
        if !hot && msg.hwnd != self.windows.overlay {
            return Ok(false);
        }
        let point = Point(
            msg.lParam.0 as i16 as i32,
            (msg.lParam.0 >> 16) as i16 as i32,
        );
        match msg.message {
            WM_APP => self.transition(true)?,
            WM_KEYDOWN if msg.wParam.0 == 27 && self.config.close_on_escape => {
                self.transition(false)?
            }
            WM_TIMER if msg.wParam.0 == ANIMATE => self.advance()?,
            WM_TIMER if msg.wParam.0 == HOVER => self.draw_hover()?,
            WM_TIMER if msg.wParam.0 == LIVE => self.refresh_live()?,
            WM_MOUSEMOVE if !hot => self.queue_hover()?,
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if hot => self.toggle()?,
            WM_LBUTTONDOWN => self.begin_drag(point),
            WM_LBUTTONUP => self.end_drag(point)?,
            native::CAPTURE_LOST => {
                if let Some(ws) = &mut self.workspace {
                    ws.drag = None;
                }
            }
            WM_LBUTTONDBLCLK => {
                self.activate(point, Action::Open)?;
            }
            WM_RBUTTONUP => {
                if hot || !self.activate(point, Action::Menu)? {
                    self.command(msg.hwnd)?;
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    unsafe fn toggle(&mut self) -> Result<()> {
        self.transition(!self.motion.targets_visible())
    }

    unsafe fn transition(&mut self, opening: bool) -> Result<()> {
        if self.motion.targets_visible() == opening {
            return Ok(());
        }
        if opening && self.workspace.is_none() {
            let area = work_area()?;
            let desktop = Desktop::read(area, GetDpiForSystem() as i32)?;
            let scene = self.renderer.open(area, desktop.grid, desktop.items())?;
            scene.reset_clip(self.windows.overlay);
            self.workspace = Some(Workspace {
                area,
                desktop,
                scene,
                drag: None,
            });
            self.draw(0.)?;
            let _ = ShowWindow(self.windows.overlay, SW_SHOW);
            let _ = SetForegroundWindow(self.windows.overlay);
            self.windows.raise_corner()?;
        }
        if !opening {
            self.stop_live();
            if self
                .workspace
                .as_mut()
                .and_then(|ws| ws.drag.take())
                .is_some()
            {
                let _ = ReleaseCapture();
            }
            let _ = RemovePropW(self.windows.overlay, GPU_MARKER);
        }
        self.motion.start(
            opening,
            Instant::now(),
            Duration::from_millis(self.config.animation_ms),
        );
        timer(self.windows.overlay, ANIMATE, 8)
    }

    unsafe fn advance(&mut self) -> Result<()> {
        let progress = self.motion.sample(Instant::now());
        if self.motion != Motion::Hidden {
            self.draw(progress)?;
        }
        match self.motion {
            Motion::Moving { .. } => return Ok(()),
            Motion::Hidden => {
                let _ = ShowWindow(self.windows.overlay, SW_HIDE);
                self.workspace = None;
            }
            Motion::Visible => {
                self.sync_live();
                if self.liquid() {
                    // Expose the backend actually presented to desktop integration tests.
                    let _ = SetPropW(
                        self.windows.overlay,
                        GPU_MARKER,
                        HANDLE(self.windows.overlay.0),
                    );
                }
            }
        }
        let _ = KillTimer(self.windows.overlay, ANIMATE);
        Ok(())
    }

    fn liquid(&self) -> bool {
        self.workspace
            .as_ref()
            .is_some_and(|ws| ws.scene.is_liquid())
    }

    unsafe fn draw(&mut self, progress: f32) -> Result<()> {
        let Some(ws) = &mut self.workspace else {
            return Ok(());
        };
        let mut mouse = POINT::default();
        let _ = GetCursorPos(&mut mouse);
        let cursor = Point(mouse.x - ws.area.left, mouse.y - ws.area.top);
        self.renderer
            .draw(&mut ws.scene, self.windows.overlay, progress, cursor)
    }

    unsafe fn sync_live(&mut self) {
        self.stop_live();
        if !self.config.live_refraction || self.motion != Motion::Visible || !self.liquid() {
            return;
        }
        let Some(ws) = &mut self.workspace else {
            return;
        };
        let window = self.windows.overlay;
        let result = ws
            .scene
            .start_live(window)
            .and_then(|()| timer(window, LIVE, LIVE_INTERVAL_MS));
        if let Err(error) = result {
            eprintln!("Using still glass: {error}");
            self.stop_live();
        }
    }

    unsafe fn stop_live(&mut self) {
        let _ = KillTimer(self.windows.overlay, LIVE);
        if let Some(ws) = &mut self.workspace {
            ws.scene.stop_live();
        }
    }

    unsafe fn refresh_live(&mut self) -> Result<()> {
        // A queued tick may arrive after retraction or a renderer fallback.
        if self.motion != Motion::Visible || !self.liquid() {
            self.stop_live();
            return Ok(());
        }
        if let Some(ws) = &mut self.workspace {
            match ws.scene.refresh_background() {
                Ok(true) => {
                    // The live draw includes the latest pointer highlight.
                    if self.hover_pending {
                        let _ = KillTimer(self.windows.overlay, HOVER);
                        self.hover_pending = false;
                    }
                    self.draw(1.)?;
                }
                Ok(false) => {}
                Err(error) => {
                    eprintln!("Live refresh stopped: {error}");
                    self.stop_live();
                }
            }
        }
        Ok(())
    }

    unsafe fn queue_hover(&mut self) -> Result<()> {
        if !self.hover_pending && self.motion == Motion::Visible && self.liquid() {
            timer(self.windows.overlay, HOVER, 16)?;
            self.hover_pending = true;
        }
        Ok(())
    }

    unsafe fn draw_hover(&mut self) -> Result<()> {
        let _ = KillTimer(self.windows.overlay, HOVER);
        self.hover_pending = false;
        if self.motion == Motion::Visible && self.liquid() {
            self.draw(1.)?;
        }
        Ok(())
    }

    unsafe fn begin_drag(&mut self, start: Point) {
        let Some(ws) = &mut self.workspace else {
            return;
        };
        if let Some(index) = ws.desktop.hit(start) {
            ws.drag = Some(Drag { index, start });
            SetCapture(self.windows.overlay);
        }
    }

    unsafe fn end_drag(&mut self, end: Point) -> Result<()> {
        let Some(ws) = &mut self.workspace else {
            return Ok(());
        };
        let Some(drag) = ws.drag.take() else {
            return Ok(());
        };
        let _ = ReleaseCapture();
        if ws.desktop.drag(drag.index, drag.start, end)? {
            self.redraw_icons()?;
        }
        Ok(())
    }

    unsafe fn activate(&mut self, point: Point, action: Action) -> Result<bool> {
        let Some(index) = self.workspace.as_ref().and_then(|ws| ws.desktop.hit(point)) else {
            return Ok(false);
        };
        if action == Action::Open {
            self.transition(false)?;
        }
        if let Some(ws) = &self.workspace {
            if let Err(e) = ws.desktop.invoke(self.windows.overlay, index, action) {
                MessageBoxW(
                    self.windows.overlay,
                    &HSTRING::from(e.to_string()),
                    w!("Vitrunda"),
                    MB_ICONERROR,
                );
            }
        }
        if action == Action::Menu {
            self.refresh()?;
        }
        Ok(true)
    }

    unsafe fn command(&mut self, owner: HWND) -> Result<()> {
        match menu::show(
            owner,
            !self.motion.targets_visible(),
            self.config.live_refraction,
        )? {
            Some(Command::Toggle) => self.toggle()?,
            Some(Command::Refresh) => self.refresh()?,
            Some(Command::ToggleLive) => {
                self.config.live_refraction = !self.config.live_refraction;
                self.sync_live();
                if let Err(error) = self.config.save() {
                    MessageBoxW(
                        owner,
                        &HSTRING::from(format!("设置仅本次生效，无法保存。{error}")),
                        w!("Vitrunda"),
                        MB_ICONWARNING,
                    );
                }
            }
            Some(Command::Reset) => {
                Desktop::reset()?;
                self.refresh()?;
            }
            Some(Command::Quit) => PostQuitMessage(0),
            None => {}
        }
        Ok(())
    }

    unsafe fn refresh(&mut self) -> Result<()> {
        // While hidden, defer enumeration until next open. Never sample our own overlay.
        if let Some(ws) = &mut self.workspace {
            ws.drag = None;
            ws.desktop = Desktop::read(ws.area, ws.desktop.grid.dpi)?;
            self.redraw_icons()?;
        }
        Ok(())
    }

    unsafe fn redraw_icons(&mut self) -> Result<()> {
        if let Some(ws) = &mut self.workspace {
            self.renderer
                .update(&mut ws.scene, ws.desktop.grid, ws.desktop.items())?;
            if self.motion == Motion::Visible {
                self.draw(1.)?;
            }
        }
        Ok(())
    }
}

unsafe fn timer(hwnd: HWND, id: usize, ms: u32) -> Result<()> {
    if SetTimer(hwnd, id, ms, None) == 0 {
        return Err(Error::new(E_FAIL, "无法启动窗口计时器"));
    }
    Ok(())
}
