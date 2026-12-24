//! Place and size of the live color editor window.

use dc_core::theme_studio::placement::{
    Placement, Rect, STUDIO_WINDOW_FILE_NAME, allowed_height, first_placement, load_placement,
    restored_placement, save_placement,
};

const SCREEN: Rect = Rect {
    left: 0.0,
    top: 25.0,
    right: 1920.0,
    bottom: 1080.0,
};

fn main_at(left: f64, top: f64) -> Rect {
    Rect {
        left,
        top,
        right: left + 1100.0,
        bottom: top + 720.0,
    }
}

fn place(x: f64, y: f64, width: f64, height: f64) -> Placement {
    Placement {
        x,
        y,
        width,
        height,
    }
}

#[test]
fn opens_beside_the_main_window_or_inside_at_its_edge() {
    assert_eq!(
        first_placement(main_at(100.0, 30.0), SCREEN),
        place(1212.0, 30.0, 380.0, 960.0)
    );
    // low main window: moved up so that the whole editor is on the screen
    assert_eq!(first_placement(main_at(100.0, 600.0), SCREEN).y, 80.0);
    // no room beside it
    assert_eq!(
        first_placement(main_at(700.0, 25.0), SCREEN),
        place(1396.0, 80.0, 380.0, 960.0)
    );
    // the main window sticks out of the screen: the editor stays on it
    assert_eq!(first_placement(main_at(1500.0, 900.0), SCREEN).x, 1540.0);
}

#[test]
fn is_as_tall_as_the_screen_allows() {
    let laptop = Rect {
        bottom: 875.0,
        ..SCREEN
    };
    assert_eq!(first_placement(main_at(0.0, 25.0), laptop).height, 810.0);
    let tiny = Rect {
        left: 0.0,
        top: 0.0,
        right: 300.0,
        bottom: 300.0,
    };
    assert_eq!(
        first_placement(main_at(0.0, 0.0), tiny),
        place(0.0, 0.0, 380.0, 520.0)
    );
}

#[test]
fn comes_back_where_it_was_if_that_is_on_a_screen() {
    let left = Rect {
        left: -2560.0,
        top: -200.0,
        right: 0.0,
        bottom: 1240.0,
    };
    let saved = place(-300.0, 100.0, 420.0, 700.0);
    assert_eq!(restored_placement(saved, &[SCREEN, left]), Some(saved));
    // on the main screen only 120 px are visible: enough to grab it
    assert_eq!(restored_placement(saved, &[SCREEN]), Some(saved));
    let gone = place(-900.0, 100.0, 420.0, 700.0);
    assert_eq!(restored_placement(gone, &[SCREEN]), None);
    // no screen at all: they sleep, the place is as good as before
    assert_eq!(restored_placement(gone, &[]), Some(gone));
    // the last screen was larger: smaller, and the buttons are on the screen
    assert_eq!(
        restored_placement(place(300.0, 500.0, 420.0, 1300.0), &[SCREEN]),
        Some(place(300.0, 25.0, 420.0, 1015.0))
    );
    assert_eq!(
        restored_placement(place(300.0, 700.0, 100.0, 600.0), &[SCREEN]),
        Some(place(300.0, 440.0, 340.0, 600.0))
    );
}

#[test]
fn grows_down_to_the_edge_of_the_screen_not_below() {
    assert_eq!(allowed_height(700, 100.0, 30.0, SCREEN), 700.0);
    assert_eq!(allowed_height(100_000, 100.0, 30.0, SCREEN), 950.0);
    assert_eq!(allowed_height(0, 100.0, 30.0, SCREEN), 520.0);
    assert_eq!(allowed_height(700, 1000.0, 30.0, SCREEN), 520.0);
}

#[test]
fn remembers_the_place_and_ignores_a_broken_file() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load_placement(dir.path()), None);
    let saved = place(-12.5, 40.0, 400.0, 800.0);
    save_placement(dir.path(), saved).unwrap();
    assert_eq!(load_placement(dir.path()), Some(saved));
    assert!(save_placement(dir.path(), place(f64::NAN, 0.0, 400.0, 800.0)).is_err());
    let file = dir.path().join(STUDIO_WINDOW_FILE_NAME);
    for broken in [
        "{",
        r#"{"x":0,"y":0,"width":-5,"height":800}"#,
        &" ".repeat(5000),
    ] {
        std::fs::write(&file, broken).unwrap();
        assert_eq!(load_placement(dir.path()), None, "{broken:.20}");
    }
}
