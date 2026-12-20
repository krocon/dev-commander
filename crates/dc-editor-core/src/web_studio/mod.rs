//! Frontend & Web Studio editor capabilities: full CSS Emmet expansion,
//! HTML Emmet wrap/tag balancing, and SVG inspection/formatting/optimization (Prompt 039).

use crate::structured::html::{expand_emmet, is_void_html_tag};
use serde::{Deserialize, Serialize};

mod emmet;
mod svg;
#[cfg(test)]
mod tests;

pub use emmet::{balance_html_tag, expand_css_emmet, wrap_with_emmet_abbreviation};
pub use svg::{SvgInspectInfo, format_svg, inspect_svg, optimize_svg};
