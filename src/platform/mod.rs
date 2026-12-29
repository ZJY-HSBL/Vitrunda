mod autostart;
mod desktop;
mod render;
mod window;

pub use window::run;
pub fn watch() -> windows::core::Result<()> {
    unsafe { desktop::watch() }
}
