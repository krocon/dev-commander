//! Multi-session DAP tree coordinator (`crates/dc-debug`).
//!
//! Owns parent/child debug sessions created via DAP `startDebugging` reverse requests,
//! shared [`TcpAdapterServer`] processes (required by `vscode-js-debug`, `codelldb`, `delve`),
//! integrated terminal delegation for `runInTerminal` reverse requests, and cascading
//! teardown when a parent session stops.

use crate::client::{
    DapClient, DapHandshakeParams, ReverseRequestHooks, RunInTerminalRequest,
    RunInTerminalResponse, StartDebuggingRequest,
};
use crate::models::{
    AdapterTransportKind, BreakpointSpec, DebugAdapterKind, DebugEvent, DebugSessionSnapshot,
    DebugSessionState, LaunchConfiguration, OutputCategory,
};
use crate::transport::{
    AdapterOutputCallback, DEFAULT_TCP_CONNECT_TIMEOUT, DEFAULT_TCP_STARTUP_TIMEOUT,
    TcpAdapterServer, connect_tcp_with_retry,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;
use tokio::sync::{Mutex as AsyncMutex, broadcast, mpsc};
use tokio::task::JoinHandle;

const MANAGER_EVENT_CAPACITY: usize = 1024;

/// Boxed future returned by [`TerminalRunner`] implementations.
pub type TerminalRunnerFuture<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// Parameters forwarded from a DAP `runInTerminal` reverse request to a [`TerminalRunner`].
#[derive(Debug, Clone)]
pub struct TerminalSpawnRequest {
    pub session_id: String,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub args: Vec<String>,
    pub env: BTreeMap<String, Option<String>>,
    pub args_can_be_interpreted_by_shell: bool,
}

/// Abstraction for executing DAP `runInTerminal` reverse requests inside the IDE's
/// integrated terminal (`dc-shell::PtyManager`) without coupling `dc-debug` to Tauri or `dc-shell`.
pub trait TerminalRunner: Send + Sync {
    /// Spawns the requested command in an integrated terminal PTY and returns its PID and session ID.
    fn spawn_in_terminal(
        &self,
        request: TerminalSpawnRequest,
        on_output: Arc<dyn Fn(String) + Send + Sync>,
    ) -> TerminalRunnerFuture<RunInTerminalResponse>;

    /// Closes an integrated terminal session when its owning debug tree terminates.
    fn close_terminal(&self, _terminal_session_id: String) -> TerminalRunnerFuture<()> {
        Box::pin(async { Ok(()) })
    }
}

/// How to connect to or spawn the debug adapter for a root debug session.
#[derive(Debug, Clone)]
pub enum AdapterLaunchSpec {
    Stdio {
        command: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: BTreeMap<String, String>,
    },
    TcpServer {
        command: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: BTreeMap<String, String>,
        fixed_port: Option<u16>,
    },
    TcpAttach {
        addr: SocketAddr,
    },
}

impl AdapterLaunchSpec {
    /// Builds an [`AdapterLaunchSpec`] from a discovered adapter's transport kind and launch fields.
    pub fn from_transport(
        transport: AdapterTransportKind,
        command: PathBuf,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: BTreeMap<String, String>,
    ) -> Self {
        match transport {
            AdapterTransportKind::Stdio => Self::Stdio {
                command,
                args,
                cwd,
                env,
            },
            AdapterTransportKind::TcpServer => Self::TcpServer {
                command,
                args,
                cwd,
                env,
                fixed_port: None,
            },
            AdapterTransportKind::TcpAttach => Self::TcpServer {
                command,
                args,
                cwd,
                env,
                fixed_port: None,
            },
        }
    }
}

struct SessionTreeContext {
    root_session_id: String,
    tcp_server: Option<Arc<TcpAdapterServer>>,
    tcp_attach_addr: Option<SocketAddr>,
    breakpoints_by_file: AsyncMutex<BTreeMap<String, Vec<BreakpointSpec>>>,
    exception_filters: AsyncMutex<Vec<String>>,
    terminal_sessions: AsyncMutex<Vec<String>>,
    background_tasks: AsyncMutex<Vec<JoinHandle<()>>>,
}

struct ManagedSessionEntry {
    client: Arc<DapClient>,
    parent_session_id: Option<String>,
    tree: Arc<SessionTreeContext>,
    event_relay: JoinHandle<()>,
}

/// Manages active DAP debug sessions, parent/child session trees, TCP adapter servers,
/// reverse-request handling (`startDebugging`, `runInTerminal`), and cascading teardown.
pub struct DebugSessionManager {
    sessions: Arc<AsyncMutex<HashMap<String, ManagedSessionEntry>>>,
    events: broadcast::Sender<DebugEvent>,
    next_id: AtomicU64,
    terminal_runner: Arc<std::sync::RwLock<Option<Arc<dyn TerminalRunner>>>>,
    request_timeout: Duration,
}

impl Default for DebugSessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DebugSessionManager {
    /// Creates an empty [`DebugSessionManager`].
    pub fn new() -> Self {
        let (events, _) = broadcast::channel(MANAGER_EVENT_CAPACITY);
        Self {
            sessions: Arc::new(AsyncMutex::new(HashMap::new())),
            events,
            next_id: AtomicU64::new(1),
            terminal_runner: Arc::new(std::sync::RwLock::new(None)),
            request_timeout: Duration::from_secs(15),
        }
    }

    /// Installs the [`TerminalRunner`] synchronously during builder construction.
    pub fn with_terminal_runner(self, runner: Arc<dyn TerminalRunner>) -> Self {
        if let Ok(mut guard) = self.terminal_runner.write() {
            *guard = Some(runner);
        }
        self
    }

    /// Overrides the per-request DAP timeout for newly created sessions.
    pub fn with_request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Installs the [`TerminalRunner`] used to serve DAP `runInTerminal` reverse requests.
    pub async fn set_terminal_runner(&self, runner: Arc<dyn TerminalRunner>) {
        if let Ok(mut guard) = self.terminal_runner.write() {
            *guard = Some(runner);
        }
    }

    /// Subscribes to the unified event stream covering all root and child sessions.
    pub fn subscribe(&self) -> broadcast::Receiver<DebugEvent> {
        self.events.subscribe()
    }

    /// Allocates a unique debug session identifier.
    pub fn allocate_session_id(&self) -> String {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        format!("dap-session-{id}")
    }

    /// Starts a new root debug session, wiring `startDebugging` child-session spawning and
    /// `runInTerminal` terminal delegation, and executing the universal DAP 1.60 handshake.
    pub async fn start_root_session(
        self: &Arc<Self>,
        adapter_kind: DebugAdapterKind,
        launch_spec: AdapterLaunchSpec,
        config: &LaunchConfiguration,
        initial_breakpoints: &[BreakpointSpec],
        initial_exception_filters: &[String],
    ) -> DcResult<DebugSessionSnapshot> {
        let session_id = self.allocate_session_id();
        self.start_root_session_with_id(
            session_id,
            adapter_kind,
            launch_spec,
            config,
            initial_breakpoints,
            initial_exception_filters,
        )
        .await
    }

    /// Variant of [`Self::start_root_session`] accepting a pre-allocated `session_id` so callers
    /// can scope event subscribers to the new session tree before handshake begins.
    pub async fn start_root_session_with_id(
        self: &Arc<Self>,
        session_id: String,
        adapter_kind: DebugAdapterKind,
        launch_spec: AdapterLaunchSpec,
        config: &LaunchConfiguration,
        initial_breakpoints: &[BreakpointSpec],
        initial_exception_filters: &[String],
    ) -> DcResult<DebugSessionSnapshot> {
        let session_name = if config.name.trim().is_empty() {
            adapter_kind.display_name().to_owned()
        } else {
            config.name.clone()
        };

        let mut by_file: BTreeMap<String, Vec<BreakpointSpec>> = BTreeMap::new();
        for bp in initial_breakpoints {
            by_file
                .entry(bp.file_path.clone())
                .or_default()
                .push(bp.clone());
        }

        let (start_dbg_tx, start_dbg_rx) = mpsc::unbounded_channel::<StartDebuggingRequest>();
        let (run_term_tx, run_term_rx) = mpsc::unbounded_channel::<RunInTerminalRequest>();
        let start_dbg_weak = start_dbg_tx.downgrade();
        let run_term_weak = run_term_tx.downgrade();
        let hooks = ReverseRequestHooks {
            start_debugging: Some(start_dbg_tx),
            run_in_terminal: Some(run_term_tx),
        };

        let (client, tcp_server, tcp_attach_addr) = match launch_spec {
            AdapterLaunchSpec::Stdio {
                command,
                args,
                cwd,
                env,
            } => {
                let cli = DapClient::spawn_stdio_with_hooks(
                    &session_id,
                    None,
                    &session_name,
                    adapter_kind,
                    &command,
                    &args,
                    cwd.as_deref(),
                    &env,
                    hooks.clone(),
                )?
                .with_request_timeout(self.request_timeout);
                (Arc::new(cli), None, None)
            }
            AdapterLaunchSpec::TcpServer {
                command,
                args,
                cwd,
                env,
                fixed_port,
            } => {
                let sid_out = session_id.clone();
                let ev_out = self.events.clone();
                let output_cb: AdapterOutputCallback = Arc::new(move |is_stderr, line| {
                    let _ = ev_out.send(DebugEvent::Output {
                        session_id: sid_out.clone(),
                        category: if is_stderr {
                            OutputCategory::Stderr
                        } else {
                            OutputCategory::Console
                        },
                        output: format!("{line}\n"),
                        source: None,
                        line: None,
                    });
                });
                let server = Arc::new(
                    TcpAdapterServer::spawn(
                        &command,
                        &args,
                        cwd.as_deref(),
                        &env,
                        fixed_port,
                        DEFAULT_TCP_STARTUP_TIMEOUT,
                        Some(output_cb),
                    )
                    .await?,
                );
                let stream = match server.connect(DEFAULT_TCP_CONNECT_TIMEOUT).await {
                    Ok(s) => s,
                    Err(err) => {
                        server.shutdown().await;
                        return Err(err);
                    }
                };
                let cli = DapClient::from_tcp_stream(
                    &session_id,
                    None,
                    &session_name,
                    adapter_kind,
                    stream,
                    hooks.clone(),
                )
                .with_request_timeout(self.request_timeout);
                (Arc::new(cli), Some(server), None)
            }
            AdapterLaunchSpec::TcpAttach { addr } => {
                let stream = connect_tcp_with_retry(addr, DEFAULT_TCP_CONNECT_TIMEOUT).await?;
                let cli = DapClient::from_tcp_stream(
                    &session_id,
                    None,
                    &session_name,
                    adapter_kind,
                    stream,
                    hooks.clone(),
                )
                .with_request_timeout(self.request_timeout);
                (Arc::new(cli), None, Some(addr))
            }
        };

        // Drop the local `hooks` strong senders so only live `DapClient` instances hold strong
        // channel senders; once all sessions in the tree stop, channels close naturally.
        drop(hooks);

        let tree = Arc::new(SessionTreeContext {
            root_session_id: session_id.clone(),
            tcp_server,
            tcp_attach_addr,
            breakpoints_by_file: AsyncMutex::new(by_file.clone()),
            exception_filters: AsyncMutex::new(initial_exception_filters.to_vec()),
            terminal_sessions: AsyncMutex::new(Vec::new()),
            background_tasks: AsyncMutex::new(Vec::new()),
        });

        // Register root session before handshake so `startDebugging` emitted during `launch`
        // (which vscode-js-debug ALWAYS does!) finds the parent entry immediately.
        let event_relay = self.spawn_event_relay(&client);
        {
            let mut guard = self.sessions.lock().await;
            guard.insert(
                session_id.clone(),
                ManagedSessionEntry {
                    client: Arc::clone(&client),
                    parent_session_id: None,
                    tree: Arc::clone(&tree),
                    event_relay,
                },
            );
        }

        // Spawn reverse-request loops for this tree using weak manager & sender handles so no
        // Arc cycle or lingering sender can leak tasks after `stop_session_tree`.
        let start_dbg_loop = self.spawn_start_debugging_loop(
            start_dbg_rx,
            start_dbg_weak,
            run_term_weak,
            Arc::clone(&tree),
        );
        let run_term_loop = self.spawn_run_in_terminal_loop(run_term_rx, Arc::clone(&tree));
        {
            let mut tasks = tree.background_tasks.lock().await;
            tasks.push(start_dbg_loop);
            tasks.push(run_term_loop);
        }

        let launch_arguments = config.to_dap_arguments_for_adapter(adapter_kind);
        let adapter_id = launch_arguments
            .get("type")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| adapter_kind.adapter_id())
            .to_owned();

        let handshake_res = client
            .perform_handshake(DapHandshakeParams {
                adapter_id: &adapter_id,
                request_kind: config.request,
                launch_arguments,
                breakpoints_by_file: &by_file,
                exception_filters: initial_exception_filters,
            })
            .await;

        if let Err(err) = handshake_res {
            let _ = self.stop_session_tree(&session_id, false).await;
            return Err(err);
        }

        let snapshot = self.refresh_session_snapshot(&session_id).await?;
        let _ = self.events.send(DebugEvent::SessionStarted {
            session: Box::new(snapshot.clone()),
        });
        Ok(snapshot)
    }

    fn spawn_event_relay(&self, client: &Arc<DapClient>) -> JoinHandle<()> {
        let mut rx = client.subscribe();
        let manager_events = self.events.clone();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => {
                        let _ = manager_events.send(ev);
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        })
    }

    fn spawn_start_debugging_loop(
        self: &Arc<Self>,
        mut rx: mpsc::UnboundedReceiver<StartDebuggingRequest>,
        start_dbg_weak: mpsc::WeakUnboundedSender<StartDebuggingRequest>,
        run_term_weak: mpsc::WeakUnboundedSender<RunInTerminalRequest>,
        tree: Arc<SessionTreeContext>,
    ) -> JoinHandle<()> {
        let mgr_weak: Weak<Self> = Arc::downgrade(self);
        let tree_weak: Weak<SessionTreeContext> = Arc::downgrade(&tree);
        tokio::spawn(async move {
            while let Some(req) = rx.recv().await {
                let Some(mgr_c) = mgr_weak.upgrade() else {
                    break;
                };
                let child_hooks = ReverseRequestHooks {
                    start_debugging: start_dbg_weak.upgrade(),
                    run_in_terminal: run_term_weak.upgrade(),
                };
                let child_handle = tokio::spawn(async move {
                    mgr_c.handle_child_start_debugging(req, child_hooks).await;
                });
                if let Some(tree_c) = tree_weak.upgrade() {
                    let mut tasks = tree_c.background_tasks.lock().await;
                    tasks.retain(|h| !h.is_finished());
                    tasks.push(child_handle);
                }
            }
        })
    }

    async fn handle_child_start_debugging(
        self: &Arc<Self>,
        req: StartDebuggingRequest,
        hooks: ReverseRequestHooks,
    ) {
        let parent_info = {
            let guard = self.sessions.lock().await;
            guard.get(&req.parent_session_id).map(|entry| {
                (
                    Arc::clone(&entry.client),
                    Arc::clone(&entry.tree),
                    entry.client.adapter_kind(),
                )
            })
        };

        let Some((parent_client, tree, parent_kind)) = parent_info else {
            let _ = req.reply_tx.send(Err(format!(
                "Parent debug session '{}' not found for startDebugging",
                req.parent_session_id
            )));
            return;
        };

        let child_stream = if let Some(ref server) = tree.tcp_server {
            server.connect(DEFAULT_TCP_CONNECT_TIMEOUT).await
        } else if let Some(addr) = tree.tcp_attach_addr {
            connect_tcp_with_retry(addr, DEFAULT_TCP_CONNECT_TIMEOUT).await
        } else {
            Err(DcError::new(
                DcErrorCode::InvalidInput,
                "startDebugging child session requires a TCP DAP server transport",
            ))
        };

        let stream = match child_stream {
            Ok(s) => s,
            Err(err) => {
                let _ = req.reply_tx.send(Err(err.message));
                return;
            }
        };

        let child_id = self.allocate_session_id();
        let child_type = req
            .configuration
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or(parent_kind.adapter_id())
            .to_owned();
        let child_kind = DebugAdapterKind::from_launch_type(&child_type).unwrap_or(parent_kind);
        let child_name = req
            .configuration
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{} (child)", parent_client.name()));

        let child_client = Arc::new(
            DapClient::from_tcp_stream(
                &child_id,
                Some(req.parent_session_id.clone()),
                &child_name,
                child_kind,
                stream,
                hooks,
            )
            .with_request_timeout(self.request_timeout),
        );

        let event_relay = self.spawn_event_relay(&child_client);
        parent_client.add_child_session_id(&child_id);
        {
            let mut guard = self.sessions.lock().await;
            guard.insert(
                child_id.clone(),
                ManagedSessionEntry {
                    client: Arc::clone(&child_client),
                    parent_session_id: Some(req.parent_session_id.clone()),
                    tree: Arc::clone(&tree),
                    event_relay,
                },
            );
        }

        // Emit SessionStarted immediately so the UI shows the child under its parent.
        let _ = self.events.send(DebugEvent::SessionStarted {
            session: Box::new(child_client.snapshot()),
        });

        // Acknowledge `startDebugging` to the parent BEFORE waiting on the child's full launch
        // response so adapters awaiting the reverse-request ack cannot deadlock.
        let _ = req.reply_tx.send(Ok(()));

        let breakpoints = tree.breakpoints_by_file.lock().await.clone();
        let exc_filters = tree.exception_filters.lock().await.clone();

        if let Err(err) = child_client
            .perform_handshake(DapHandshakeParams {
                adapter_id: &child_type,
                request_kind: req.request_kind,
                launch_arguments: req.configuration,
                breakpoints_by_file: &breakpoints,
                exception_filters: &exc_filters,
            })
            .await
        {
            let _ = self.events.send(DebugEvent::Output {
                session_id: child_id.clone(),
                category: OutputCategory::Stderr,
                output: format!(
                    "[DAP] Child session '{child_name}' handshake failed: {}\n",
                    err.message
                ),
                source: None,
                line: None,
            });
            let _ = self.events.send(DebugEvent::StateChanged {
                session_id: child_id,
                state: DebugSessionState::Error,
                message: Some(err.message),
            });
        }
    }

    fn spawn_run_in_terminal_loop(
        self: &Arc<Self>,
        mut rx: mpsc::UnboundedReceiver<RunInTerminalRequest>,
        tree: Arc<SessionTreeContext>,
    ) -> JoinHandle<()> {
        let mgr_weak: Weak<Self> = Arc::downgrade(self);
        let tree_weak: Weak<SessionTreeContext> = Arc::downgrade(&tree);
        tokio::spawn(async move {
            while let Some(req) = rx.recv().await {
                let Some(mgr) = mgr_weak.upgrade() else {
                    break;
                };
                let Some(tree_c) = tree_weak.upgrade() else {
                    break;
                };
                let runner = mgr.terminal_runner.read().ok().and_then(|g| g.clone());
                let events = mgr.events.clone();
                let tree_for_task = Arc::clone(&tree_c);
                let handler = tokio::spawn(async move {
                    let Some(runner) = runner else {
                        let _ = req.reply_tx.send(Err(
                            "Integrated terminal runner is not configured for runInTerminal"
                                .to_owned(),
                        ));
                        return;
                    };
                    let sid_out = req.session_id.clone();
                    let ev_out = events.clone();
                    let on_output: Arc<dyn Fn(String) + Send + Sync> = Arc::new(move |chunk| {
                        let _ = ev_out.send(DebugEvent::Output {
                            session_id: sid_out.clone(),
                            category: OutputCategory::Stdout,
                            output: chunk,
                            source: None,
                            line: None,
                        });
                    });

                    let res = runner
                        .spawn_in_terminal(
                            TerminalSpawnRequest {
                                session_id: req.session_id,
                                title: req.title,
                                cwd: req.cwd,
                                args: req.args,
                                env: req.env,
                                args_can_be_interpreted_by_shell: req
                                    .args_can_be_interpreted_by_shell,
                            },
                            on_output,
                        )
                        .await;
                    if let Ok(ref resp) = res
                        && let Some(ref term_id) = resp.terminal_session_id
                    {
                        // Track terminal ID for teardown; `DapClient` emits the single
                        // `DebugEvent::RunInTerminal` event once when replying to the adapter.
                        tree_for_task
                            .terminal_sessions
                            .lock()
                            .await
                            .push(term_id.clone());
                    }
                    let _ = req.reply_tx.send(res);
                });
                let mut tasks = tree_c.background_tasks.lock().await;
                tasks.retain(|h| !h.is_finished());
                tasks.push(handler);
            }
        })
    }

    /// Returns the [`DapClient`] for any active session (root or child).
    pub async fn get_client(&self, session_id: &str) -> DcResult<Arc<DapClient>> {
        let guard = self.sessions.lock().await;
        guard
            .get(session_id)
            .map(|e| Arc::clone(&e.client))
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Active debug session not found: '{session_id}'"),
                )
            })
    }

    /// Returns snapshots for all currently registered sessions (roots and children).
    pub async fn list_sessions(&self) -> Vec<DebugSessionSnapshot> {
        let guard = self.sessions.lock().await;
        let mut list: Vec<DebugSessionSnapshot> =
            guard.values().map(|e| e.client.snapshot()).collect();
        list.sort_by(|a, b| a.session_id.cmp(&b.session_id));
        list
    }

    /// Refreshes threads, stack frames, and scopes if the session is paused, returning a fresh snapshot.
    pub async fn refresh_session_snapshot(
        &self,
        session_id: &str,
    ) -> DcResult<DebugSessionSnapshot> {
        self.refresh_session_snapshot_for_thread(session_id, None)
            .await
    }

    /// Refreshes threads, stack frames, and scopes for `thread_id` (when specified) if paused.
    pub async fn refresh_session_snapshot_for_thread(
        &self,
        session_id: &str,
        thread_id: Option<u64>,
    ) -> DcResult<DebugSessionSnapshot> {
        let client = self.get_client(session_id).await?;
        Ok(refresh_client_snapshot_for_thread(&client, thread_id).await)
    }

    /// Syncs source breakpoints for `file_path` to `session_id` and all active sessions in its tree.
    pub async fn sync_breakpoints(
        &self,
        session_id: &str,
        file_path: &str,
        breakpoints: &[BreakpointSpec],
    ) -> DcResult<Vec<BreakpointSpec>> {
        let (target_client, tree, sibling_clients) = {
            let guard = self.sessions.lock().await;
            let entry = guard.get(session_id).ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Active debug session not found: '{session_id}'"),
                )
            })?;
            let root_id = entry.tree.root_session_id.clone();
            let others: Vec<Arc<DapClient>> = guard
                .iter()
                .filter(|(id, e)| id.as_str() != session_id && e.tree.root_session_id == root_id)
                .map(|(_, e)| Arc::clone(&e.client))
                .collect();
            (Arc::clone(&entry.client), Arc::clone(&entry.tree), others)
        };

        {
            let mut bp_map = tree.breakpoints_by_file.lock().await;
            if breakpoints.is_empty() {
                bp_map.remove(file_path);
            } else {
                bp_map.insert(file_path.to_owned(), breakpoints.to_vec());
            }
        }

        let enabled: Vec<BreakpointSpec> = breakpoints
            .iter()
            .filter(|bp| bp.enabled)
            .cloned()
            .collect();
        let primary_res = target_client.set_breakpoints(file_path, &enabled).await?;
        let mut merged = primary_res;

        // Propagate to child/sibling sessions in the same debug tree (e.g. vscode-js-debug children).
        for other in sibling_clients {
            if matches!(
                other.state(),
                DebugSessionState::Terminated | DebugSessionState::Error
            ) {
                continue;
            }
            if let Ok(other_res) = other.set_breakpoints(file_path, &enabled).await {
                for (dst, src) in merged.iter_mut().zip(other_res.iter()) {
                    if !dst.verified && src.verified {
                        *dst = src.clone();
                    }
                }
            }
        }

        Ok(merged)
    }

    /// Syncs DAP `setExceptionBreakpoints` across the target session and all active sessions in its tree.
    pub async fn set_exception_breakpoints(
        &self,
        session_id: &str,
        filters: &[String],
    ) -> DcResult<()> {
        let (tree, clients) = {
            let guard = self.sessions.lock().await;
            let entry = guard.get(session_id).ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Active debug session not found: '{session_id}'"),
                )
            })?;
            let root_id = entry.tree.root_session_id.clone();
            let all: Vec<Arc<DapClient>> = guard
                .values()
                .filter(|e| e.tree.root_session_id == root_id)
                .map(|e| Arc::clone(&e.client))
                .collect();
            (Arc::clone(&entry.tree), all)
        };

        {
            let mut guard = tree.exception_filters.lock().await;
            *guard = filters.to_vec();
        }

        for cli in clients {
            if matches!(
                cli.state(),
                DebugSessionState::Terminated | DebugSessionState::Error
            ) {
                continue;
            }
            let _ = cli.set_exception_breakpoints(filters).await;
        }
        Ok(())
    }

    /// Terminates or disconnects `session_id` and recursively terminates all descendant child sessions.
    /// When `session_id` is a root session, also terminates its shared [`TcpAdapterServer`] and
    /// closes any integrated terminal sessions spawned via `runInTerminal`.
    pub async fn stop_session_tree(
        &self,
        session_id: &str,
        prefer_terminate_request: bool,
    ) -> DcResult<DebugSessionSnapshot> {
        let to_remove = self.collect_descendants_postorder(session_id).await;
        if to_remove.is_empty() {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Active debug session not found: '{session_id}'"),
            ));
        }

        let mut last_snapshot: Option<DebugSessionSnapshot> = None;
        let mut root_tree_to_shutdown: Option<Arc<SessionTreeContext>> = None;

        for sid in to_remove {
            let removed = {
                let mut guard = self.sessions.lock().await;
                let entry = guard.remove(&sid);
                if let Some(ref e) = entry
                    && let Some(ref parent_id) = e.parent_session_id
                    && let Some(parent_entry) = guard.get(parent_id)
                {
                    parent_entry.client.remove_child_session_id(&sid);
                }
                entry
            };

            if let Some(entry) = removed {
                if entry.tree.root_session_id == sid {
                    root_tree_to_shutdown = Some(Arc::clone(&entry.tree));
                }
                let caps = entry.client.capabilities();
                if prefer_terminate_request && caps.supports_terminate_request {
                    let _ =
                        tokio::time::timeout(Duration::from_secs(2), entry.client.terminate(false))
                            .await;
                }
                let _ = tokio::time::timeout(Duration::from_secs(2), entry.client.disconnect(true))
                    .await;
                let _ = entry.client.shutdown().await;
                entry.event_relay.abort();

                let snap = entry.client.snapshot();
                if sid == session_id {
                    last_snapshot = Some(snap);
                }
                let _ = self.events.send(DebugEvent::SessionRemoved {
                    session_id: sid,
                    parent_session_id: entry.parent_session_id,
                });
            }
        }

        if let Some(tree) = root_tree_to_shutdown {
            {
                let mut tasks = tree.background_tasks.lock().await;
                for handle in tasks.drain(..) {
                    handle.abort();
                }
            }
            if let Some(ref server) = tree.tcp_server {
                server.shutdown().await;
            }
            let runner = self.terminal_runner.read().ok().and_then(|g| g.clone());
            if let Some(runner) = runner {
                let term_ids: Vec<String> = tree.terminal_sessions.lock().await.drain(..).collect();
                for tid in term_ids {
                    let _ = runner.close_terminal(tid).await;
                }
            }
        }

        last_snapshot.ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("Active debug session not found: '{session_id}'"),
            )
        })
    }

    async fn collect_descendants_postorder(&self, root_id: &str) -> Vec<String> {
        let guard = self.sessions.lock().await;
        if !guard.contains_key(root_id) {
            return Vec::new();
        }
        let mut children_map: HashMap<String, Vec<String>> = HashMap::new();
        for (sid, entry) in guard.iter() {
            if let Some(ref pid) = entry.parent_session_id {
                children_map
                    .entry(pid.clone())
                    .or_default()
                    .push(sid.clone());
            }
        }
        let mut out = Vec::new();
        let mut stack: Vec<(String, bool)> = vec![(root_id.to_owned(), false)];
        while let Some((node, visited)) = stack.pop() {
            if visited {
                out.push(node);
            } else {
                stack.push((node.clone(), true));
                if let Some(kids) = children_map.get(&node) {
                    for kid in kids {
                        stack.push((kid.clone(), false));
                    }
                }
            }
        }
        out
    }

    /// Shuts down every active debug session and adapter server cleanly.
    pub async fn shutdown_all(&self) {
        let roots: Vec<String> = {
            let guard = self.sessions.lock().await;
            guard
                .iter()
                .filter(|(_, e)| e.parent_session_id.is_none())
                .map(|(id, _)| id.clone())
                .collect()
        };
        for root in roots {
            let _ = self.stop_session_tree(&root, false).await;
        }
        // Clean up any orphaned sessions if any remained.
        let remaining: Vec<String> = self.sessions.lock().await.keys().cloned().collect();
        for sid in remaining {
            let _ = self.stop_session_tree(&sid, false).await;
        }
    }
}

/// Refreshes threads, top stack frames, and scopes for a paused [`DapClient`].
pub async fn refresh_client_snapshot(client: &DapClient) -> DebugSessionSnapshot {
    refresh_client_snapshot_for_thread(client, None).await
}

/// Refreshes threads, stack frames, and scopes for `requested_thread_id` (or the active thread)
/// on a paused [`DapClient`].
pub async fn refresh_client_snapshot_for_thread(
    client: &DapClient,
    requested_thread_id: Option<u64>,
) -> DebugSessionSnapshot {
    let mut snap = client.snapshot();
    if snap.state == DebugSessionState::Paused
        && let Ok(threads) = client.threads().await
    {
        let active_tid = requested_thread_id
            .or(snap.active_thread_id)
            .or_else(|| threads.first().map(|t| t.id));
        if let Some(tid) = active_tid {
            client.set_active_thread_id(tid);
            if let Ok(frames) = client.stack_trace(tid, Some(0), Some(50)).await
                && let Some(top) = frames.first()
            {
                let _ = client.scopes(top.id).await;
            }
        }
        snap = client.snapshot();
    }
    snap
}
