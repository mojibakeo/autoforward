use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "autoforward", about = "Auto-forward remote ports via SSH")]
pub struct Cli {
    /// 設定ファイルパス
    #[arg(short, long)]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// daemon 起動
    Start,
    /// 稼働状況を表示
    Status,
    /// daemon 停止
    Stop,
}
