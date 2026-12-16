//! 实时预览：整页网格、汉字、标题、页码与缺字叠加层。
//!
//! 所有几何都来自 `render::metrics` 与 `geometry::grid_geometry`，
//! 预览侧只做毫米 → 屏幕点的线性缩放，不做任何版式推导。

use anyhow::Result;
use egui::{Align2, Color32, FontId, Pos2, Rect, RichText, Stroke, Vec2};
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

/// 把页码限制在 [0, pages-1]。
fn clamp_page(page: &mut usize, pages: usize) {
    let pages = pages.max(1);
    if *page + 1 > pages {
        *page = pages - 1;
    }
}

/// 由缩放模式与画布尺寸计算 1mm 对应的屏幕点数。
fn resolve_scale(mode: ZoomMode, manual: f32, canvas: Rect, m: &Metrics) -> f32 {
    let pad = 28.0;
    let fit_scale = ((canvas.width() - pad * 2.0) / m.page_w_mm)
        .min((canvas.height() - pad * 2.0) / m.page_h_mm)
        .max(0.2);
    match mode {
        ZoomMode::Fit => fit_scale,
        ZoomMode::Actual => style::PX_PER_MM_96DPI,
        ZoomMode::Manual => style::PX_PER_MM_96DPI * manual,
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
    clamp_page(page, pages);

    let toolbar_w = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(toolbar_w, 32.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            if ui
                .add_enabled(
                    *page > 0,
                    egui::Button::new(RichText::new("‹").size(18.0))
                        .fill(rgb(style::CARD_BG))
                        .stroke(Stroke::new(1.0, rgb(style::BORDER)))
                        .corner_radius(8)
                        .min_size(Vec2::new(30.0, 28.0)),
                )
                .clicked()
            {
                *page -= 1;
            }
            egui::Frame::new()
                .fill(rgb(style::CARD_BG))
                .stroke(Stroke::new(1.0, rgb(style::BORDER)))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("第 {} / {} 页", *page + 1, pages))
                            .color(rgb(style::INK))
                            .size(12.5),
                    );
                });
            if ui
                .add_enabled(
                    *page + 1 < pages,
                    egui::Button::new(RichText::new("›").size(18.0))
                        .fill(rgb(style::CARD_BG))
                        .stroke(Stroke::new(1.0, rgb(style::BORDER)))
                        .corner_radius(8)
                        .min_size(Vec2::new(30.0, 28.0)),
                )
                .clicked()
            {
                *page += 1;
            }
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);
            for (mode, label) in [
                (ZoomMode::Fit, "适配窗口"),
                (ZoomMode::Actual, "100%"),
                (ZoomMode::Manual, "手动"),
            ] {
                if zoom_pill(ui, zoom.mode == mode, label) {
                    zoom.mode = mode;
                }
            }
            if zoom.mode == ZoomMode::Manual {
                ui.add_space(4.0);
                ui.add(
                    egui::Slider::new(&mut zoom.manual, 0.25..=4.0)
                        .show_value(false)
                        .fixed_decimals(2),
                );
                ui.label(
                    RichText::new(format!("{:.0}%", zoom.manual * 100.0))
                        .color(muted())
                        .size(12.0),
                );
            }
        },
    );
    ui.add_space(8.0);

    let (response, painter) = ui.allocate_painter(ui.available_size(), egui::Sense::drag());
    let canvas = response.rect;
    painter.rect_filled(canvas, 12.0, rgb(style::CANVAS_BG));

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
    let scale = resolve_scale(zoom.mode, zoom.manual, canvas, m);

    let size = Vec2::new(m.page_w_mm * scale, m.page_h_mm * scale);
    let paper = Rect::from_center_size(canvas.center(), size);

    // 纸张与柔和阴影
    painter.rect_filled(
        paper.translate(Vec2::new(4.0, 6.0)),
        3.0,
        Color32::from_black_alpha(16),
    );
    painter.rect_filled(
        paper.translate(Vec2::new(2.0, 3.0)),
        3.0,
        Color32::from_black_alpha(18),
    );
    painter.rect_filled(paper, 3.0, rgb(style::PAPER_BG));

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

fn emit(painter: &egui::Painter, p: &Primitive, stroke: Stroke, _scale: f32, proj: Projection<'_>) {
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
        let shapes =
            egui::Shape::dashed_line(&[proj(x1_mm, y1_mm), proj(x2_mm, y2_mm)], stroke, dash, gap);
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
            proj(
                center_x,
                m.page_h_mm - m.margin_mm - style::TITLE_BASELINE_OFFSET_MM,
            ),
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

fn zoom_pill(ui: &mut egui::Ui, selected: bool, label: &str) -> bool {
    let text = RichText::new(label).size(12.5).color(if selected {
        Color32::WHITE
    } else {
        rgb(style::INK)
    });
    let mut button = egui::Button::new(text)
        .corner_radius(9)
        .min_size(Vec2::new(0.0, 28.0));
    button = if selected {
        button.fill(rgb(style::INK)).stroke(Stroke::NONE)
    } else {
        button
            .fill(rgb(style::CARD_BG))
            .stroke(Stroke::new(1.0, rgb(style::BORDER)))
    };
    ui.add(button).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GridStyle;

    fn input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::Vec2::new(1280.0, 800.0),
            )),
            ..Default::default()
        }
    }

    fn run_ui(ctx: &egui::Context, mut f: impl FnMut(&mut egui::Ui)) {
        let mut out = ctx.run_ui(input(), |ui| f(ui));
        out.textures_delta.clear();
    }

    #[test]
    fn zoom_state_defaults_to_fit() {
        let z = ZoomState::default();
        assert_eq!(z.mode, ZoomMode::Fit);
        assert_eq!(z.manual, 1.0);
    }

    #[test]
    fn clamp_page_keeps_page_in_range() {
        let mut p = 0;
        clamp_page(&mut p, 3);
        assert_eq!(p, 0);

        p = 5;
        clamp_page(&mut p, 3);
        assert_eq!(p, 2);

        p = 4;
        clamp_page(&mut p, 0);
        assert_eq!(p, 0, "pages 为 0 时按 1 页处理");
    }

    #[test]
    fn resolve_scale_handles_fit_actual_and_manual() {
        let m = render::metrics(&Config::default()).unwrap();
        let canvas = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let fit = resolve_scale(ZoomMode::Fit, 1.0, canvas, &m);
        let expect_fit = ((800.0 - 56.0) / 210.0_f32).min((600.0 - 56.0) / 297.0);
        assert!((fit - expect_fit).abs() < 1e-5, "{fit} vs {expect_fit}");

        assert_eq!(
            resolve_scale(ZoomMode::Actual, 0.5, canvas, &m),
            style::PX_PER_MM_96DPI
        );
        assert_eq!(
            resolve_scale(ZoomMode::Manual, 0.5, canvas, &m),
            style::PX_PER_MM_96DPI * 0.5
        );

        // 极小画布也不会退到负值/零，最小值 0.2
        let tiny = Rect::from_min_size(Pos2::ZERO, Vec2::new(10.0, 10.0));
        assert_eq!(resolve_scale(ZoomMode::Fit, 1.0, tiny, &m), 0.2);
    }

    #[test]
    fn font_probe_loads_reports_errors_and_parses_face() {
        let err = FontProbe::load("  ", 0).err().unwrap();
        assert!(err.contains("尚未选择字体文件"), "{err}");

        let missing = crate::test_support::temp_path("no-font", "ttf");
        let err = FontProbe::load(missing.to_str().unwrap(), 0).err().unwrap();
        assert!(err.contains("读取字体失败"), "{err}");

        let bad = crate::test_support::temp_path("bad-probe-font", "ttf");
        std::fs::write(&bad, b"not a font").unwrap();
        let probe = FontProbe::load(bad.to_str().unwrap(), 0).unwrap();
        assert!(probe.face().is_none());
        let _ = std::fs::remove_file(&bad);

        if let Some(font) = crate::test_support::system_font() {
            let probe = FontProbe::load(font.to_str().unwrap(), 0).unwrap();
            assert!(probe.face().is_some());
        }
    }

    fn missing_char_for(probe: &FontProbe) -> Option<char> {
        let face = probe.face()?;
        (0xE000u32..0xF8FF)
            .filter_map(char::from_u32)
            .find(|&ch| face.glyph_index(ch).is_none_or(|g| g.0 == 0))
    }

    #[test]
    fn preview_cache_rebuilds_only_when_invalidated() {
        let cfg = Config::default();
        let mut cache = PreviewCache::default();
        assert!(cache.needs_rebuild(&cfg, 0));
        cache.refresh(&cfg, None, 0);
        assert!(!cache.needs_rebuild(&cfg, 0));
        let data = cache.data.as_ref().unwrap();
        assert_eq!(data.pages(), 1);
        assert_eq!(data.hint.as_deref(), Some("输入要练习的文字后即可预览"));

        // 再刷新相同配置：直接返回（覆盖早退分支）
        cache.refresh(&cfg, None, 0);
        assert!(!cache.needs_rebuild(&cfg, 0));

        // 配置变化触发重建
        let mut changed = cfg.clone();
        changed.grid.style = GridStyle::Fangge;
        assert!(cache.needs_rebuild(&changed, 0));
        // 字体版本变化触发重建
        assert!(cache.needs_rebuild(&cfg, 1));

        // 页面放不下时进入错误状态
        let mut bad = cfg.clone();
        bad.page.margin_mm = 100.0;
        cache.refresh(&bad, None, 1);
        assert!(cache.data.is_none());
        assert!(cache
            .error
            .as_deref()
            .is_some_and(|e| e.contains("页面放不下格子")));

        // 恢复合法配置后清空错误
        cache.refresh(&cfg, None, 2);
        assert!(cache.data.is_some());
        assert!(cache.error.is_none());
    }

    #[test]
    fn preview_data_builds_hints_and_detects_missing() {
        // 有文字但内容全被跳过/非法时提示原始错误
        let mut cfg = Config::default();
        cfg.content.text = "，。".to_string();
        let data = PreviewData::build(&cfg, None).unwrap();
        assert!(data.rows.is_empty());
        let hint = data.hint.unwrap();
        assert!(hint.contains("没有可练习的字"), "{hint}");

        let Some(font) = crate::test_support::system_font() else {
            eprintln!("跳过：系统未找到可用字体");
            return;
        };
        let probe = FontProbe::load(font.to_str().unwrap(), 0).unwrap();
        let Some(missing_ch) = missing_char_for(&probe) else {
            eprintln!("跳过：测试字体覆盖了全部私有区字符");
            return;
        };

        if let Some(cjk) = crate::test_support::system_cjk_font_with("床前") {
            let probe_cjk = FontProbe::load(cjk.to_str().unwrap(), 0).unwrap();
            cfg.font.path = cjk.to_string_lossy().to_string();
            cfg.content.text = format!("床前{missing_ch}");
            let data = PreviewData::build(&cfg, Some(&probe_cjk)).unwrap();
            assert_eq!(data.missing, vec![missing_ch]);
            assert!(data.hint.is_none());
            assert!(!data.rows.is_empty());
        } else {
            cfg.font.path = font.to_string_lossy().to_string();
            cfg.content.text = format!("A{missing_ch}");
            let data = PreviewData::build(&cfg, Some(&probe)).unwrap();
            assert_eq!(data.missing, vec![missing_ch]);
            assert!(data.hint.is_none());
        }
    }

    #[test]
    fn color_or_falls_back_on_bad_hex() {
        assert_eq!(
            color_or("112233", (1, 2, 3)),
            Color32::from_rgb(0x11, 0x22, 0x33)
        );
        assert_eq!(color_or("oops", (1, 2, 3)), Color32::from_rgb(1, 2, 3));
    }

    #[test]
    fn show_renders_headlessly_with_all_zoom_modes() {
        let ctx = egui::Context::default();
        let fonts = FontManager::new(&ctx);
        let mut cfg = Config::default();
        cfg.content.text = "床前明月光疑是地上霜举头望明月低头思故乡".to_string();
        cfg.output.title = "静夜思".to_string();
        cfg.grid.cell_mm = 30.0;
        cfg.content.repeat = 3;
        cfg.content.blanks = 2;

        let mut cache = PreviewCache::default();
        cache.refresh(&cfg, None, 0);
        assert!(cache.data.is_some());
        let pages = cache.data.as_ref().unwrap().pages();
        assert!(pages > 1, "用例需要多页数据以绘制页码");

        let mut page = 99;
        let mut zoom = ZoomState::default();
        run_ui(&ctx, |ui| {
            show(ui, &cfg, &cache, &fonts, &mut page, &mut zoom, true)
        });
        assert!(page < pages);

        // 手动缩放渲染滑块
        zoom.mode = ZoomMode::Manual;
        zoom.manual = 0.5;
        let mut page = 0;
        run_ui(&ctx, |ui| {
            show(ui, &cfg, &cache, &fonts, &mut page, &mut zoom, true)
        });

        // 100% 缩放 + 缺字叠加层（直接构造 missing 数据）
        zoom.mode = ZoomMode::Actual;
        let mut data = PreviewData::build(&cfg, None).unwrap();
        data.missing = vec!['床'];
        let cache_with_missing = PreviewCache {
            snapshot: Some(cfg.clone()),
            epoch_used: 0,
            data: Some(data),
            error: None,
        };
        run_ui(&ctx, |ui| {
            show(
                ui,
                &cfg,
                &cache_with_missing,
                &fonts,
                &mut page,
                &mut zoom,
                true,
            )
        });
        run_ui(&ctx, |ui| {
            show(
                ui,
                &cfg,
                &cache_with_missing,
                &fonts,
                &mut page,
                &mut zoom,
                false,
            )
        });

        // 空数据：有 error 文案与无 error 文案
        let mut empty = PreviewCache {
            error: Some("出错了".to_string()),
            ..Default::default()
        };
        run_ui(&ctx, |ui| {
            show(ui, &cfg, &empty, &fonts, &mut page, &mut zoom, true)
        });
        empty.error = None;
        run_ui(&ctx, |ui| {
            show(ui, &cfg, &empty, &fonts, &mut page, &mut zoom, true)
        });
    }
}
