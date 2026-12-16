//! 几何一致性回归：预览与 PDF 共用 `metrics` / `build_rows` / `grid_geometry`，
//! 这里用集成测试锁住三者的关系，防止任何一侧私自推导几何。
//! 同时校验 `--dump-geometry` 的输出与库内计算结果完全一致。

use std::process::Command;

use zitie::config::{Config, GridStyle, Paper};
use zitie::{geometry, layout, render};

fn sample_cfg() -> Config {
    let mut cfg = Config::default();
    cfg.font.path = "/nonexistent/font.ttf".to_string();
    cfg.content.text = "床前明月光\n疑是地上霜\n举头望明月".to_string();
    cfg
}

#[test]
fn grid_primitive_counts_follow_cell_grid() {
    for style in [
        GridStyle::Tian,
        GridStyle::Mizi,
        GridStyle::Fangge,
        GridStyle::Xianben,
    ] {
        let mut cfg = sample_cfg();
        cfg.grid.style = style;
        let m = render::metrics(&cfg).unwrap();
        let g = geometry::grid_geometry(
            &cfg,
            m.cols,
            m.rows_per_page,
            m.margin_mm,
            m.grid_top_mm,
            m.cell_mm,
        );

        if style == GridStyle::Xianben {
            assert!(g.is_line_style);
            assert_eq!(
                g.borders.len(),
                m.rows_per_page + 1,
                "线本应只有 rows+1 条横线"
            );
            assert!(g.guides.is_empty());
        } else {
            assert!(!g.is_line_style);
            assert_eq!(g.borders.len(), m.cols * m.rows_per_page);
            let per_cell = match style {
                GridStyle::Mizi => 4,
                GridStyle::Tian => 2,
                _ => 0, // 方格没有辅助线
            };
            assert_eq!(g.guides.len(), m.cols * m.rows_per_page * per_cell);
            assert_eq!(g.guides_dashed, cfg.grid.guide_dashed);
        }
    }
}

#[test]
fn rows_fit_within_columns_and_page_count_is_consistent() {
    for paper in [Paper::A4, Paper::A5, Paper::B5, Paper::Letter] {
        let mut cfg = sample_cfg();
        cfg.page.paper = paper;
        let m = render::metrics(&cfg).unwrap();
        let rows = render::build_rows(&cfg, m.cols).unwrap();

        for row in &rows {
            assert!(row.len() <= m.cols, "行宽超过列数");
        }
        let pages = layout::page_count(rows.len(), m.rows_per_page);
        assert!(pages * m.rows_per_page >= rows.len());
        assert!(pages >= 1);
    }
}

#[test]
fn title_only_shifts_top_edge_not_columns() {
    let mut without = sample_cfg();
    without.output.title.clear();
    let mut with = sample_cfg();
    with.output.title = "静夜思 · 李白".to_string();

    let a = render::metrics(&without).unwrap();
    let b = render::metrics(&with).unwrap();
    assert_eq!(a.cols, b.cols);
    assert_eq!(a.grid_top_mm - b.grid_top_mm, b.title_h_mm);
    assert_eq!(a.content_w_mm, b.content_w_mm);
}

#[test]
fn dump_geometry_matches_library() {
    let cfg = sample_cfg();
    let path = std::env::temp_dir().join(format!("zitie-geometry-{}.toml", std::process::id()));
    std::fs::write(&path, toml::to_string(&cfg).unwrap()).unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_zitie"))
        .arg("--dump-geometry")
        .arg(&path)
        .output()
        .expect("无法执行 zitie");
    let _ = std::fs::remove_file(&path);
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let m = render::metrics(&cfg).unwrap();
    let rows = render::build_rows(&cfg, m.cols).unwrap();

    assert_eq!(json["metrics"]["cols"].as_u64().unwrap() as usize, m.cols);
    assert_eq!(
        json["metrics"]["rows_per_page"].as_u64().unwrap() as usize,
        m.rows_per_page
    );
    assert_eq!(
        json["layout"]["row_count"].as_u64().unwrap() as usize,
        rows.len()
    );
    assert_eq!(
        json["layout"]["pages"].as_u64().unwrap() as usize,
        layout::page_count(rows.len(), m.rows_per_page)
    );
    assert_eq!(
        json["grid"]["borders"].as_u64().unwrap() as usize,
        m.cols * m.rows_per_page
    );
    let _ = json["config"]["content"]["text"]
        .as_str()
        .expect("配置应被完整导出");
}
