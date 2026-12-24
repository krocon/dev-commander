//! The system's eyedropper for the whole screen (design 042): macOS has one
//! (`NSColorSampler`, no screen recording permission needed). Elsewhere `None` - on Windows
//! the web view brings its own, Linux has none we could use.

/// `#rrggbb` from components between 0 and 1 (others are clamped, NaN counts as 0).
#[cfg(any(target_os = "macos", test))]
fn to_hex(r: f64, g: f64, b: f64) -> String {
    // a cast from f64 to u8 saturates and turns NaN into 0
    let byte = |v: f64| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b))
}

/// Shows the magnifier of macOS; `done` gets the color in sRGB, `None` = cancelled.
/// Main thread only; returns at once. If the system drops the request, so is `done`.
#[cfg(target_os = "macos")]
pub fn pick(done: impl Fn(Option<String>) + 'static) {
    use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};

    let handler = block2::RcBlock::new(move |color: *mut NSColor| {
        // SAFETY: nil (cancelled) or a valid color for the time of this call
        let color = unsafe { color.as_ref() };
        done(
            color
                .and_then(|c| c.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()))
                .map(|c| to_hex(c.redComponent(), c.greenComponent(), c.blueComponent())),
        );
    });
    // SAFETY: called on the main thread; the system copies the block and keeps the sampler
    // alive until the user has chosen
    unsafe { NSColorSampler::new().showSamplerWithSelectionHandler(&handler) };
}

#[cfg(not(target_os = "macos"))]
pub fn pick(done: impl Fn(Option<String>) + 'static) {
    done(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_rounded_and_bounded() {
        assert_eq!(to_hex(0.0, 0.5, 1.0), "#0080ff");
        assert_eq!(to_hex(-0.2, 1.7, f64::NAN), "#00ff00");
        // a wide-gamut screen gives values a little outside of sRGB
        assert_eq!(to_hex(1.09, -0.23, -0.15), "#ff0000");
    }
}
