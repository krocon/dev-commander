mod debug_adapters;
mod debug_control;
mod debug_session;
mod http;
mod registry;
mod testing;
#[cfg(test)]
mod tests;

pub use debug_adapters::*;
pub use debug_control::*;
pub use debug_session::*;
pub use http::*;
pub use registry::*;
pub use testing::*;

use dc_core::{DcError, DcErrorCode};

pub(super) fn join_err(err: tokio::task::JoinError) -> DcError {
    DcError::new(DcErrorCode::Internal, format!("task join error: {err}"))
}
