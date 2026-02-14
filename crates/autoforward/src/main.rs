mod agent_detector;
mod cli;
mod detector;
mod ipc;
mod reconnect;
mod ssh;
mod state;
mod tunnel;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

use autoforward_core::config::Config;
use autoforward_core::filter::PortFilter;
use autoforward_core::ipc::{IpcRequest, IpcResponse, TunnelInfo};
use autoforward_core::types::DetectionMode;

use crate::agent_detector::AgentDetector;
use crate::cli::Cli;
use crate::detector::{PollingDetector, PortDetector};
use crate::ipc::IpcServer;
use crate::reconnect::ReconnectPolicy;
use crate::ssh::SshSession;
use crate::state::DaemonState;
use crate::tunnel::TunnelManager;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = <Cli as clap::Parser>::parse();

    let config_path = cli.config.unwrap_or_else(Config::default_path);

    let config = Config::load(&config_path)?;

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(&config.log.level)),
        )
        .init();

    match cli.command {
        cli::Command::Start => {
            tracing::info!("autoforward starting");
            tracing::info!("host: {}", config.connection.host);
            tracing::info!("detection mode: {:?}", config.detection.mode);
            run_daemon(config).await?;
        }
        cli::Command::Status => {
            let response = ipc::send_request(IpcRequest::GetStatus).await?;
            match response {
                IpcResponse::Status {
                    tunnels,
                    uptime_secs,
                    connected,
                } => {
                    println!("autoforward daemon is running");
                    println!("  connected: {}", if connected { "yes" } else { "no" });
                    println!("  uptime: {}s", uptime_secs);
                    if tunnels.is_empty() {
                        println!("  tunnels: none");
                    } else {
                        println!("  tunnels:");
                        for t in &tunnels {
                            let name = t
                                .process_name
                                .as_deref()
                                .map(|n| format!(" ({})", n))
                                .unwrap_or_default();
                            println!(
                                "    localhost:{} -> remote:{}{}",
                                t.local_port, t.remote_port, name
                            );
                        }
                    }
                }
                IpcResponse::Error { message } => {
                    anyhow::bail!("daemon returned error: {message}");
                }
                _ => {
                    anyhow::bail!("unexpected response from daemon");
                }
            }
        }
        cli::Command::Stop => {
            let response = ipc::send_request(IpcRequest::Shutdown).await?;
            match response {
                IpcResponse::ShutdownAck => {
                    println!("autoforward daemon is shutting down");
                }
                IpcResponse::Error { message } => {
                    anyhow::bail!("daemon returned error: {message}");
                }
                _ => {
                    anyhow::bail!("unexpected response from daemon");
                }
            }
        }
    }

    Ok(())
}

async fn run_daemon(config: Config) -> Result<()> {
    let shutdown_token = CancellationToken::new();
    let daemon_state = Arc::new(DaemonState::new(shutdown_token.clone()));

    let ipc_server = IpcServer::bind()?;
    let ipc_shutdown = shutdown_token.clone();
    let ipc_state = daemon_state.clone();
    tokio::spawn(async move {
        ipc_server.serve(ipc_state, ipc_shutdown).await;
    });

    let filter = PortFilter::from_config(&config.filter)?;

    let mut tunnel_manager = TunnelManager::new(filter);

    let mut detector: Box<dyn PortDetector> = match config.detection.mode {
        DetectionMode::Polling => {
            Box::new(PollingDetector::new(config.detection.poll_interval_secs))
        }
        DetectionMode::Agent => Box::new(AgentDetector::new(config.detection.agent_port)),
    };

    run_with_reconnect(
        &config,
        &mut detector,
        &mut tunnel_manager,
        &daemon_state,
        &shutdown_token,
    )
    .await?;

    tracing::info!("graceful shutdown complete");
    Ok(())
}

async fn run_with_reconnect(
    config: &Config,
    detector: &mut Box<dyn PortDetector>,
    tunnel_manager: &mut TunnelManager,
    daemon_state: &Arc<DaemonState>,
    shutdown_token: &CancellationToken,
) -> Result<()> {
    let mut reconnect_policy =
        ReconnectPolicy::new(Duration::from_secs(1), Duration::from_secs(60));

    loop {
        let session = match SshSession::connect(&config.connection).await {
            Ok(session) => {
                tracing::info!("SSH connection established");
                daemon_state.set_connected(true);
                reconnect_policy.reset();
                session
            }
            Err(e) => {
                if shutdown_token.is_cancelled() {
                    return Ok(());
                }
                let delay = reconnect_policy.next_delay();
                tracing::warn!("SSH connection failed: {e:#}, retrying in {delay:?}");
                tokio::select! {
                    _ = shutdown_token.cancelled() => return Ok(()),
                    _ = tokio::time::sleep(delay) => continue,
                }
            }
        };

        tracing::info!("starting port detection loop");

        let result = detection_loop(
            detector,
            &session,
            tunnel_manager,
            daemon_state,
            shutdown_token,
        )
        .await;

        daemon_state.set_connected(false);
        tunnel_manager.reset();
        detector.reset_state();

        match result {
            Ok(()) => return Ok(()),
            Err(e) => {
                if shutdown_token.is_cancelled() {
                    return Ok(());
                }
                let delay = reconnect_policy.next_delay();
                tracing::warn!("connection lost: {e:#}, reconnecting in {delay:?}");
                tokio::select! {
                    _ = shutdown_token.cancelled() => return Ok(()),
                    _ = tokio::time::sleep(delay) => {},
                }
            }
        }
    }
}

async fn detection_loop(
    detector: &mut Box<dyn PortDetector>,
    session: &SshSession,
    tunnel_manager: &mut TunnelManager,
    daemon_state: &Arc<DaemonState>,
    shutdown_token: &CancellationToken,
) -> Result<()> {
    loop {
        tokio::select! {
            _ = shutdown_token.cancelled() => {
                tracing::info!("shutting down...");
                tunnel_manager.shutdown();
                return Ok(());
            }
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("received shutdown signal");
                shutdown_token.cancel();
                tunnel_manager.shutdown();
                return Ok(());
            }
            result = detect_and_apply(detector, session, tunnel_manager) => {
                result?;

                let tunnel_infos: Vec<TunnelInfo> = tunnel_manager
                    .active_tunnels()
                    .iter()
                    .map(|t| TunnelInfo::from(*t))
                    .collect();
                daemon_state.update_tunnels(tunnel_infos);
            }
        }

        if let Some(interval) = detector.poll_interval() {
            tokio::select! {
                _ = shutdown_token.cancelled() => {
                    tunnel_manager.shutdown();
                    return Ok(());
                }
                _ = tokio::time::sleep(interval) => {}
            }
        }
    }
}

async fn detect_and_apply(
    detector: &mut Box<dyn PortDetector>,
    session: &SshSession,
    tunnel_manager: &mut TunnelManager,
) -> Result<()> {
    let diff = detector.detect(session).await?;

    if !diff.is_empty() {
        for port_info in &diff.added {
            tracing::info!("new port detected: {}", port_info);
        }
        for port in &diff.removed {
            tracing::info!("port closed: {}", port);
        }

        tunnel_manager.apply_diff(session, &diff).await?;
    }

    Ok(())
}
