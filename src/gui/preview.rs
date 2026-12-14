//! 实时预览：整页网格、汉字、标题、页码与缺字叠加层。
//!
//! 所有几何都来自 `render::metrics` 与 `geometry::grid_geometry`，
//! 预览侧只做毫米 → 屏幕点的线性缩放，不做任何版式推导。

use anyhow::Result;
use egui::{Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use ttf_parser::Face;

use crate::config::Config;
use crate::font::MM_TO_PT;
use crate::geometry::{self, Primitive};
use crate::layout::{self, Cell};
use crate::render::{self, Metrics};
use crate::style;

use super::fonts::FontManager;

/// 预览用的字体探测：缓存字体字节，避免每次重排都读盘。
pub struct FontProbe {
    index: u32,
    bytes: Vec<u8>,
}

impl FontProbe {
    /// 尝试加载字体；失败时返回错误文案（预览仍可绘制格子）。
    pub fn load(path: &str, index: u32) -> std::result::Result<Self, String> {
        if path.trim().is_empty() {
            return Err("尚未选择字体文件".to_string());
        }
        match std::fs::read(path) {
            Ok(bytes) => Ok(Self { index, bytes }),
            Err(e) => Err(format!("读取字体失败：{e}")),
        }
    }

    fn face(&self) -> Option<Face<'_>> {
        Face::parse(&self.bytes, self.index).ok()
    }
}

/// 预览所需的派生数据：几何 + 行数据 + 缺字。
pub struct PreviewData {
    pub metrics: Metrics,
    pub rows: Vec<Vec<Cell>>,
    pub missing: Vec<char>,
    /// 空状态提示（不是错误）。
    pub hint: Option<String>,
}

impl PreviewData {
    fn build(cfg: &Config, probe: Option<&FontProbe>) -> Result<Self> {
        let metrics = render::metrics(cfg)?;
        let (rows, hint) = match render::build_rows(cfg, metrics.cols) {
            Ok(rows) => (rows, None),
            Err(e) => {
                let hint = if cfg.content.text.trim().is_empty() {
                    "输入要练习的文字后即可预览".to_string()
                } else {
                    format!("{e:#}")
                };
                (Vec::new(), Some(hint))
            }
        };
        let missing = match probe.and_then(|p| p.face()) {
            Some(face) => render::detect_missing(&face, &rows),
            None => Vec::new(),
        };
        Ok(Self {
            metrics,
            rows,
            missing,
            hint,
        })
    }

    pub fn pages(&self) -> usize {
        layout::page_count(self.rows.len(), self.metrics.rows_per_page)
    }
}

/// 预览缓存：以「配置快照 + 字体版本」为失效键。
#[derive(Default)]
pub struct PreviewCache {
    snapshot: Option<Config>,
    epoch_used: u64,
    pub data: Option<PreviewData>,
    pub error: Option<String>,
}

impl PreviewCache {
    /// 是否需要重建（供防抖判断）。
    pub fn needs_rebuild(&self, cfg: &Config, epoch: u64) -> bool {
        self.snapshot.as_ref() != Some(cfg) || self.epoch_used != epoch
    }

    /// 配置或字体变化时才重建派生数据；颜色/缩放变化不触发重排。
    pub fn refresh(&mut self, cfg: &Config, probe: Option<&FontProbe>, epoch: u64) {
        if !self.needs_rebuild(cfg, epoch) {
            return;
        }
        self.snapshot = Some(cfg.clone());
        self.epoch_used = epoch;
        match PreviewData::build(cfg, probe) {
            Ok(data) => {
                self.data = Some(data);
                self.error = None;
            }
            Err(e) => {
                self.data = None;
                self.error = Some(format!("{e:#}"));
            }
        }
    }
}

/// 缩放模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoomMode {
    Fit,
    Actual,
    Manual,
}

/// 缩放状态。
#[derive(Debug, Clone, Copy)]
pub struct ZoomState {
    pub mode: ZoomMode,
    pub manual: f32,
}

impl Default for ZoomState {
    fn default() -> Self {
        Self {
            mode: ZoomMode::Fit,
            manual: 1.0,
        }
    }
}

/// 画一次预览（含顶部翻页/缩放工具条）。
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    cfg: &Config,
    cache: &PreviewCache,
    fonts: &FontManager,
    page: &mut usize,
    zoom: &mut ZoomState,
    show_missing: bool,
) {
    let pages = cache.data.as_ref().map(|d| d.pages()).unwrap_or(1).max(1);
    if *page + 1 > pages {
        *page = pages - 1;
    }

    ui.horizontal(|ui| {
        if ui
            .add_enabled(*page > 0, egui::Button::new("◀"))
            .clicked()
        {
            *page -= 1;
        }
        ui.label(
            egui::RichText::new(format!("第 {} / {} 页", *page + 1, pages))
                .color(muted())
                .size(13.0),
        );
        if ui
            .add_enabled(*page + 1 < pages, egui::Button::new("▶"))
            .clicked()
        {
            *page += 1;
        }
        ui.separator();
        ui.selectable_value(&mut zoom.mode, ZoomMode::Fit, "适配窗口");
        ui.selectable_value(&mut zoom.mode, ZoomMode::Actual, "100%");
        ui.selectable_value(&mut zoom.mode, ZoomMode::Manual, "手动");
        if zoom.mode == ZoomMode::Manual {
            ui.add(
                egui::Slider::new(&mut zoom.manual, 0.25..=4.0)
                    .show_value(false)
                    .fixed_decimals(2),
            );
            ui.label(
                egui::RichText::new(format!("{:.0}%", zoom.manual * 100.0))
                    .color(muted())
                    .size(12.0),
            );
        }
    });
    ui.add_space(6.0);

    let (response, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::drag());
    let canvas = response.rect;
    painter.rect_filled(canvas, 0.0, rgb(style::CANVAS_BG));

    let Some(data) = cache.data.as_ref() else {
        let msg = cache
            .error
            .clone()
            .unwrap_or_else(|| "请输入要练习的文字".to_string());
        painter.text(
            canvas.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::proportional(15.0),
            rgb(style::INK_MUTED),
        );
        return;
    };

    let m = &data.metrics;
    let pad = 28.0;
    let fit_scale = ((canvas.width() - pad * 2.0) / m.page_w_mm)
        .min((canvas.height() - pad * 2.0) / m.page_h_mm)
        .max(0.2);
    let scale = match zoom.mode {
        ZoomMode::Fit => fit_scale,
        ZoomMode::Actual => style::PX_PER_MM_96DPI,
        ZoomMode::Manual => style::PX_PER_MM_96DPI * zoom.manual,
    };

    let size = Vec2::new(m.page_w_mm * scale, m.page_h_mm * scale);
    let paper = Rect::from_center_size(canvas.center(), size);

    // 纸张与阴影
    painter.rect_filled(
        paper.translate(Vec2::new(3.0, 4.0)),
        2.0,
        Color32::from_black_alpha(24),
    );
    painter.rect_filled(paper, 2.0, rgb(style::PAPER_BG));

    let proj = |x_mm: f32, y_mm: f32| -> Pos2 {
        Pos2::new(paper.min.x + x_mm * scale, paper.max.y - y_mm * scale)
    };
    let clip = painter.with_clip_rect(paper.shrink(0.5));

    draw_grid(&clip, cfg, m, scale, &proj);
    draw_cells(&clip, cfg, m, data, *page, fonts, scale, &proj);
    draw_title_and_pageno(&clip, cfg, m, data.pages(), fonts, *page, scale, &proj);

    if show_missing && !data.missing.is_empty() {
        draw_missing(&clip, m, data, *page, scale, &proj);
    }

    if let Some(hint) = &data.hint {
        painter.text(
            canvas.center_bottom() - Vec2::new(0.0, 18.0),
            Align2::CENTER_CENTER,
            hint,
            FontId::proportional(13.0),
            rgb(style::INK_MUTED),
        );
    }
}

type Projection<'a> = &'a dyn Fn(f32, f32) -> Pos2;

fn draw_grid(painter: &egui::Painter, cfg: &Config, m: &Metrics, scale: f32, proj: Projection<'_>) {
    let line_color = color_or(&cfg.grid.line_color, (200, 200, 200));
    let stroke = Stroke::new((cfg.grid.line_width * 1.6).max(0.5), line_color);
    let g = geometry::grid_geometry(
        cfg,
        m.cols,
        m.rows_per_page,
        m.margin_mm,
        m.grid_top_mm,
        m.cell_mm,
    );

    for p in &g.borders {
        emit(painter, p, stroke, scale, proj);
    }
    if !g.guides.is_empty() {
        let guide_stroke = Stroke::new(stroke.width * 0.9, line_color.gamma_multiply(0.8));
        for p in &g.guides {
            if g.guides_dashed {
                let (phase, pattern) = style::GUIDE_DASH;
                let _ = phase;
                let dash = (pattern[0] * scale).max(1.0);
                let gap = (pattern[1] * scale).max(1.0);
                emit_dashed(painter, p, guide_stroke, dash, gap, proj);
            } else {
                emit(painter, p, guide_stroke, scale, proj);
            }
        }
    }
}

fn emit(
    painter: &egui::Painter,
    p: &Primitive,
    stroke: Stroke,
    _scale: f32,
    proj: Projection<'_>,
) {
    match *p {
        Primitive::Line {
            x1_mm,
            y1_mm,
            x2_mm,
            y2_mm,
        } => {
            painter.line_segment([proj(x1_mm, y1_mm), proj(x2_mm, y2_mm)], stroke);
        }
        Primitive::Rect {
            x_mm,
            y_mm,
            w_mm,
            h_mm,
        } => {
            let a = proj(x_mm, y_mm + h_mm);
            let b = proj(x_mm + w_mm, y_mm);
            painter.rect_stroke(
                Rect::from_two_pos(a, b),
                0.0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
    }
}

fn emit_dashed(
    painter: &egui::Painter,
    p: &Primitive,
    stroke: Stroke,
    dash: f32,
    gap: f32,
    proj: Projection<'_>,
) {
    if let Primitive::Line {
        x1_mm,
        y1_mm,
        x2_mm,
        y2_mm,
    } = *p
    {
        let shapes = egui::Shape::dashed_line(
            &[proj(x1_mm, y1_mm), proj(x2_mm, y2_mm)],
            stroke,
            dash,
            gap,
        );
        painter.extend(shapes);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_cells(
    painter: &egui::Painter,
    cfg: &Config,
    m: &Metrics,
    data: &PreviewData,
    page: usize,
    fonts: &FontManager,
    scale: f32,
    proj: Projection<'_>,
) {
    let trace_color = color_or(&cfg.content.trace_color, (180, 180, 180));
    let solid_color = color_or(&cfg.content.solid_color, (26, 26, 26));
    let size = (cfg.font.char_scale * m.cell_mm * scale).max(1.0);
    let family = fonts.preview_family();
    let font_id = FontId::new(size, family);

    let row_start = page * m.rows_per_page;
    let row_end = (row_start + m.rows_per_page).min(data.rows.len());
    for (local_row, row_cells) in data.rows[row_start..row_end].iter().enumerate() {
        let cell_top = m.grid_top_mm - local_row as f32 * m.cell_mm;
        for (col, item) in row_cells.iter().enumerate() {
            let Cell::Char { ch, trace } = *item else {
                continue;
            };
            let cx = m.margin_mm + col as f32 * m.cell_mm + m.cell_mm / 2.0;
            let cy = cell_top - m.cell_mm / 2.0;
            let color = if trace { trace_color } else { solid_color };
            painter.text(
                proj(cx, cy),
                Align2::CENTER_CENTER,
                ch,
                font_id.clone(),
                color,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_title_and_pageno(
    painter: &egui::Painter,
    cfg: &Config,
    m: &Metrics,
    pages: usize,
    fonts: &FontManager,
    page: usize,
    scale: f32,
    proj: Projection<'_>,
) {
    let family = fonts.preview_family();
    let center_x = m.page_w_mm / 2.0;

    if page == 0 && !cfg.output.title.trim().is_empty() {
        let size = style::TITLE_FONT_SIZE_PT / MM_TO_PT * scale;
        painter.text(
            proj(center_x, m.page_h_mm - m.margin_mm - style::TITLE_BASELINE_OFFSET_MM),
            Align2::CENTER_CENTER,
            &cfg.output.title,
            FontId::new(size, family.clone()),
            color_or(&cfg.content.solid_color, (26, 26, 26)),
        );
    }

    if pages > 1 {
        let size = style::PAGE_NO_FONT_SIZE_PT / MM_TO_PT * scale;
        painter.text(
            proj(center_x, m.margin_mm * style::PAGE_NO_BASELINE_RATIO),
            Align2::CENTER_CENTER,
            format!("- {} -", page + 1),
            FontId::new(size, family),
            rgb((
                (style::PAGE_NO_COLOR.0 * 255.0) as u8,
                (style::PAGE_NO_COLOR.1 * 255.0) as u8,
                (style::PAGE_NO_COLOR.2 * 255.0) as u8,
            )),
        );
    }
}

fn draw_missing(
    painter: &egui::Painter,
    m: &Metrics,
    data: &PreviewData,
    page: usize,
    scale: f32,
    proj: Projection<'_>,
) {
    let stroke = Stroke::new(1.4, rgb(style::MISSING_COLOR));
    let (_, pattern) = style::MISSING_DASH;
    let dash = (pattern[0] * scale * 0.6).max(1.5);
    let gap = (pattern[1] * scale * 0.6).max(1.5);

    let row_start = page * m.rows_per_page;
    let row_end = (row_start + m.rows_per_page).min(data.rows.len());
    for (local_row, row_cells) in data.rows[row_start..row_end].iter().enumerate() {
        let cell_top = m.grid_top_mm - local_row as f32 * m.cell_mm;
        for (col, item) in row_cells.iter().enumerate() {
            let Cell::Char { ch, .. } = *item else {
                continue;
            };
            if !data.missing.contains(&ch) {
                continue;
            }
            let x = m.margin_mm + col as f32 * m.cell_mm;
            let y = cell_top - m.cell_mm;
            let inset = m.cell_mm * 0.08;
            let a = proj(x + inset, y + m.cell_mm - inset);
            let b = proj(x + m.cell_mm - inset, y + inset);
            let rect = Rect::from_two_pos(a, b);
            for (p1, p2) in [
                (rect.left_top(), rect.right_top()),
                (rect.right_top(), rect.right_bottom()),
                (rect.right_bottom(), rect.left_bottom()),
                (rect.left_bottom(), rect.left_top()),
            ] {
                painter.extend(egui::Shape::dashed_line(&[p1, p2], stroke, dash, gap));
            }
        }
    }
}

fn color_or(hex: &str, fallback: (u8, u8, u8)) -> Color32 {
    let (r, g, b) = crate::font::hex_to_rgb8(hex).unwrap_or(fallback);
    Color32::from_rgb(r, g, b)
}

fn rgb(c: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

fn muted() -> Color32 {
    rgb(style::INK_MUTED)
}
