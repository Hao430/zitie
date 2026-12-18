use anyhow::{bail, Context, Result};
use printpdf::*;
use ttf_parser::Face;

use crate::config::{Config, GridStyle, OnMissing};
use crate::font::{self, MM_TO_PT};
use crate::geometry;
use crate::layout::{self, Cell};
use crate::style;

/// 生成结果概要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub cells: usize,
    pub pages: usize,
    pub per_page: usize,
    pub cols: usize,
    pub rows: usize,
    /// 字体未覆盖的字符（去重、升序）。
    pub missing: Vec<char>,
}

/// 页面几何：PDF 与实时预览的唯一来源。
///
/// 所有长度单位为毫米。预览不得自行推导行列数，否则会与 PDF 漂移。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub page_w_mm: f32,
    pub page_h_mm: f32,
    pub margin_mm: f32,
    pub cell_mm: f32,
    pub content_w_mm: f32,
    pub title_h_mm: f32,
    pub grid_top_mm: f32,
    pub avail_h_mm: f32,
    pub cols: usize,
    pub rows_per_page: usize,
}

/// 由配置推导页面几何（纯函数，不依赖字体与文本内容）。
pub fn metrics(cfg: &Config) -> Result<Metrics> {
    let (page_w_mm, page_h_mm) = cfg.page.paper.size_mm();
    let margin_mm = cfg.page.margin_mm;
    let cell_mm = cfg.grid.cell_mm;
    let content_w_mm = page_w_mm - 2.0 * margin_mm;
    let title_h_mm = if cfg.output.title.trim().is_empty() {
        0.0
    } else {
        style::TITLE_HEIGHT_MM
    };
    let grid_top_mm = page_h_mm - margin_mm - title_h_mm;
    let avail_h_mm = grid_top_mm - margin_mm;

    let cols = (content_w_mm / cell_mm).floor() as usize;
    let rows_per_page = (avail_h_mm / cell_mm).floor() as usize;
    if cols == 0 || rows_per_page == 0 {
        bail!("页面放不下格子，请减小 grid.cell_mm 或页边距");
    }

    Ok(Metrics {
        page_w_mm,
        page_h_mm,
        margin_mm,
        cell_mm,
        content_w_mm,
        title_h_mm,
        grid_top_mm,
        avail_h_mm,
        cols,
        rows_per_page,
    })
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

/// 把共享图元翻译成 printpdf 的绘制指令。
fn emit_primitive(ops: &mut Vec<Op>, p: &geometry::Primitive) {
    match *p {
        geometry::Primitive::Line {
            x1_mm,
            y1_mm,
            x2_mm,
            y2_mm,
        } => ops.push(stroke_line(x1_mm, y1_mm, x2_mm, y2_mm)),
        geometry::Primitive::Rect {
            x_mm,
            y_mm,
            w_mm,
            h_mm,
        } => ops.push(stroke_rect(x_mm, y_mm, w_mm, h_mm)),
    }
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

    let g = geometry::grid_geometry(cfg, cols, rows, x0, grid_top, cell);

    // 边框：实线
    ops.push(Op::SetLineDashPattern {
        dash: LineDashPattern::solid(),
    });
    for p in &g.borders {
        emit_primitive(ops, p);
    }

    // 辅助线：中线 + 对角线
    if !g.guides.is_empty() {
        if g.guides_dashed {
            let (phase, pattern) = style::GUIDE_DASH;
            ops.push(Op::SetLineDashPattern {
                dash: LineDashPattern::new(phase, &pattern),
            });
        }
        for p in &g.guides {
            emit_primitive(ops, p);
        }
        ops.push(Op::SetLineDashPattern {
            dash: LineDashPattern::solid(),
        });
    }
}

/// 缺字检测：只报告事实（字体未覆盖的字符），不做任何策略决策。
pub fn detect_missing(face: &Face, rows: &[Vec<Cell>]) -> Vec<char> {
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
    chars
        .into_iter()
        .filter(|&ch| face.glyph_index(ch).is_none_or(|g| g.0 == 0))
        .collect()
}

/// 面向用户的缺字提示文本（CLI 的 stderr 与 GUI 的状态栏共用）。
pub fn missing_notice(missing: &[char]) -> String {
    let list: String = missing.iter().collect();
    format!(
        "[缺字] 当前字体缺少 {} 个字符：{}\n       这些字可能显示为空白或方框，建议更换字体或修改文本。",
        missing.len(),
        list
    )
}

/// 缺字策略层：只有 `error` 会中断生成，其余情况由外壳决定如何提示。
fn enforce_missing(missing: &[char], on_missing: OnMissing) -> Result<()> {
    if missing.is_empty() || on_missing != OnMissing::Error {
        return Ok(());
    }
    let list: String = missing.iter().collect();
    bail!(
        "字体缺少 {} 个字符，无法生成：{}\n请更换字体或修改文本（或在 content.on_missing 设为 warn/ignore）",
        missing.len(),
        list
    )
}

fn no_practice_chars(cfg: &Config) -> anyhow::Error {
    let (_, skipped_punct) = layout::char_counts(&cfg.content);
    if skipped_punct > 0 {
        anyhow::anyhow!(
            "展开后没有可练习的字：文本只含空白与被跳过的标点，请补充文字或关闭「跳过空白与常见标点」"
        )
    } else {
        anyhow::anyhow!("展开后没有可练习的字，请检查 content.text")
    }
}

/// 把文本展开成"每页行数据"（尚未分页）：PDF、预览与几何诊断共用。
pub fn build_rows(cfg: &Config, cols: usize) -> Result<Vec<Vec<Cell>>> {
    let rows = if cfg.grid.style == GridStyle::Xianben {
        // 线本：一行范字 + 空行仿写
        layout::build_line_rows(&cfg.content, cols)
    } else {
        let groups = layout::build_groups(&cfg.content);
        if groups.is_empty() {
            return Err(no_practice_chars(cfg));
        }
        layout::pack_rows(&groups, cols)
    };
    if rows.iter().all(|r| r.is_empty()) {
        return Err(no_practice_chars(cfg));
    }
    Ok(rows)
}

/// 一次生成的完整产物：字节、统计、以及 printpdf 的告警。
#[derive(Debug)]
pub struct PdfOutput {
    pub bytes: Vec<u8>,
    pub summary: Summary,
    pub warnings: Vec<PdfWarnMsg>,
}

/// 纯生成：不落盘、不打印，供 CLI 与 GUI 共用。
pub fn build_pdf(cfg: &Config) -> Result<PdfOutput> {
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

    let m = metrics(cfg)?;
    let (page_w, page_h) = (m.page_w_mm, m.page_h_mm);
    let margin = m.margin_mm;
    let cell = m.cell_mm;
    let content_w = m.content_w_mm;
    let grid_top = m.grid_top_mm;
    let cols = m.cols;
    let rows_per_page = m.rows_per_page;

    let grid_rows = build_rows(cfg, cols)?;

    // 缺字检测：先报告事实，再按策略决定是否中断
    let missing = detect_missing(&face, &grid_rows);
    enforce_missing(&missing, cfg.content.on_missing)?;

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

        draw_grid(
            &mut ops,
            cfg,
            line_rgb,
            cols,
            rows_per_page,
            margin,
            grid_top,
            cell,
        );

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
                style::TITLE_FONT_SIZE_PT,
                margin,
                content_w,
                page_h - margin - style::TITLE_BASELINE_OFFSET_MM,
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
                style::PAGE_NO_FONT_SIZE_PT,
                margin,
                content_w,
                margin * style::PAGE_NO_BASELINE_RATIO,
                style::PAGE_NO_COLOR,
            );
        }

        doc.pages.push(PdfPage::new(Mm(page_w), Mm(page_h), ops));
    }

    let bytes = doc.save(&PdfSaveOptions::default(), &mut warnings);

    Ok(PdfOutput {
        bytes,
        summary: Summary {
            cells: total_cells,
            pages,
            per_page,
            cols,
            rows: rows_per_page,
            missing,
        },
        warnings,
    })
}

/// CLI 入口：纯生成 + 落盘 + 输出提示（GUI 不走这里）。
pub fn generate(cfg: &Config) -> Result<Summary> {
    let out = build_pdf(cfg)?;

    // 缺字提示在落盘之前输出，与重构前的 stderr 顺序保持一致
    if cfg.content.on_missing == OnMissing::Warn && !out.summary.missing.is_empty() {
        eprintln!("{}", missing_notice(&out.summary.missing));
    }

    std::fs::write(&cfg.output.file, &out.bytes)
        .with_context(|| format!("写出 PDF 失败: {}", cfg.output.file))?;
    for w in &out.warnings {
        eprintln!("[警告] {w:?}");
    }

    Ok(out.summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GridStyle, Paper};

    #[test]
    fn default_geometry_matches_a4_15mm() {
        let cfg = Config::default();
        let m = metrics(&cfg).unwrap();
        assert_eq!((m.page_w_mm, m.page_h_mm), (210.0, 297.0));
        assert_eq!(m.content_w_mm, 182.0);
        assert_eq!(m.cols, 12);
        assert_eq!(m.rows_per_page, 17);
        assert_eq!(m.title_h_mm, 0.0);
        assert_eq!(m.avail_h_mm, 269.0);
    }

    #[test]
    fn title_reserves_height_without_changing_rows() {
        let mut cfg = Config::default();
        cfg.output.title = "静夜思".to_string();
        let m = metrics(&cfg).unwrap();
        assert_eq!(m.title_h_mm, style::TITLE_HEIGHT_MM);
        assert_eq!(m.grid_top_mm, 297.0 - 14.0 - style::TITLE_HEIGHT_MM);
        assert_eq!(m.avail_h_mm, m.grid_top_mm - 14.0);
        assert_eq!(m.rows_per_page, 17);
    }

    #[test]
    fn smaller_cell_yields_more_cells() {
        let mut cfg = Config::default();
        cfg.grid.cell_mm = 5.0;
        let m = metrics(&cfg).unwrap();
        assert_eq!(m.cols, 36);
        assert_eq!(m.rows_per_page, 53);
    }

    #[test]
    fn geometry_is_independent_of_text_and_style() {
        let base = Config::default();
        let mut other = base.clone();
        other.content.text = "床前明月光".to_string();
        other.grid.style = GridStyle::Xianben;
        other.page.paper = Paper::A4;
        assert_eq!(metrics(&base).unwrap(), metrics(&other).unwrap());
    }

    #[test]
    fn bails_when_page_cannot_fit_any_cell() {
        let mut cfg = Config::default();
        cfg.page.paper = Paper::A5;
        cfg.page.margin_mm = 100.0;
        let err = metrics(&cfg).unwrap_err().to_string();
        assert!(err.contains("页面放不下格子"), "实际错误: {err}");
    }

    #[test]
    fn missing_notice_reports_count_and_chars() {
        let notice = missing_notice(&['A', '𠀋']);
        assert!(notice.starts_with("[缺字] 当前字体缺少 2 个字符：A𠀋"));
        assert!(notice.contains("可能显示为空白或方框"));
    }

    #[test]
    fn enforce_missing_only_errors_for_error_policy() {
        assert!(enforce_missing(&['A'], OnMissing::Error).is_err());
        assert!(enforce_missing(&['A'], OnMissing::Warn).is_ok());
        assert!(enforce_missing(&['A'], OnMissing::Ignore).is_ok());
        assert!(enforce_missing(&[], OnMissing::Error).is_ok());
    }

    /// 选择一款系统字体与它确实覆盖的一段测试文本。
    fn font_and_text() -> Option<(String, String)> {
        if let Some(p) = crate::test_support::system_cjk_font_with("静夜思床前明月光疑是地上霜")
        {
            return Some((
                p.to_string_lossy().to_string(),
                "静夜思床前明月光疑是地上霜".to_string(),
            ));
        }
        if let Some(p) = crate::test_support::system_font() {
            return Some((
                p.to_string_lossy().to_string(),
                "ABCDEFGHIJKLMNOPQRST".to_string(),
            ));
        }
        eprintln!("跳过：系统未找到可用字体");
        None
    }

    fn cfg_with_font(path: &str, text: &str) -> Config {
        let mut cfg = Config::default();
        cfg.font.path = path.to_string();
        cfg.content.text = text.to_string();
        cfg
    }

    fn missing_char_for(path: &str) -> Option<char> {
        let bytes = std::fs::read(path).ok()?;
        let face = font::parse_face(&bytes, 0).ok()?;
        (0xE000u32..0xF8FF)
            .filter_map(char::from_u32)
            .find(|&ch| face.glyph_index(ch).is_none_or(|g| g.0 == 0))
    }

    #[test]
    fn glyph_origin_handles_bbox_fallback_and_missing() {
        let Some(path) = crate::test_support::system_font() else {
            eprintln!("跳过：系统未找到可用字体");
            return;
        };
        let bytes = std::fs::read(&path).unwrap();
        let face = font::parse_face(&bytes, 0).unwrap();

        // 1) 有包围盒的字形：按包围盒中心对齐到格子中心。
        let ch_with_bb = "A床永静"
            .chars()
            .find(|&ch| {
                face.glyph_index(ch)
                    .and_then(|gid| font::glyph_bbox(&face, gid))
                    .is_some()
            })
            .expect("字体应包含带轮廓的字形");
        let gid = face.glyph_index(ch_with_bb).unwrap();
        let bb = font::glyph_bbox(&face, gid).unwrap();
        let scale = 10.0 / face.units_per_em() as f32;
        let (ox, oy) = glyph_origin(&face, ch_with_bb, 50.0, 60.0, 10.0);
        let mid_x = (bb.x_min + bb.x_max) * 0.5 * scale;
        let mid_y = (bb.y_min + bb.y_max) * 0.5 * scale;
        assert!((ox - (50.0 - mid_x)).abs() < 1e-4);
        assert!((oy - (60.0 - mid_y)).abs() < 1e-4);

        // 2) 无轮廓字形（如空格）走度量兜底。
        if let Some(space_gid) = face
            .glyph_index(' ')
            .filter(|g| font::glyph_bbox(&face, *g).is_none())
        {
            let upem = face.units_per_em() as f32;
            let adv = face.glyph_hor_advance(space_gid).unwrap_or(upem as u16) as f32;
            let expect_x = 50.0 - adv * 0.5 * scale;
            let expect_y = 60.0 - (face.ascender() as f32 + face.descender() as f32) * 0.5 * scale;
            let (sx, sy) = glyph_origin(&face, ' ', 50.0, 60.0, 10.0);
            assert!((sx - expect_x).abs() < 1e-3, "{sx} vs {expect_x}");
            assert!((sy - expect_y).abs() < 1e-3);
        }

        // 3) 字体未覆盖的字形：原点退回格子中心。
        if let Some(ch) = missing_char_for(path.to_str().unwrap()) {
            assert_eq!(glyph_origin(&face, ch, 50.0, 60.0, 10.0), (50.0, 60.0));
        }
    }

    #[test]
    fn build_rows_reports_empty_content_for_grid_and_line_styles() {
        let mut cfg = Config::default();
        let err = build_rows(&cfg, 10).unwrap_err().to_string();
        assert!(err.contains("没有可练习的字"), "{err}");

        cfg.content.text = "，。".to_string();
        let err = build_rows(&cfg, 10).unwrap_err().to_string();
        assert!(err.contains("没有可练习的字"), "{err}");
        assert!(err.contains("标点"), "{err}");

        cfg.grid.style = GridStyle::Xianben;
        let err = build_rows(&cfg, 10).unwrap_err().to_string();
        assert!(err.contains("没有可练习的字"), "{err}");
        assert!(err.contains("标点"), "{err}");

        cfg.content.text = "床前明月".to_string();
        let rows = build_rows(&cfg, 10).unwrap();
        assert_eq!(rows.len(), 2, "线本默认每行后插 1 个空行");

        cfg.grid.style = GridStyle::Mizi;
        let rows = build_rows(&cfg, 12).unwrap();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|r| r.len() <= 12));
    }

    #[test]
    fn build_pdf_rejects_bad_inputs() {
        // 配置校验失败
        let cfg = Config::default();
        assert!(build_pdf(&cfg).is_err());

        let Some((font, text)) = font_and_text() else {
            return;
        };
        let mut cfg = cfg_with_font(&font, &text);

        // 字体文件不存在
        cfg.font.path = crate::test_support::temp_path("no-font", "ttf")
            .to_string_lossy()
            .to_string();
        let err = build_pdf(&cfg).unwrap_err().to_string();
        assert!(err.contains("字体文件不存在"), "{err}");

        // 字体内容非法
        let bad_font = crate::test_support::temp_path("bad-font", "ttf");
        std::fs::write(&bad_font, b"this is not a font").unwrap();
        cfg.font.path = bad_font.to_string_lossy().to_string();
        let err = build_pdf(&cfg).unwrap_err().to_string();
        assert!(
            err.contains("解析字体失败") || err.contains("字体解析失败"),
            "{err}"
        );
        let _ = std::fs::remove_file(&bad_font);

        // 颜色格式非法
        cfg.font.path = font;
        cfg.grid.line_color = "ZZZZZZ".to_string();
        let err = build_pdf(&cfg).unwrap_err().to_string();
        assert!(!err.is_empty());
    }

    #[test]
    fn build_pdf_produces_multipage_pdf_with_title_and_page_numbers() {
        let Some((font, text)) = font_and_text() else {
            return;
        };
        let mut cfg = cfg_with_font(&font, &text);
        cfg.output.title = "静夜思".to_string();
        cfg.grid.cell_mm = 30.0;
        cfg.content.repeat = 3;
        cfg.content.blanks = 2;
        cfg.content.mode = crate::config::Mode::Fanhong;

        let out = build_pdf(&cfg).unwrap();
        assert!(out.bytes.starts_with(b"%PDF-"));
        assert!(out.summary.pages >= 2, "pages={}", out.summary.pages);
        assert_eq!(out.summary.cols, metrics(&cfg).unwrap().cols);
        assert_eq!(out.summary.rows, metrics(&cfg).unwrap().rows_per_page);
        assert_eq!(out.summary.per_page, out.summary.cols * out.summary.rows);
        assert!(out.summary.cells > 0);
        assert!(out.summary.missing.is_empty());
    }

    #[test]
    fn build_pdf_covers_all_grid_styles_and_modes() {
        let Some((font, text)) = font_and_text() else {
            return;
        };
        for style in [
            GridStyle::Tian,
            GridStyle::Mizi,
            GridStyle::Fangge,
            GridStyle::Xianben,
        ] {
            for mode in [
                crate::config::Mode::Solid,
                crate::config::Mode::Trace,
                crate::config::Mode::Fanhong,
            ] {
                let mut cfg = cfg_with_font(&font, &text.chars().take(4).collect::<String>());
                cfg.grid.style = style;
                cfg.content.mode = mode;
                cfg.grid.guide_dashed = style != GridStyle::Mizi;
                let out = build_pdf(&cfg).unwrap();
                assert!(out.bytes.starts_with(b"%PDF-"));
            }
        }
    }

    #[test]
    fn build_pdf_applies_on_missing_policies() {
        let Some((font, text)) = font_and_text() else {
            return;
        };
        let Some(missing_ch) = missing_char_for(&font) else {
            eprintln!("跳过：测试字体覆盖了全部私有区字符");
            return;
        };
        let mut cfg = cfg_with_font(&font, &format!("{text}{missing_ch}"));

        cfg.content.on_missing = OnMissing::Warn;
        let out = build_pdf(&cfg).unwrap();
        assert_eq!(out.summary.missing, vec![missing_ch]);

        cfg.content.on_missing = OnMissing::Ignore;
        let out = build_pdf(&cfg).unwrap();
        assert_eq!(out.summary.missing, vec![missing_ch]);

        cfg.content.on_missing = OnMissing::Error;
        let err = build_pdf(&cfg).unwrap_err().to_string();
        assert!(err.contains("字体缺少 1 个字符"), "{err}");
    }

    #[test]
    fn generate_writes_pdf_and_reports_write_failure() {
        let Some((font, text)) = font_and_text() else {
            return;
        };
        let Some(missing_ch) = missing_char_for(&font) else {
            eprintln!("跳过：测试字体覆盖了全部私有区字符");
            return;
        };
        let output = crate::test_support::temp_path("render-out", "pdf");
        let mut cfg = cfg_with_font(&font, &format!("{text}{missing_ch}"));
        cfg.output.file = output.to_string_lossy().to_string();
        cfg.content.on_missing = OnMissing::Warn;

        let summary = generate(&cfg).unwrap();
        assert!(output.exists());
        assert_eq!(summary.missing, vec![missing_ch]);
        let _ = std::fs::remove_file(&output);

        // 输出路径是目录时写出失败
        let dir = crate::test_support::temp_path("render-dir", "d");
        std::fs::create_dir(&dir).unwrap();
        cfg.output.file = dir.to_string_lossy().to_string();
        let err = generate(&cfg).unwrap_err().to_string();
        assert!(err.contains("写出 PDF 失败"), "{err}");
        let _ = std::fs::remove_dir(&dir);
    }
}
