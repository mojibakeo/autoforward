use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use autoforward_core::ipc::{IpcRequest, IpcResponse, TunnelInfo};
use tokio_util::sync::CancellationToken;

pub struct DaemonState {
    tunnels: Mutex<Vec<TunnelInfo>>,
    start_time: Instant,
    connected: AtomicBool,
    shutdown_token: CancellationToken,
}

impl DaemonState {
    pub fn new(shutdown_token: CancellationToken) -> Self {
        Self {
            tunnels: Mutex::new(Vec::new()),
            start_time: Instant::now(),
            connected: AtomicBool::new(false),
            shutdown_token,
        }
    }

    pub fn handle_request(&self, request: IpcRequest) -> IpcResponse {
        match request {
            IpcRequest::GetStatus => {
                let tunnels = self.tunnels.lock().unwrap().clone();
                IpcResponse::Status {
                    tunnels,
                    uptime_secs: self.start_time.elapsed().as_secs(),
                    connected: self.connected.load(Ordering::Relaxed),
                }
            }
            IpcRequest::Shutdown => {
                self.shutdown_token.cancel();
                IpcResponse::ShutdownAck
            }
        }
    }

    pub fn set_connected(&self, connected: bool) {
        self.connected.store(connected, Ordering::Relaxed);
    }

    pub fn update_tunnels(&self, tunnels: Vec<TunnelInfo>) {
        *self.tunnels.lock().unwrap() = tunnels;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_handle_get_status() {
        let token = CancellationToken::new();
        let state = DaemonState::new(token.clone());
        state.set_connected(true);
        state.update_tunnels(vec![TunnelInfo {
            local_port: 3000,
            remote_port: 3000,
            process_name: Some("node".to_string()),
        }]);

        let response = state.handle_request(IpcRequest::GetStatus);
        match response {
            IpcResponse::Status {
                tunnels, connected, ..
            } => {
                assert_eq!(tunnels.len(), 1);
                assert_eq!(tunnels[0].local_port, 3000);
                assert!(connected);
            }
            _ => panic!("expected Status response"),
        }
    }

    #[test]
    fn test_handle_shutdown() {
        let token = CancellationToken::new();
        let state = DaemonState::new(token.clone());

        assert!(!token.is_cancelled());
        let response = state.handle_request(IpcRequest::Shutdown);
        assert!(matches!(response, IpcResponse::ShutdownAck));
        assert!(token.is_cancelled());
    }

    #[test]
    fn test_initial_state() {
        let token = CancellationToken::new();
        let state = DaemonState::new(token);

        let response = state.handle_request(IpcRequest::GetStatus);
        match response {
            IpcResponse::Status {
                tunnels, connected, ..
            } => {
                assert!(tunnels.is_empty());
                assert!(!connected);
            }
            _ => panic!("expected Status response"),
        }
    }
}
