mod cli;
mod scanner;
mod server;

use std::time::Duration;

use anyhow::Result;
use clap::Parser;
use tracing_subscriber::EnvFilter;

use autoforward_core::protocol::AgentPort;

use crate::cli::AgentCli;
use crate::scanner::LocalScanner;
use crate::server::{build_heartbeat, build_ports_changed, AgentServer};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = AgentCli::parse();

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let bind_addr = format!("{}:{}", cli.bind, cli.port);
    let server = AgentServer::bind(&bind_addr).await?;
    let tx = server.sender();
    let latest_ports = server.latest_ports_handle();

    tokio::spawn(async move {
        server.serve().await;
    });

    let mut scanner = LocalScanner::new();
    let interval = Duration::from_secs(cli.interval);
    let mut heartbeat_counter: u64 = 0;

    tracing::info!("scanning every {}s", cli.interval);

    loop {
        let diff = scanner.scan().await?;
        let ports: Vec<_> = scanner.current_ports();

        {
            let mut guard = latest_ports.write().await;
            *guard = ports.iter().map(|p| AgentPort::from(*p)).collect();
        }

        if !diff.is_empty() {
            let msg = build_ports_changed(&ports);
            if tx.receiver_count() > 0 {
                tx.send(msg).ok();
            }
        }

        heartbeat_counter += 1;
        if heartbeat_counter.is_multiple_of(10) {
            let msg = build_heartbeat();
            if tx.receiver_count() > 0 {
                tx.send(msg).ok();
            }
        }

        tokio::time::sleep(interval).await;
    }
}
