use anyhow::{bail, Context, Result};
use printpdf::*;
use ttf_parser::Face;

use crate::config::{Config, GridStyle, OnMissing};
use crate::font::{self, MM_TO_PT};
use crate::layout::{self, Cell};

/// 生成结果概要。
pub struct Summary {
    pub cells: usize,
    pub pages: usize,
    pub per_page: usize,
    pub cols: usize,
    pub rows: usize,
}

fn mm(v: f32) -> Pt {
    Pt(v * MM_TO_PT)
}

fn stroke_line(x1: f32, y1: f32, x2: f32, y2: f32) -> Op {
    Op::DrawLine {
        line: Line {
            points: vec![
                LinePoint {
                    p: Point::new(Mm(x1), Mm(y1)),
                    bezier: false,
                },
                LinePoint {
                    p: Point::new(Mm(x2), Mm(y2)),
                    bezier: false,
                },
            ],
            is_closed: false,
        },
    }
}

fn stroke_rect(x: f32, y: f32, w: f32, h: f32) -> Op {
    Op::DrawRectangle {
        rectangle: Rect {
            mode: Some(PaintMode::Stroke),
            ..Rect::from_xywh(mm(x), mm(y), mm(w), mm(h))
        },
    }
}

/// 计算某个字在格子中心 (cx, cy) 居中时的文字基线原点（毫米）。
fn glyph_origin(face: &Face, ch: char, cx: f32, cy: f32, font_size_mm: f32) -> (f32, f32) {
    let upem = face.units_per_em() as f32;
    let scale = font_size_mm / upem;

    if let Some(gid) = face.glyph_index(ch) {
        if let Some(bb) = font::glyph_bbox(face, gid) {
            let mid_x = (bb.x_min + bb.x_max) * 0.5 * scale;
            let mid_y = (bb.y_min + bb.y_max) * 0.5 * scale;
            return (cx - mid_x, cy - mid_y);
        }
        // 兜底：按字宽与升降部居中
        let adv = face.glyph_hor_advance(gid).unwrap_or(upem as u16) as f32;
        let mid_x = adv * 0.5 * scale;
        let mid_y = (face.ascender() as f32 + face.descender() as f32) * 0.5 * scale;
        return (cx - mid_x, cy - mid_y);
    }
    (cx, cy)
}

#[allow(clippy::too_many_arguments)]
fn draw_centered_text(
    ops: &mut Vec<Op>,
    face: &Face,
    font_id: &FontId,
    text: &str,
    size_pt: f32,
    content_x0: f32,
    content_w: f32,
    baseline_y_mm: f32,
    rgb: (f32, f32, f32),
) {
    let width = font::text_width_mm(face, text, size_pt);
    let x = content_x0 + (content_w - width) / 2.0;
    let (r, g, b) = rgb;
    ops.push(Op::StartTextSection);
    ops.push(Op::SetFillColor {
        col: Color::Rgb(Rgb::new(r, g, b, None)),
    });
    ops.push(Op::SetFont {
        font: PdfFontHandle::External(font_id.clone()),
        size: Pt(size_pt),
    });
    ops.push(Op::SetTextCursor {
        pos: Point::new(Mm(x), Mm(baseline_y_mm)),
    });
    ops.push(Op::ShowText {
        items: vec![TextItem::Text(text.to_string())],
    });
    ops.push(Op::EndTextSection);
}

#[allow(clippy::too_many_arguments)]
fn draw_grid(
    ops: &mut Vec<Op>,
    cfg: &Config,
    line_rgb: (f32, f32, f32),
    cols: usize,
    rows: usize,
    x0: f32,
    grid_top: f32,
    cell: f32,
) {
    let (r, g, b) = line_rgb;
    ops.push(Op::SetOutlineColor {
        col: Color::Rgb(Rgb::new(r, g, b, None)),
    });
    ops.push(Op::SetOutlineThickness {
        pt: Pt(cfg.grid.line_width),
    });

    // 线本：只画横线（每行上下边界），不画竖线
    if cfg.grid.style == GridStyle::Xianben {
        ops.push(Op::SetLineDashPattern {
            dash: LineDashPattern::solid(),
        });
        let right = x0 + cols as f32 * cell;
        for row in 0..=rows {
            let y = grid_top - row as f32 * cell;
            ops.push(stroke_line(x0, y, right, y));
        }
        return;
    }

    // 边框：实线
    ops.push(Op::SetLineDashPattern {
        dash: LineDashPattern::solid(),
    });
    for row in 0..rows {
        for col in 0..cols {
            let x = x0 + col as f32 * cell;
            let top = grid_top - row as f32 * cell;
            ops.push(stroke_rect(x, top - cell, cell, cell));
        }
    }

    // 辅助线：中线 + 对角线
    if cfg.grid.style != GridStyle::Fangge {
        if cfg.grid.guide_dashed {
            ops.push(Op::SetLineDashPattern {
                dash: LineDashPattern::new(0.0, &[2.0, 2.0]),
            });
        }
        for row in 0..rows {
            for col in 0..cols {
                let x = x0 + col as f32 * cell;
                let top = grid_top - row as f32 * cell;
                let y = top - cell;
                let x2 = x + cell;
                let y2 = y + cell;
                let mx = x + cell / 2.0;
                let my = y + cell / 2.0;
                // 横竖中线
                ops.push(stroke_line(mx, y, mx, y2));
                ops.push(stroke_line(x, my, x2, my));
                if cfg.grid.style == GridStyle::Mizi {
                    ops.push(stroke_line(x, y, x2, y2));
                    ops.push(stroke_line(x, y2, x2, y));
                }
            }
        }
        ops.push(Op::SetLineDashPattern {
            dash: LineDashPattern::solid(),
        });
    }
}

/// 缺字检测：统计实际要渲染的字符，找出字体未覆盖的字。
fn check_missing(face: &Face, rows: &[Vec<Cell>], on_missing: OnMissing) -> Result<()> {
    if on_missing == OnMissing::Ignore {
        return Ok(());
    }

    let mut chars: Vec<char> = rows
        .iter()
        .flatten()
        .filter_map(|c| match c {
            Cell::Char { ch, .. } => Some(*ch),
            Cell::Blank => None,
        })
        .collect();
    chars.sort_unstable();
    chars.dedup();

    let missing: Vec<char> = chars
        .into_iter()
        .filter(|&ch| face.glyph_index(ch).map_or(true, |g| g.0 == 0))
        .collect();

    if missing.is_empty() {
        return Ok(());
    }

    let list: String = missing.iter().collect();
    match on_missing {
        OnMissing::Error => bail!(
            "字体缺少 {} 个字符，无法生成：{}\n请更换字体或修改文本（或在 content.on_missing 设为 warn/ignore）",
            missing.len(),
            list
        ),
        _ => {
            eprintln!("[缺字] 当前字体缺少 {} 个字符：{}", missing.len(), list);
            eprintln!("       这些字可能显示为空白或方框，建议更换字体或修改文本。");
            Ok(())
        }
    }
}

pub fn generate(cfg: &Config) -> Result<Summary> {
    cfg.validate()?;
    font::ensure_exists(&cfg.font.path)?;

    let bytes = font::load_font_bytes(&cfg.font.path)?;
    let face = font::parse_face(&bytes, cfg.font.index)?;

    let parsed = ParsedFont::from_bytes(&bytes, cfg.font.index as usize, &mut Vec::new())
        .ok_or_else(|| anyhow::anyhow!("字体解析失败（face index {}）", cfg.font.index))?;

    let doc_title = if cfg.output.title.trim().is_empty() {
        "字帖"
    } else {
        cfg.output.title.as_str()
    };
    let mut doc = PdfDocument::new(doc_title);
    let font_id = doc.add_font(&parsed);

    let (page_w, page_h) = cfg.page.paper.size_mm();
    let margin = cfg.page.margin_mm;
    let cell = cfg.grid.cell_mm;
    let content_w = page_w - 2.0 * margin;
    let title_h = if cfg.output.title.trim().is_empty() {
        0.0
    } else {
        12.0
    };
    let grid_top = page_h - margin - title_h;
    let avail_h = grid_top - margin;

    let cols = (content_w / cell).floor() as usize;
    let rows_per_page = (avail_h / cell).floor() as usize;
    if cols == 0 || rows_per_page == 0 {
        bail!("页面放不下格子，请减小 grid.cell_mm 或页边距");
    }

    let is_line = cfg.grid.style == GridStyle::Xianben;
    let grid_rows = if is_line {
        // 线本：一行范字 + 空行仿写
        layout::build_line_rows(&cfg.content, cols)
    } else {
        let groups = layout::build_groups(&cfg.content);
        if groups.is_empty() {
            bail!("展开后没有可练习的字，请检查 content.text");
        }
        layout::pack_rows(&groups, cols)
    };
    if grid_rows.iter().all(|r| r.is_empty()) {
        bail!("展开后没有可练习的字，请检查 content.text");
    }

    // 缺字检测：对照字体覆盖，检查实际要渲染的字符
    check_missing(&face, &grid_rows, cfg.content.on_missing)?;

    let total_cells: usize = grid_rows.iter().map(|r| r.len()).sum();
    let pages = layout::page_count(grid_rows.len(), rows_per_page);
    let per_page = cols * rows_per_page;

    let line_rgb = font::parse_hex_color(&cfg.grid.line_color)?;
    let trace_rgb = font::parse_hex_color(&cfg.content.trace_color)?;
    let solid_rgb = font::parse_hex_color(&cfg.content.solid_color)?;

    let font_size_mm = cfg.font.char_scale * cell;
    let font_size_pt = font_size_mm * MM_TO_PT;

    let mut warnings: Vec<PdfWarnMsg> = Vec::new();

    for p in 0..pages {
        let mut ops: Vec<Op> = Vec::new();

        draw_grid(&mut ops, cfg, line_rgb, cols, rows_per_page, margin, grid_top, cell);

        // 汉字
        ops.push(Op::StartTextSection);
        ops.push(Op::SetFont {
            font: PdfFontHandle::External(font_id.clone()),
            size: Pt(font_size_pt),
        });

        let row_start = p * rows_per_page;
        let row_end = (row_start + rows_per_page).min(grid_rows.len());
        for (local_row, row_cells) in grid_rows[row_start..row_end].iter().enumerate() {
            let cell_top = grid_top - local_row as f32 * cell;
            for (col, item) in row_cells.iter().enumerate() {
                let (ch, trace) = match item {
                    Cell::Char { ch, trace } => (*ch, *trace),
                    Cell::Blank => continue,
                };
                let cell_x = margin + col as f32 * cell;
                let cx = cell_x + cell / 2.0;
                let cy = cell_top - cell / 2.0;

                let (r, g, b) = if trace { trace_rgb } else { solid_rgb };
                ops.push(Op::SetFillColor {
                    col: Color::Rgb(Rgb::new(r, g, b, None)),
                });
                let (ox, oy) = glyph_origin(&face, ch, cx, cy, font_size_mm);
                ops.push(Op::SetTextMatrix {
                    matrix: TextMatrix::Translate(mm(ox), mm(oy)),
                });
                ops.push(Op::ShowText {
                    items: vec![TextItem::Text(ch.to_string())],
                });
            }
        }
        ops.push(Op::EndTextSection);

        // 标题：仅首页
        if p == 0 && !cfg.output.title.trim().is_empty() {
            draw_centered_text(
                &mut ops,
                &face,
                &font_id,
                &cfg.output.title,
                16.0,
                margin,
                content_w,
                page_h - margin - 8.0,
                solid_rgb,
            );
        }

        // 页码：多页时显示
        if pages > 1 {
            let label = format!("- {} -", p + 1);
            draw_centered_text(
                &mut ops,
                &face,
                &font_id,
                &label,
                9.0,
                margin,
                content_w,
                margin * 0.5,
                (0.5, 0.5, 0.5),
            );
        }

        doc.pages.push(PdfPage::new(Mm(page_w), Mm(page_h), ops));
    }

    let out = doc.save(&PdfSaveOptions::default(), &mut warnings);
    std::fs::write(&cfg.output.file, &out)
        .with_context(|| format!("写出 PDF 失败: {}", cfg.output.file))?;
    for w in &warnings {
        eprintln!("[警告] {w:?}");
    }

    Ok(Summary {
        cells: total_cells,
        pages,
        per_page,
        cols,
        rows: rows_per_page,
    })
}
