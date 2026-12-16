use anyhow::{Context, Result};
#[cfg(not(feature = "gui"))]
use clap::CommandFactory;
use clap::Parser;
use zitie::config::Config;
use zitie::{geometry, layout, render};

#[derive(Parser)]
#[command(name = "zitie", version, about = "生成中文练字字帖 PDF 的命令行工具")]
struct Cli {
    /// 配置文件路径（toml）；不带任何参数时启动图形界面
    config: Option<String>,
    /// 覆盖配置里的输出文件
    #[arg(short, long)]
    output: Option<String>,
    /// 只输出页面几何与排版统计（JSON），不生成 PDF
    #[arg(long)]
    dump_geometry: bool,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("错误: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    // 只有 `zitie` 一个参数时才进 GUI；`--help` / `--version` / `-o` 等一律走 CLI
    if std::env::args().count() == 1 {
        return launch_gui();
    }

    let cli = Cli::parse();
    let path = cli
        .config
        .context("缺少配置文件路径：用法 `zitie <配置.toml>`，不带参数则启动图形界面")?;
    let mut cfg = load_config(&path)?;
    if let Some(o) = cli.output {
        cfg.output.file = o;
    }

    if cli.dump_geometry {
        println!("{}", dump_geometry(&cfg)?);
        return Ok(());
    }

    let summary = render::generate(&cfg)?;
    println!(
        "已生成 {}（{} 页，每页 {} 格，{} 列 × {} 行，共 {} 格）",
        cfg.output.file, summary.pages, summary.per_page, summary.cols, summary.rows, summary.cells
    );
    Ok(())
}

fn load_config(path: &str) -> Result<Config> {
    let text = std::fs::read_to_string(path).with_context(|| format!("读取配置失败: {path}"))?;
    toml::from_str(&text).context("解析 TOML 配置失败")
}

/// 诊断输出：几何与排版统计，用于预览/PDF 一致性回归。
/// 不依赖字体，因此字体缺失时也能执行。
fn dump_geometry(cfg: &Config) -> Result<String> {
    let m = render::metrics(cfg)?;
    let rows = render::build_rows(cfg, m.cols)?;
    let row_lengths: Vec<usize> = rows.iter().map(|r| r.len()).collect();
    let cells: usize = row_lengths.iter().sum();
    let pages = layout::page_count(rows.len(), m.rows_per_page);
    let grid = geometry::grid_geometry(
        cfg,
        m.cols,
        m.rows_per_page,
        m.margin_mm,
        m.grid_top_mm,
        m.cell_mm,
    );

    let value = serde_json::json!({
        "config": cfg,
        "metrics": {
            "page_w_mm": m.page_w_mm,
            "page_h_mm": m.page_h_mm,
            "margin_mm": m.margin_mm,
            "cell_mm": m.cell_mm,
            "content_w_mm": m.content_w_mm,
            "title_h_mm": m.title_h_mm,
            "grid_top_mm": m.grid_top_mm,
            "avail_h_mm": m.avail_h_mm,
            "cols": m.cols,
            "rows_per_page": m.rows_per_page,
        },
        "grid": {
            "is_line_style": grid.is_line_style,
            "borders": grid.borders.len(),
            "guides": grid.guides.len(),
            "guides_dashed": grid.guides_dashed,
        },
        "layout": {
            "row_count": rows.len(),
            "row_lengths": row_lengths,
            "cells": cells,
            "pages": pages,
            "per_page": m.cols * m.rows_per_page,
        },
    });
    Ok(serde_json::to_string_pretty(&value)?)
}

/// 无参数启动的入口。启用 `gui` feature 时打开窗口，否则打印帮助。
#[cfg(feature = "gui")]
fn launch_gui() -> Result<()> {
    zitie::gui::run()
}

/// 未编译 GUI 时的退路：打印用法并提示需要配置文件。
#[cfg(not(feature = "gui"))]
fn launch_gui() -> Result<()> {
    let mut cmd = Cli::command();
    cmd.print_help()?;
    println!("\n当前构建未启用图形界面，请传入配置文件：zitie <配置.toml>");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(prefix: &str, ext: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("zitie-{prefix}-{}.{ext}", std::process::id()))
    }

    #[test]
    fn load_config_reads_valid_toml_and_reports_errors() {
        let path = temp("main-load", "toml");
        std::fs::write(
            &path,
            "[font]\npath = \"a.ttf\"\n[content]\ntext = \"床\"\n",
        )
        .unwrap();
        let cfg = load_config(path.to_str().unwrap()).unwrap();
        assert_eq!(cfg.font.path, "a.ttf");
        assert_eq!(cfg.content.text, "床");
        let _ = std::fs::remove_file(&path);

        let err = load_config("/no/such/config.toml").unwrap_err().to_string();
        assert!(err.contains("读取配置失败"), "{err}");

        let bad = temp("main-bad", "toml");
        std::fs::write(&bad, "this is = [not toml").unwrap();
        let err = load_config(bad.to_str().unwrap()).unwrap_err().to_string();
        assert!(err.contains("解析 TOML 配置失败"), "{err}");
        let _ = std::fs::remove_file(&bad);
    }

    #[test]
    fn dump_geometry_outputs_expected_sections() {
        let mut cfg = Config::default();
        cfg.font.path = "/nonexistent/font.ttf".to_string();
        cfg.content.text = "床前明月光".to_string();
        cfg.output.title = "标题".to_string();

        let text = dump_geometry(&cfg).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["config"]["content"]["text"], "床前明月光");
        assert_eq!(json["metrics"]["cols"], 12);
        assert_eq!(json["metrics"]["rows_per_page"], 17);
        assert_eq!(json["grid"]["borders"], 12 * 17);
        assert_eq!(json["grid"]["guides"], 12 * 17 * 4);
        assert_eq!(json["layout"]["cells"], 15);
        assert_eq!(json["layout"]["pages"], 1);
        assert_eq!(json["grid"]["is_line_style"], false);

        let mut bad = Config::default();
        bad.content.text = "床".to_string();
        bad.page.margin_mm = 100.0;
        let err = dump_geometry(&bad).unwrap_err().to_string();
        assert!(err.contains("页面放不下格子"), "{err}");
    }
}
