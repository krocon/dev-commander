//! Where the live color editor stands: next to the main window the first time, later where
//! the user left it. All values are logical pixels (points on macOS), so they mean the same
//! on screens with different scales.

use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_json;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const STUDIO_WINDOW_FILE_NAME: &str = "theme_studio_window.json";
/// Inner size of the window.
pub const STUDIO_SIZE: (f64, f64) = (380.0, 960.0);
pub const STUDIO_MIN_SIZE: (f64, f64) = (340.0, 520.0);
/// Height of a title bar with some air, for a window that does not exist yet.
const TITLE_BAR: f64 = 40.0;
/// This much of the title bar must be on a screen, or the window cannot be moved.
const GRAB: f64 = 48.0;
const MAX_FILE_BYTES: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

/// Outer position and inner size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Next to the main window if the screen has room there, else inside at its right edge; as
/// tall as the whole editor needs, or as the screen allows.
pub fn first_placement(main: Rect, screen: Rect) -> Placement {
    let width = STUDIO_SIZE.0;
    let room = screen.bottom - screen.top - TITLE_BAR;
    let height = STUDIO_SIZE.1.min(room).max(STUDIO_MIN_SIZE.1);
    let beside = main.right + 12.0;
    let (x, y) = if beside + width <= screen.right {
        (beside, main.top)
    } else {
        (main.right - width - 24.0, main.top + 64.0)
    };
    Placement {
        // on the screen in any case; the top left corner wins if it is too small
        x: x.min(screen.right - width).max(screen.left),
        y: y.min(screen.bottom - height - TITLE_BAR).max(screen.top),
        width,
        height,
    }
}

/// The saved place, if its title bar is on one of the screens (without Dock and task bar);
/// not larger than that screen, and with the buttons at the lower edge on it. Without any
/// screen (they sleep) nothing speaks against the saved place.
pub fn restored_placement(saved: Placement, screens: &[Rect]) -> Option<Placement> {
    if screens.is_empty() {
        return Some(saved);
    }
    let screen = screens.iter().find(|s| {
        let visible = (saved.x + saved.width).min(s.right) - saved.x.max(s.left);
        saved.y >= s.top - GRAB / 2.0 && saved.y + GRAB / 2.0 <= s.bottom && visible >= GRAB
    })?;
    let height = saved
        .height
        .min(screen.bottom - screen.top - TITLE_BAR)
        .max(STUDIO_MIN_SIZE.1);
    Some(Placement {
        x: saved.x,
        y: saved
            .y
            .min(screen.bottom - TITLE_BAR - height)
            .max(screen.top),
        width: saved
            .width
            .min(screen.right - screen.left)
            .max(STUDIO_MIN_SIZE.0),
        height,
    })
}

/// Inner height for a window whose upper edge stays at `top`: not below the edge of the
/// screen, not under the smallest size. `frame` = title bar and borders.
pub fn allowed_height(wanted: u32, top: f64, frame: f64, screen: Rect) -> f64 {
    let room = screen.bottom - top - frame;
    f64::from(wanted).min(room).max(STUDIO_MIN_SIZE.1)
}

/// The place of the last time; `None` if there is none or the file is not usable.
pub fn load_placement(config_dir: &Path) -> Option<Placement> {
    let path = config_dir.join(STUDIO_WINDOW_FILE_NAME);
    if std::fs::metadata(&path).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let saved: Placement = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
    placement_ok(saved).then_some(saved)
}

pub fn save_placement(config_dir: &Path, placement: Placement) -> DcResult<()> {
    if !placement_ok(placement) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "The place of the color editor window is out of bounds",
        ));
    }
    atomic_write_json(&config_dir.join(STUDIO_WINDOW_FILE_NAME), &placement)
}

fn placement_ok(p: Placement) -> bool {
    [p.x, p.y].iter().all(|v| v.is_finite() && v.abs() < 1e6)
        && [p.width, p.height]
            .iter()
            .all(|v| v.is_finite() && (1.0..1e5).contains(v))
}
