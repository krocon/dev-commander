//! Tauri-free Jupyter Notebook (`.ipynb`) engine for Dev Commander (Follow-up 037).
//!
//! Provides:
//! - Lossless nbformat v4 parser, revision tracker, and atomic serializer (`nbformat`)
//! - Cross-platform, Workspace-Trust-aware Jupyter kernel discovery (`kernels`)
//! - Pure-Rust async Tokio ZMTP 3.0 (`DEALER` / `SUB`) transport (`zmtp`)
//! - Wire-faithful Jupyter Kernel Messaging Protocol v5.3 with HMAC-SHA256 (`protocol`)
//! - Managed kernel session lifecycle with streaming outputs (`session`)

pub mod kernels;
pub mod models;
pub mod nbformat;
pub mod protocol;
pub mod session;
pub mod zmtp;

pub use kernels::{KernelDiscoveryOptions, discover_kernels, discover_kernels_with_options};
pub use models::{
    NotebookCell, NotebookCellType, NotebookDocument, NotebookExecutionResult,
    NotebookExecutionState, NotebookKernelSource, NotebookKernelSpec, NotebookOutput,
    NotebookOutputKind, NotebookSaveResult, NotebookSessionInfo, NotebookStreamEvent,
};
pub use nbformat::{
    MAX_NOTEBOOK_BYTES, compute_notebook_revision, load_notebook_file, parse_notebook_str,
    save_notebook_file, serialize_notebook_pretty,
};
pub use session::NotebookKernelManager;
