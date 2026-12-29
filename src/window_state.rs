//! Remembers where the window was, in physical pixels of its outer edge. Measuring the same edge
//! that is set again keeps the size from drifting a little with every start.

use std::path::Path;

use tao::{
    dpi::{LogicalPosition, LogicalSize, PhysicalSize},
    event_loop::EventLoop,
    window::{Window, WindowBuilder},
};

use crate::{app::AppEvent, userdata};

/// About this PC's screens, so it stays out of backups.
pub const KEY: &str = "window";
const DEFAULT_SIZE: LogicalSize<f64> = LogicalSize::new(1280.0, 800.0);
const MIN_SIZE: LogicalSize<f64> = LogicalSize::new(640.0, 480.0);
/// How much of the title bar must be on a screen for the window to be found and moved.
const TITLE_HEIGHT: i32 = 32;
const REACHABLE_WIDTH: i32 = 120;
const REACHABLE_HEIGHT: i32 = 16;
/// How far each extra window is from the one before.
const CASCADE_STEP: i32 = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    /// The width and height both areas share. Negative when they are apart.
    fn overlap(&self, other: &Self) -> (i32, i32) {
        let shared = |a: i32, a_size: i32, b: i32, b_size: i32| {
            (a + a_size).min(b + b_size).saturating_sub(a.max(b))
        };
        (
            shared(self.x, self.width, other.x, other.width),
            shared(self.y, self.height, other.y, other.height),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    /// Where the window is when it is neither maximized nor full screen.
    pub area: Area,
    pub is_maximized: bool,
}

impl WindowState {
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.trim().split(',').collect();
        let [x, y, width, height, state] = parts[..] else {
            return None;
        };
        let place = |text: &str| {
            text.parse()
                .ok()
                .filter(|n| (-100_000..=100_000).contains(n))
        };
        let size = |text: &str| text.parse().ok().filter(|n| (100..=32_000).contains(n));
        Some(Self {
            area: Area {
                x: place(x)?,
                y: place(y)?,
                width: size(width)?,
                height: size(height)?,
            },
            is_maximized: match state {
                "maximized" => true,
                "normal" => false,
                _ => return None,
            },
        })
    }

    pub fn to_text(self) -> String {
        let Area {
            x,
            y,
            width,
            height,
        } = self.area;
        let state = if self.is_maximized {
            "maximized"
        } else {
            "normal"
        };
        format!("{x},{y},{width},{height},{state}")
    }
}

/// Keeps the area if its title bar can be reached on one of the monitors. Otherwise it is
/// centred on the first one, such as after a second screen was unplugged.
fn reachable(area: Area, monitors: &[Area]) -> Area {
    let title = Area {
        height: TITLE_HEIGHT,
        ..area
    };
    let is_reachable = monitors.iter().any(|monitor| {
        let (width, height) = title.overlap(monitor);
        width >= REACHABLE_WIDTH && height >= REACHABLE_HEIGHT
    });
    let Some(main) = monitors.first().filter(|_| !is_reachable) else {
        return area;
    };
    let width = area.width.min(main.width);
    let height = area.height.min(main.height);
    Area {
        x: main.x + (main.width - width) / 2,
        y: main.y + (main.height - height) / 2,
        width,
        height,
    }
}

/// The main monitor comes first.
fn monitors(event_loop: &EventLoop<AppEvent>) -> Vec<Area> {
    event_loop
        .primary_monitor()
        .into_iter()
        .chain(event_loop.available_monitors())
        .map(|monitor| Area {
            x: monitor.position().x,
            y: monitor.position().y,
            width: monitor.size().width as i32,
            height: monitor.size().height as i32,
        })
        .collect()
}

/// Moves extra window `number` down and right of the saved place, so it does not hide the others.
fn cascaded(state: WindowState, number: i32) -> WindowState {
    if number == 0 {
        return state;
    }
    WindowState {
        area: Area {
            x: state.area.x + number * CASCADE_STEP,
            y: state.area.y + number * CASCADE_STEP,
            ..state.area
        },
        is_maximized: false,
    }
}

/// `number` is zero for the first window.
pub fn load(data_dir: &Path, event_loop: &EventLoop<AppEvent>, number: i32) -> Option<WindowState> {
    let state = cascaded(WindowState::parse(&userdata::get(data_dir, KEY)?)?, number);
    Some(WindowState {
        area: reachable(state.area, &monitors(event_loop)),
        ..state
    })
}

/// Builds the window hidden and in its place, so it never jumps there while it can be seen.
pub fn build(
    builder: WindowBuilder,
    event_loop: &EventLoop<AppEvent>,
    state: Option<&WindowState>,
) -> Result<Window, tao::error::OsError> {
    let builder = builder.with_visible(false).with_min_inner_size(MIN_SIZE);
    let Some(WindowState { area, .. }) = state else {
        return builder.with_inner_size(DEFAULT_SIZE).build(event_loop);
    };
    // tao hands a logical position to Windows as it is, but scales a physical one wrongly. Being
    // made on the right monitor saves the window from being resized for another scale later.
    let window = builder
        .with_position(LogicalPosition::new(area.x, area.y))
        .with_inner_size(PhysicalSize::new(area.width as u32, area.height as u32))
        .build(event_loop)?;
    platform::place(&window, area);
    Ok(window)
}

pub use platform::{current, is_normal, show};

#[cfg(target_os = "windows")]
mod platform {
    use std::ptr::null_mut;

    use tao::{platform::windows::WindowExtWindows, window::Window};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::{
            GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, SetWindowPos, ShowWindow,
            SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWMAXIMIZED,
        },
    };

    use super::{Area, WindowState};

    fn handle(window: &Window) -> HWND {
        window.hwnd() as HWND
    }

    pub fn place(window: &Window, area: &Area) {
        // Reaching a monitor with another scale resizes the window, so the size is set again.
        for _ in 0..2 {
            // SAFETY: the window belongs to this thread and is alive.
            unsafe {
                SetWindowPos(
                    handle(window),
                    null_mut(),
                    area.x,
                    area.y,
                    area.width,
                    area.height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
    }

    pub fn show(window: &Window, is_maximized: bool) {
        crate::frame::watch(handle(window));
        if is_maximized {
            // tao would show the window, maximize it and hide it again on the way.
            // SAFETY: the window belongs to this thread and is alive.
            unsafe { ShowWindow(handle(window), SW_SHOWMAXIMIZED) };
        }
        window.set_visible(true);
    }

    /// Whether the window is where the user put it: on screen, not minimized or maximized.
    /// Asked of Windows, as tao only learns about maximizing after the window has moved.
    pub fn is_normal(window: &Window) -> bool {
        let window = handle(window);
        // SAFETY: these only read the state of a window that is alive.
        unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 && IsZoomed(window) == 0 }
    }

    pub fn current(window: &Window) -> Option<WindowState> {
        let mut rect = RECT::default();
        // SAFETY: `rect` outlives the call, and the window is alive.
        unsafe {
            if GetWindowRect(handle(window), &mut rect) == 0 {
                return None;
            }
            Some(WindowState {
                area: Area {
                    x: rect.left,
                    y: rect.top,
                    width: rect.right - rect.left,
                    height: rect.bottom - rect.top,
                },
                is_maximized: IsZoomed(handle(window)) != 0,
            })
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use tao::window::Window;

    use super::{Area, WindowState};

    pub fn place(_: &Window, _: &Area) {}

    pub fn show(window: &Window, is_maximized: bool) {
        window.set_visible(true);
        window.set_maximized(is_maximized);
    }

    pub fn is_normal(_: &Window) -> bool {
        false
    }

    pub fn current(_: &Window) -> Option<WindowState> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Area = area(0, 0, 1920, 1080);

    #[test]
    fn extra_windows_do_not_cover_the_first() {
        let saved = WindowState {
            area: area(100, 50, 1280, 800),
            is_maximized: true,
        };
        assert_eq!(cascaded(saved, 0), saved);
        let second = cascaded(saved, 2);
        assert_eq!(second.area, area(180, 130, 1280, 800));
        assert!(!second.is_maximized);
    }

    const fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_state_survives_being_saved() {
        for is_maximized in [true, false] {
            let state = WindowState {
                area: area(-1500, 20, 1283, 807),
                is_maximized,
            };
            assert_eq!(WindowState::parse(&state.to_text()), Some(state));
        }
    }

    #[test]
    fn damaged_states_are_ignored() {
        for text in [
            "",
            "1,2,3",
            "0,0,1280,800",
            "0,0,1280,800,tiny",
            "0,0,0,800,normal",
            "0,0,-5,800,normal",
            "0,0,1280,99999999999,normal",
            "9999999,0,1280,800,normal",
            "0,0,1280,800,normal,1",
        ] {
            assert_eq!(WindowState::parse(text), None, "{text}");
        }
    }

    #[test]
    fn a_window_that_can_be_reached_stays_put() {
        let second = area(1920, -200, 2560, 1440);
        for place in [
            area(100, 100, 1280, 800),
            area(-1100, 0, 1280, 800),
            area(2500, -190, 1280, 800),
            area(-8, -8, 1936, 1096),
        ] {
            assert_eq!(reachable(place, &[MAIN, second]), place);
        }
        // Without any monitor there is nothing to compare with.
        assert_eq!(reachable(MAIN, &[]), MAIN);
    }

    #[test]
    fn a_window_out_of_reach_is_centred() {
        for place in [
            area(1920, 100, 1280, 800),
            area(-1200, 100, 1280, 800),
            area(100, 1070, 1280, 800),
            // The body is visible, but not the title bar.
            area(100, -40, 1280, 800),
        ] {
            assert_eq!(reachable(place, &[MAIN]), area(320, 140, 1280, 800));
        }
        assert_eq!(reachable(area(5000, 0, 3000, 2000), &[MAIN]), MAIN);
    }

    #[test]
    fn saved_numbers_are_limited() {
        for text in [
            "-100000,100000,100,32000,normal",
            " 0,0,1280,800,maximized\r\n",
        ] {
            assert!(WindowState::parse(text).is_some(), "{text}");
        }
        for text in [
            "-100001,0,1280,800,normal",
            "0,100001,1280,800,normal",
            "0,0,99,800,normal",
            "0,0,1280,32001,normal",
            "0, 0,1280,800,normal",
            "0.5,0,1280,800,normal",
            "0,0,1280,800,Normal",
            "0,0,1280,800,",
        ] {
            assert_eq!(WindowState::parse(text), None, "{text}");
        }
    }

    #[test]
    fn enough_of_the_title_bar_must_be_on_a_screen() {
        for place in [
            area(1920 - 120, 100, 1280, 800),
            area(120 - 1280, 100, 1280, 800),
            area(100, 1080 - 16, 1280, 800),
            area(100, -16, 1280, 800),
        ] {
            assert_eq!(reachable(place, &[MAIN]), place);
        }
        for place in [
            area(1920 - 119, 100, 1280, 800),
            area(119 - 1280, 100, 1280, 800),
            area(100, 1080 - 15, 1280, 800),
            area(100, -17, 1280, 800),
        ] {
            assert_ne!(reachable(place, &[MAIN]), place, "{place:?}");
        }
    }

    #[test]
    fn a_lost_window_is_centred_on_the_main_screen_wherever_it_is() {
        let main = area(-2560, 300, 2560, 1440);
        assert_eq!(
            reachable(area(90_000, 90_000, 1280, 800), &[main, MAIN]),
            area(-1920, 620, 1280, 800)
        );
    }
}
