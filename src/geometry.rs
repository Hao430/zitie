//! 网格图元：PDF 与实时预览共用的线段/矩形集合（毫米坐标）。
//!
//! 这里只负责"要画什么"，不负责"怎么画"：PDF 端把图元翻译成 `printpdf` 的 `Op`，
//! 预览端把同一批图元按屏幕比例缩放后画到画布上。图元的顺序即绘制顺序。

use crate::config::{Config, GridStyle};

/// 毫米坐标系下的绘制图元。原点在纸张左下角，y 轴向上。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Primitive {
    Line {
        x1_mm: f32,
        y1_mm: f32,
        x2_mm: f32,
        y2_mm: f32,
    },
    Rect {
        x_mm: f32,
        y_mm: f32,
        w_mm: f32,
        h_mm: f32,
    },
}

impl Primitive {
    fn line(x1_mm: f32, y1_mm: f32, x2_mm: f32, y2_mm: f32) -> Self {
        Primitive::Line {
            x1_mm,
            y1_mm,
            x2_mm,
            y2_mm,
        }
    }

    fn rect(x_mm: f32, y_mm: f32, w_mm: f32, h_mm: f32) -> Self {
        Primitive::Rect {
            x_mm,
            y_mm,
            w_mm,
            h_mm,
        }
    }
}

/// 一页网格的图元集合。
#[derive(Debug, Clone, PartialEq)]
pub struct GridGeometry {
    /// 是否为线本样式（只有横线、没有竖线与格子边框）。
    pub is_line_style: bool,
    /// 实线部分：方格类的边框矩形，或线本的横线。
    pub borders: Vec<Primitive>,
    /// 辅助线：中线与（米字格的）对角线；方格样式为空。
    pub guides: Vec<Primitive>,
    /// 辅助线是否使用虚线。
    pub guides_dashed: bool,
}

/// 生成一页网格的图元。
///
/// `x0_mm` 为内容区左边界，`grid_top_mm` 为第一行格子的上边界。
pub fn grid_geometry(
    cfg: &Config,
    cols: usize,
    rows: usize,
    x0_mm: f32,
    grid_top_mm: f32,
    cell_mm: f32,
) -> GridGeometry {
    if cfg.grid.style == GridStyle::Xianben {
        let right = x0_mm + cols as f32 * cell_mm;
        let borders = (0..=rows)
            .map(|row| {
                let y = grid_top_mm - row as f32 * cell_mm;
                Primitive::line(x0_mm, y, right, y)
            })
            .collect();
        return GridGeometry {
            is_line_style: true,
            borders,
            guides: Vec::new(),
            guides_dashed: false,
        };
    }

    let mut borders = Vec::with_capacity(cols * rows);
    // 边框：实线
    for row in 0..rows {
        for col in 0..cols {
            let x = x0_mm + col as f32 * cell_mm;
            let top = grid_top_mm - row as f32 * cell_mm;
            borders.push(Primitive::rect(x, top - cell_mm, cell_mm, cell_mm));
        }
    }

    // 辅助线：中线 + 对角线（方格样式没有）
    let mut guides = Vec::new();
    if cfg.grid.style != GridStyle::Fangge {
        guides.reserve(cols * rows * 2);
        for row in 0..rows {
            for col in 0..cols {
                let x = x0_mm + col as f32 * cell_mm;
                let top = grid_top_mm - row as f32 * cell_mm;
                let y = top - cell_mm;
                let x2 = x + cell_mm;
                let y2 = y + cell_mm;
                let mx = x + cell_mm / 2.0;
                let my = y + cell_mm / 2.0;
                guides.push(Primitive::line(mx, y, mx, y2));
                guides.push(Primitive::line(x, my, x2, my));
                if cfg.grid.style == GridStyle::Mizi {
                    guides.push(Primitive::line(x, y, x2, y2));
                    guides.push(Primitive::line(x, y2, x2, y));
                }
            }
        }
    }

    GridGeometry {
        is_line_style: false,
        borders,
        guides,
        guides_dashed: cfg.grid.guide_dashed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_with(style: GridStyle, guide_dashed: bool) -> Config {
        let mut cfg = Config::default();
        cfg.grid.style = style;
        cfg.grid.guide_dashed = guide_dashed;
        cfg
    }

    #[test]
    fn xianben_only_has_horizontal_lines() {
        let cfg = cfg_with(GridStyle::Xianben, true);
        let g = grid_geometry(&cfg, 10, 5, 14.0, 283.0, 15.0);
        assert!(g.is_line_style);
        assert!(g.guides.is_empty());
        assert_eq!(g.borders.len(), 6, "rows + 1 条横线");
        for p in &g.borders {
            match p {
                Primitive::Line { y1_mm, y2_mm, .. } => assert_eq!(y1_mm, y2_mm),
                Primitive::Rect { .. } => panic!("线本不应出现矩形"),
            }
        }
        let first = g.borders[0];
        let last = g.borders[5];
        assert!(matches!(first, Primitive::Line { y1_mm, .. } if y1_mm == 283.0));
        assert!(matches!(last, Primitive::Line { y1_mm, .. } if y1_mm == 283.0 - 5.0 * 15.0));
    }

    #[test]
    fn fangge_has_rects_and_no_guides() {
        let cfg = cfg_with(GridStyle::Fangge, true);
        let g = grid_geometry(&cfg, 3, 2, 14.0, 283.0, 15.0);
        assert!(!g.is_line_style);
        assert_eq!(g.borders.len(), 6);
        assert!(g.guides.is_empty());
        assert!(matches!(g.borders[0], Primitive::Rect { .. }));
    }

    #[test]
    fn tian_has_two_guides_per_cell_and_mizi_four() {
        let tian = grid_geometry(&cfg_with(GridStyle::Tian, true), 3, 2, 14.0, 283.0, 15.0);
        assert_eq!(tian.guides.len(), 3 * 2 * 2);
        assert!(tian.guides_dashed);

        let mizi = grid_geometry(&cfg_with(GridStyle::Mizi, false), 3, 2, 14.0, 283.0, 15.0);
        assert_eq!(mizi.guides.len(), 3 * 2 * 4);
        assert!(!mizi.guides_dashed);
    }

    #[test]
    fn cell_origin_matches_row_column() {
        let cfg = cfg_with(GridStyle::Fangge, false);
        let g = grid_geometry(&cfg, 4, 3, 14.0, 283.0, 15.0);
        // 第 2 行第 3 列（从 0 计）的矩形
        let idx = 4 + 2;
        match g.borders[idx] {
            Primitive::Rect {
                x_mm,
                y_mm,
                w_mm,
                h_mm,
            } => {
                assert_eq!(x_mm, 14.0 + 2.0 * 15.0);
                assert_eq!(y_mm, 283.0 - 1.0 * 15.0 - 15.0);
                assert_eq!(w_mm, 15.0);
                assert_eq!(h_mm, 15.0);
            }
            _ => panic!("应为矩形"),
        }
    }
}
