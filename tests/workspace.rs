//! Opt-in Windows tests. Observe the real desktop and send events only to
//! windows owned by the test child. Restore the list if a test assertion fails.
#![cfg(windows)]
#[allow(dead_code)]
#[path = "../src/platform/desktop/shell.rs"]
mod shell;

use std::{
    collections::BTreeMap,
    process::{Child, Command},
    time::{Duration, Instant},
};
use windows::{
    core::w,
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
};

struct TestApp(Child);
impl Drop for TestApp {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

struct Restore(HWND);
impl Drop for Restore {
    fn drop(&mut self) {
        unsafe {
            if shell::list().ok() == Some(self.0) && !IsWindowVisible(self.0).as_bool() {
                let _ = ShowWindowAsync(self.0, SW_SHOWNA);
            }
        }
    }
}

fn wait_until(reason: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "Timed out: {reason}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

unsafe fn coordinates() -> BTreeMap<String, (i32, i32)> {
    shell::read()
        .unwrap()
        .iter()
        .map(|it| (it.key.clone(), (it.pos.x, it.pos.y)))
        .collect()
}

unsafe fn check_owner(hwnd: HWND, app: &TestApp) {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    assert_eq!(pid, app.0.id());
}

unsafe fn cycle(list: HWND, force_exit: bool) {
    let class = w!("VitrundaWindowClass");
    let title = w!("VitrundaOverlay");
    assert!(
        FindWindowW(class, title).is_err(),
        "Close the existing Vitrunda instance before this test"
    );
    let mut app = TestApp(
        Command::new(env!("CARGO_BIN_EXE_vitrunda"))
            .spawn()
            .unwrap(),
    );
    wait_until("desktop hidden", || {
        assert!(
            app.0.try_wait().unwrap().is_none(),
            "app exited during startup"
        );
        !IsWindowVisible(list).as_bool()
    });
    let overlay = FindWindowW(class, title).unwrap();
    let hot = FindWindowW(class, w!("VitrundaHotCorner")).unwrap();
    check_owner(overlay, &app);
    check_owner(hot, &app);
    assert!(!IsWindowVisible(overlay).as_bool());
    let corner = POINT {
        x: GetSystemMetrics(SM_CXSCREEN) - 1,
        y: 1,
    };
    wait_until("hot corner ready", || WindowFromPoint(corner) == hot);
    let glass_visible = || {
        IsWindowVisible(overlay).as_bool()
            && !GetPropW(overlay, w!("Vitrunda.LiquidGlass")).is_invalid()
    };
    let affinity = || {
        let mut flags = 0;
        GetWindowDisplayAffinity(overlay, &mut flags).unwrap();
        flags
    };
    let click = || PostMessageW(hot, WM_LBUTTONDOWN, WPARAM(1), LPARAM(0)).unwrap();
    click();
    wait_until("GPU frame presented", glass_visible);
    // Allow the live timer to run, then check the capture state on our test process.
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(affinity(), WDA_EXCLUDEFROMCAPTURE.0);
    assert!(!IsWindowVisible(list).as_bool());
    wait_until("corner still reachable above glass", || {
        WindowFromPoint(corner) == hot
    });
    PostMessageW(overlay, WM_KEYDOWN, WPARAM(27), LPARAM(0)).unwrap();
    wait_until("Escape retracts overlay", || {
        !IsWindowVisible(overlay).as_bool()
    });
    assert!(!IsWindowVisible(list).as_bool());
    assert_eq!(affinity(), WDA_NONE.0);
    wait_until("corner reachable after Escape", || {
        WindowFromPoint(corner) == hot
    });

    // Reopening needs a fresh background and a new GPU frame.
    click();
    wait_until("second opening", glass_visible);
    wait_until("corner reachable on second opening", || {
        WindowFromPoint(corner) == hot
    });
    assert_eq!(affinity(), WDA_EXCLUDEFROMCAPTURE.0);
    if force_exit {
        app.0.kill().unwrap();
    } else {
        click();
        wait_until("corner retracts overlay", || {
            !IsWindowVisible(overlay).as_bool()
        });
        PostMessageW(overlay, WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap();
    }
    wait_until("desktop restored", || {
        app.0.try_wait().unwrap().is_some() && IsWindowVisible(list).as_bool()
    });
}

#[test]
#[ignore = "Temporarily hides desktop icons. Requires D3D11, live refraction and the default Esc binding."]
fn restore_layout() {
    unsafe {
        // Match the app's physical coordinate space at fractional DPI scaling.
        let _ = SetProcessDPIAware();
        let _ole = shell::Apartment::start().unwrap();
        let list = shell::list().unwrap();
        assert!(IsWindowVisible(list).as_bool());
        let original = coordinates();
        let _safe = Restore(list);
        for force_exit in [false, true] {
            cycle(list, force_exit);
            let after = coordinates();
            if after != original {
                let moved: Vec<_> = original
                    .iter()
                    .filter_map(|(key, before)| {
                        let current = after.get(key)?;
                        (current != before).then_some((*before, *current))
                    })
                    .collect();
                let added = after
                    .keys()
                    .filter(|key| !original.contains_key(*key))
                    .count();
                let removed = original
                    .keys()
                    .filter(|key| !after.contains_key(*key))
                    .count();
                eprintln!("added {added}, removed {removed}, moved {moved:?}");
                std::thread::sleep(Duration::from_secs(1));
                eprintln!("after one second: identical={}", coordinates() == original);
            }
            assert!(after == original, "desktop positions changed");
            println!(
                "Two GPU openings, forced exit={force_exit}, {} positions unchanged",
                original.len()
            );
        }
    }
}

#[test]
#[ignore = "Requires an interactive Windows desktop"]
fn desktop_items() {
    unsafe {
        let _ = SetProcessDPIAware();
        let _ole = shell::Apartment::start().unwrap();
        let h = shell::list().unwrap();
        let items = shell::read().unwrap();
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).unwrap();
        println!(
            "list {:?} visible {} count {} positions {:?}",
            r,
            IsWindowVisible(h).as_bool(),
            items.len(),
            items.iter().take(6).map(|i| i.pos).collect::<Vec<_>>()
        );
        assert!(items.iter().any(|i| !i.icon.is_invalid()));
    }
}
