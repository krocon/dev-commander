//! Asynchronous Debug Adapter Protocol (DAP 1.60+) client over stdio, TCP, or in-memory streams.

mod dispatch;
mod execution;
mod inspection;
#[cfg(test)]
mod tests;
mod transport;
mod types;

pub use types::*;

use crate::advanced::{
    DataBreakpoint, DataBreakpointAccess, DisassemblyInstruction, FunctionBreakpoint, GotoTarget,
    HexMemorySnapshot, StepInTarget, build_hex_memory_rows,
};
use crate::models::{
    BreakpointSpec, DebugAdapterKind, DebugEvaluateContext, DebugEvent, DebugScope,
    DebugSessionSnapshot, DebugSessionState, DebugStackFrame, DebugThread, DebugVariable,
    ExceptionBreakpointFilter, LaunchRequestKind, OutputCategory, ThreadState,
    WatchEvaluationResult,
};
use crate::protocol::{
    DapCapabilities, DapEventMessage, DapInitializeArgs, DapMessage, DapRequest, DapResponse,
    encode_dap_message, read_dap_message,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;

const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const EVENT_CHANNEL_CAPACITY: usize = 512;

type PendingMap = Arc<AsyncMutex<HashMap<u64, oneshot::Sender<DcResult<DapResponse>>>>>;

/// Asynchronous DAP 1.60+ client supporting child-process stdio, TCP sockets, and `tokio::io::duplex`.
pub struct DapClient {
    session_id: String,
    name: String,
    adapter_kind: DebugAdapterKind,
    next_seq: Arc<AtomicU64>,
    write_tx: mpsc::UnboundedSender<Vec<u8>>,
    pending: PendingMap,
    capabilities: Arc<RwLock<DapCapabilities>>,
    runtime: Arc<RwLock<SessionRuntimeState>>,
    events: broadcast::Sender<DebugEvent>,
    request_timeout: Duration,
    child: AsyncMutex<Option<Child>>,
    tasks: AsyncMutex<Vec<JoinHandle<()>>>,
}

use dispatch::*;
