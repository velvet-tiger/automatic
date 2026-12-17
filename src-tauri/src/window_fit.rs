//! Keeps the main window inside the screen it lands on.
//!
//! macOS does not resize a window that is dragged to a smaller display, so
//! a large window keeps hanging off the edges of a laptop screen. When the
//! window settles on a different monitor and is bigger than that monitor's
//! visible area (the screen minus the menu bar and Dock), it is shrunk to
//! fit and moved fully onto that screen. The same check runs at launch.
//!
//! A window the user pushes partly off-screen on the same monitor is left
//! alone: only a change of monitor triggers a fit.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{LogicalPosition, LogicalSize, Monitor, Window};

/// How long the window must stay still before the fit runs. Moved events
/// arrive continuously during a drag; fitting mid-drag would fight the user.
const SETTLE_DELAY: Duration = Duration::from_millis(400);

/// Rounding slack, in logical points, so a window that fits exactly is not
/// "resized" to its own size.
const EPSILON: f64 = 0.5;

/// Label of the app's window, the one defined in `tauri.conf.json`.
pub const MAIN_WINDOW: &str = "main";

/// A rectangle in logical (point) coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Returns the frame the window should take to fit inside `area`, or `None`
/// when the window is already no larger than `area`.
///
/// Oversized dimensions shrink to the area's size, and the window then
/// moves just far enough to sit inside the area.
pub fn fitted_frame(window: Frame, area: Frame) -> Option<Frame> {
    if window.width <= area.width + EPSILON && window.height <= area.height + EPSILON {
        return None;
    }
    let width = window.width.min(area.width);
    let height = window.height.min(area.height);
    let x = window.x.clamp(area.x, area.x + area.width - width);
    let y = window.y.clamp(area.y, area.y + area.height - height);
    Some(Frame {
        x,
        y,
        width,
        height,
    })
}

/// Tracks which monitor the window last settled on and debounces moves.
/// Held as Tauri managed state.
#[derive(Default)]
pub struct ScreenFit {
    moves: AtomicU64,
    last_monitor: Mutex<Option<String>>,
}

impl ScreenFit {
    /// Records the window's current monitor and fits the window to it.
    /// Call once at launch.
    pub fn fit_now(&self, window: &Window) {
        if let Some(monitor) = current_monitor(window) {
            self.remember(&monitor);
            fit_to_monitor(window, &monitor);
        }
    }

    /// Handles a move or scale change. Waits for the window to settle, then
    /// fits it if it ended up on a different monitor.
    pub fn window_moved(window: &Window) {
        // The tracker holds one "last monitor", so it follows one window.
        if window.label() != MAIN_WINDOW {
            return;
        }
        let tracker = tauri::Manager::state::<ScreenFit>(window);
        let this_move = tracker.moves.fetch_add(1, Ordering::SeqCst) + 1;
        let window = window.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(SETTLE_DELAY).await;
            let tracker = tauri::Manager::state::<ScreenFit>(&window);
            // A later move restarts the wait; only the last one acts.
            if tracker.moves.load(Ordering::SeqCst) != this_move {
                return;
            }
            let Some(monitor) = current_monitor(&window) else {
                return;
            };
            if tracker.remember(&monitor) {
                fit_to_monitor(&window, &monitor);
            }
        });
    }

    /// Stores `monitor` as the last one seen. Returns true when it differs
    /// from the previous one.
    fn remember(&self, monitor: &Monitor) -> bool {
        let key = monitor_key(monitor);
        let mut last = match self.last_monitor.lock() {
            Ok(guard) => guard,
            // The guarded value is a plain string, so a panic elsewhere
            // cannot leave it half-written.
            Err(poisoned) => poisoned.into_inner(),
        };
        let changed = last.as_deref() != Some(key.as_str());
        *last = Some(key);
        changed
    }
}

/// Identifies a monitor by name and origin. Two displays of the same model
/// share a name but never an origin.
fn monitor_key(monitor: &Monitor) -> String {
    let position = monitor.position();
    format!(
        "{}@{},{}",
        monitor.name().map(String::as_str).unwrap_or(""),
        position.x,
        position.y
    )
}

fn current_monitor(window: &Window) -> Option<Monitor> {
    match window.current_monitor() {
        Ok(monitor) => monitor,
        Err(e) => {
            eprintln!("[automatic] could not read the window's monitor: {e}");
            None
        }
    }
}

/// Shrinks and moves `window` to fit `monitor`'s work area when it is too
/// big. Fullscreen, maximized and minimized windows are left alone.
fn fit_to_monitor(window: &Window, monitor: &Monitor) {
    if let Err(e) = try_fit_to_monitor(window, monitor) {
        eprintln!("[automatic] could not fit the window to the screen: {e}");
    }
}

fn try_fit_to_monitor(window: &Window, monitor: &Monitor) -> tauri::Result<()> {
    if window.is_fullscreen()? || window.is_maximized()? || window.is_minimized()? {
        return Ok(());
    }
    // Each value converts with its own scale factor: the monitor's for the
    // work area, the window's for the window. They differ for a moment
    // while a window crosses between displays of different densities.
    let monitor_scale = monitor.scale_factor();
    let work = monitor.work_area();
    let work_origin = work.position.to_logical::<f64>(monitor_scale);
    let work_size = work.size.to_logical::<f64>(monitor_scale);
    let area = Frame {
        x: work_origin.x,
        y: work_origin.y,
        width: work_size.width,
        height: work_size.height,
    };

    let window_scale = window.scale_factor()?;
    let position = window.outer_position()?.to_logical::<f64>(window_scale);
    let outer = window.outer_size()?.to_logical::<f64>(window_scale);
    let inner = window.inner_size()?.to_logical::<f64>(window_scale);
    let current = Frame {
        x: position.x,
        y: position.y,
        width: outer.width,
        height: outer.height,
    };

    let Some(fitted) = fitted_frame(current, area) else {
        return Ok(());
    };
    // set_size takes the inner size, so remove the frame's decorations.
    let inner_width = inner.width - (outer.width - fitted.width);
    let inner_height = inner.height - (outer.height - fitted.height);
    window.set_size(LogicalSize::new(inner_width, inner_height))?;
    window.set_position(LogicalPosition::new(fitted.x, fitted.y))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn window_that_fits_is_left_alone() {
        let area = frame(0.0, 25.0, 1440.0, 875.0);
        assert_eq!(fitted_frame(frame(100.0, 100.0, 1400.0, 800.0), area), None);
    }

    #[test]
    fn window_that_fits_exactly_is_left_alone() {
        let area = frame(0.0, 25.0, 1440.0, 875.0);
        assert_eq!(fitted_frame(frame(0.0, 25.0, 1440.0, 875.0), area), None);
    }

    #[test]
    fn too_wide_window_shrinks_width_only() {
        let area = frame(0.0, 25.0, 1280.0, 775.0);
        let fitted = fitted_frame(frame(50.0, 40.0, 1400.0, 700.0), area);
        assert_eq!(fitted, Some(frame(0.0, 40.0, 1280.0, 700.0)));
    }

    #[test]
    fn too_tall_window_shrinks_height_and_moves_below_menu_bar() {
        let area = frame(0.0, 25.0, 1440.0, 800.0);
        let fitted = fitted_frame(frame(20.0, 0.0, 1400.0, 900.0), area);
        assert_eq!(fitted, Some(frame(20.0, 25.0, 1400.0, 800.0)));
    }

    #[test]
    fn fits_into_a_second_display_with_an_offset_origin() {
        // A laptop screen placed to the left of and below the main display.
        let area = frame(-1470.0, 300.0, 1470.0, 920.0);
        let fitted = fitted_frame(frame(-1000.0, 250.0, 1600.0, 1000.0), area);
        assert_eq!(fitted, Some(frame(-1470.0, 300.0, 1470.0, 920.0)));
    }

    #[test]
    fn oversized_window_hanging_off_the_far_edges_moves_back_inside() {
        let area = frame(0.0, 25.0, 1280.0, 775.0);
        let fitted = fitted_frame(frame(600.0, 400.0, 1400.0, 700.0), area);
        // Width shrinks to 1280, so x must be 0; height fits but the bottom
        // edge (1100) is past the area's (800), so y moves up to 100.
        assert_eq!(fitted, Some(frame(0.0, 100.0, 1280.0, 700.0)));
    }
}
