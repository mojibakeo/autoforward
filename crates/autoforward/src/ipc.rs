use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio_util::sync::CancellationToken;

use autoforward_core::ipc::{socket_path, IpcRequest, IpcResponse};

use crate::state::DaemonState;

pub struct IpcServer {
    listener: UnixListener,
    path: PathBuf,
}

impl IpcServer {
    pub fn bind() -> Result<Self> {
        Self::bind_at(&socket_path())
    }

    fn bind_at(path: &Path) -> Result<Self> {
        if path.exists() {
            std::fs::remove_file(path).ok();
        }

        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }

        let listener = UnixListener::bind(path)
            .with_context(|| format!("failed to bind IPC socket: {}", path.display()))?;

        tracing::info!("IPC server listening on {}", path.display());

        Ok(Self {
            listener,
            path: path.to_path_buf(),
        })
    }

    pub async fn serve(self, state: Arc<DaemonState>, shutdown: CancellationToken) {
        loop {
            tokio::select! {
                _ = shutdown.cancelled() => {
                    tracing::debug!("IPC server shutting down");
                    break;
                }
                result = self.listener.accept() => {
                    match result {
                        Ok((stream, _)) => {
                            let state = state.clone();
                            tokio::spawn(async move {
                                if let Err(e) = handle_client(stream, &state).await {
                                    tracing::debug!("IPC client error: {e}");
                                }
                            });
                        }
                        Err(e) => {
                            tracing::error!("IPC accept error: {e}");
                        }
                    }
                }
            }
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        if self.path.exists() {
            std::fs::remove_file(&self.path).ok();
            tracing::debug!("IPC socket cleaned up: {}", self.path.display());
        }
    }
}

async fn handle_client(stream: UnixStream, state: &DaemonState) -> Result<()> {
    let (reader, mut writer) = stream.into_split();
    let mut reader = BufReader::new(reader);
    let mut line = String::new();

    reader.read_line(&mut line).await?;

    let request: IpcRequest =
        serde_json::from_str(line.trim()).context("failed to parse IPC request")?;
    let response = state.handle_request(request);
    let response_json = serde_json::to_string(&response)?;

    writer.write_all(response_json.as_bytes()).await?;
    writer.write_all(b"\n").await?;
    writer.flush().await?;

    Ok(())
}

pub async fn send_request(request: IpcRequest) -> Result<IpcResponse> {
    send_request_to(&socket_path(), request).await
}

async fn send_request_to(path: &Path, request: IpcRequest) -> Result<IpcResponse> {
    let stream = UnixStream::connect(path).await.with_context(|| {
        format!(
            "failed to connect to daemon (is it running?): {}",
            path.display()
        )
    })?;

    let (reader, mut writer) = stream.into_split();

    let request_json = serde_json::to_string(&request)?;
    writer.write_all(request_json.as_bytes()).await?;
    writer.write_all(b"\n").await?;
    writer.flush().await?;

    let mut reader = BufReader::new(reader);
    let mut line = String::new();
    reader.read_line(&mut line).await?;

    let response: IpcResponse =
        serde_json::from_str(line.trim()).context("failed to parse IPC response")?;

    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_socket_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "autoforward-test-{name}-{}.sock",
            std::process::id()
        ))
    }

    #[tokio::test]
    async fn test_ipc_get_status() {
        let path = test_socket_path("get-status");
        let token = CancellationToken::new();
        let state = Arc::new(DaemonState::new(token.clone()));
        state.set_connected(true);

        let server = IpcServer::bind_at(&path).unwrap();
        let server_token = token.clone();

        let serve_handle = tokio::spawn({
            let state = state.clone();
            async move {
                server.serve(state, server_token).await;
            }
        });

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let response = send_request_to(&path, IpcRequest::GetStatus).await.unwrap();
        match response {
            IpcResponse::Status {
                tunnels, connected, ..
            } => {
                assert!(tunnels.is_empty());
                assert!(connected);
            }
            _ => panic!("expected Status response"),
        }

        token.cancel();
        serve_handle.await.unwrap();
    }

    #[tokio::test]
    async fn test_ipc_shutdown() {
        let path = test_socket_path("shutdown");
        let token = CancellationToken::new();
        let state = Arc::new(DaemonState::new(token.clone()));

        let server = IpcServer::bind_at(&path).unwrap();
        let server_token = token.clone();

        let serve_handle = tokio::spawn({
            let state = state.clone();
            async move {
                server.serve(state, server_token).await;
            }
        });

        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        let response = send_request_to(&path, IpcRequest::Shutdown).await.unwrap();
        assert!(matches!(response, IpcResponse::ShutdownAck));
        assert!(token.is_cancelled());

        serve_handle.await.unwrap();
    }

    #[tokio::test]
    async fn test_ipc_daemon_not_running() {
        let path = test_socket_path("not-running");
        std::fs::remove_file(&path).ok();

        let result = send_request_to(&path, IpcRequest::GetStatus).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_ipc_socket_cleanup_on_drop() {
        let path = test_socket_path("cleanup");

        {
            let _server = IpcServer::bind_at(&path).unwrap();
            assert!(path.exists());
        }
        assert!(!path.exists());
    }
}
