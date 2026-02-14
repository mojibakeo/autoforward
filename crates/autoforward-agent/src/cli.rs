use clap::Parser;

#[derive(Parser)]
#[command(
    name = "autoforward-agent",
    about = "Remote agent for autoforward port detection"
)]
pub struct AgentCli {
    #[arg(short, long, default_value = "9876")]
    pub port: u16,

    #[arg(short, long, default_value = "3")]
    pub interval: u64,

    #[arg(short, long, default_value = "0.0.0.0")]
    pub bind: String,
}
