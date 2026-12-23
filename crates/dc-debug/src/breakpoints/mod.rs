//! Breakpoint manager with Visual Studio-style Breakpoint Groups, Mute All,
//! hit-count evaluation, logpoint message interpolation, and WebStorm-style inline value extraction.

mod evaluation;
mod inline_values;
mod manager;
#[cfg(test)]
mod tests;

pub use evaluation::{
    interpolate_logpoint, interpolate_logpoint_from_variables, matches_hit_condition,
};
pub use inline_values::extract_inline_values;
pub use manager::{
    BreakpointGroup, BreakpointGroupSummary, BreakpointManager, BreakpointUpdate,
    ToggleBreakpointResult,
};
