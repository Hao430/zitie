mod config;
mod font;
mod layout;
mod render;

use anyhow::{Context, Result};
use clap::Parser;

#[derive(Parser)]
#[command(name = "zitie", version, about = "生成中文练字字帖 PDF 的命令行工具")]
struct Cli {
    /// 配置文件路径（toml）
    config: String,
    /// 覆盖配置里的输出文件
    #[arg(short, long)]
    output: Option<String>,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("错误: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let text = std::fs::read_to_string(&cli.config)
        .with_context(|| format!("读取配置失败: {}", cli.config))?;
    let mut cfg: config::Config = toml::from_str(&text).context("解析 TOML 配置失败")?;
    if let Some(o) = cli.output {
        cfg.output.file = o;
    }

    let summary = render::generate(&cfg)?;
    println!(
        "已生成 {}（{} 页，每页 {} 格，{} 列 × {} 行，共 {} 格）",
        cfg.output.file, summary.pages, summary.per_page, summary.cols, summary.rows, summary.cells
    );
    Ok(())
}
