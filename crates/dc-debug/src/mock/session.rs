use super::MockDapServer;
use crate::client::DapClient;
use crate::models::DebugAdapterKind;
use dc_core::DcResult;
use tokio::task::JoinHandle;

/// Ready-to-use in-process debug session pairing a [`DapClient`] with a [`MockDapServer`]
/// connected over bidirectional `tokio::io::duplex` streams.
pub struct MockDapSession {
    client: DapClient,
    server_handle: JoinHandle<DcResult<()>>,
}

impl MockDapSession {
    /// Spawns a [`MockDapServer`] on the Tokio runtime and connects a [`DapClient`] over duplex streams.
    pub fn spawn(session_id: impl Into<String>) -> Self {
        Self::spawn_with_server(session_id, MockDapServer::new())
    }

    /// Spawns a custom [`MockDapServer`] instance connected to a [`DapClient`] over duplex streams.
    pub fn spawn_with_server(session_id: impl Into<String>, server: MockDapServer) -> Self {
        let (client_to_server_w, client_to_server_r) = tokio::io::duplex(64 * 1024);
        let (server_to_client_w, server_to_client_r) = tokio::io::duplex(64 * 1024);

        let server_handle =
            tokio::spawn(async move { server.run(client_to_server_r, server_to_client_w).await });

        let client = DapClient::from_io(
            session_id,
            "Mock DAP Session",
            DebugAdapterKind::Mock,
            server_to_client_r,
            client_to_server_w,
        );

        Self {
            client,
            server_handle,
        }
    }

    /// Borrows the connected [`DapClient`].
    pub fn client(&self) -> &DapClient {
        &self.client
    }

    /// Consumes the session and returns its underlying [`DapClient`] and server task handle.
    pub fn into_parts(self) -> (DapClient, JoinHandle<DcResult<()>>) {
        (self.client, self.server_handle)
    }

    /// Gracefully shuts down the client and aborts/joins the mock server task.
    pub async fn shutdown(self) -> DcResult<()> {
        let _ = self.client.shutdown().await;
        self.server_handle.abort();
        Ok(())
    }
}
