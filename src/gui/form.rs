//! 参数面板：导航式分组 + 卡片式布局。
//!
//! 每帧只渲染当前分组；只改数据与收集意图（`Action`），不读盘、不弹对话框、不起线程。

use egui::{CornerRadius, RichText, Stroke, Ui};

use crate::config::{Config, GridStyle, Mode, OnMissing, Paper};
use crate::font::{hex_to_rgb8, rgb8_to_hex};
use crate::style;

use super::Action;

/// 左侧参数面板的分组标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// 练习内容（整块大文本框）。
    #[default]
    Content,
    Font,
    Layout,
    Practice,
    Colors,
    Advanced,
}

impl Tab {
    const ALL: [Tab; 6] = [
        Tab::Content,
        Tab::Font,
        Tab::Layout,
        Tab::Practice,
        Tab::Colors,
        Tab::Advanced,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Content => "内容",
            Tab::Font => "字体",
            Tab::Layout => "版式",
            Tab::Practice => "练习",
            Tab::Colors => "配色",
            Tab::Advanced => "高级",
        }
    }
}

/// 渲染左侧导航栏与当前分组内容。
pub fn show(ui: &mut Ui, cfg: &mut Config, tab: &mut Tab, actions: &mut Vec<Action>) {
    nav_bar(ui, tab);
    ui.add_space(12.0);

    let available_h = ui.available_height();
    match *tab {
        Tab::Content => content_panel(ui, cfg, available_h),
        Tab::Font => scroll_body(ui, |ui| font_panel(ui, cfg, actions)),
        Tab::Layout => scroll_body(ui, |ui| layout_panel(ui, cfg)),
        Tab::Practice => scroll_body(ui, |ui| practice_panel(ui, cfg)),
        Tab::Colors => scroll_body(ui, |ui| colors_panel(ui, cfg)),
        Tab::Advanced => scroll_body(ui, |ui| advanced_panel(ui, cfg, actions)),
    }
}

/// 两行三列的胶囊导航栏，当前分组高亮显示。
fn nav_bar(ui: &mut Ui, tab: &mut Tab) {
    let gap = 6.0;
    let width = ui.available_width();
    let col_w = ((width - gap * 2.0) / 3.0).floor().max(56.0);
    for (row_idx, row) in Tab::ALL.chunks(3).enumerate() {
        if row_idx > 0 {
            ui.add_space(gap);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &t in row {
                if choice_button(ui, *tab == t, t.label(), col_w, 34.0) {
                    *tab = t;
                }
            }
        });
    }
}

fn content_panel(ui: &mut Ui, cfg: &mut Config, available_h: f32) {
    let card_h = (available_h - 30.0).max(220.0);
    let (char_count, skipped_punct) = crate::layout::char_counts(&cfg.content);
    card_frame().show(ui, |ui| {
        ui.set_min_size(egui::vec2(ui.available_width(), card_h));
        ui.horizontal(|ui| {
            ui.label(RichText::new("练习内容").size(15.5).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if skipped_punct > 0 {
                    format!("{char_count} 字 · 跳过 {skipped_punct} 标点")
                } else {
                    format!("{char_count} 字")
                };
                ui.label(RichText::new(label).size(12.0).color(rgb(style::INK_MUTED)));
            });
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new("输入要练习的文字，多行会按当前版式自动排版")
                .size(12.0)
                .color(rgb(style::INK_MUTED)),
        );
        ui.add_space(10.0);

        let footer_h = 30.0;
        let editor_h = (ui.available_height() - footer_h).max(160.0);
        egui::ScrollArea::vertical()
            .id_salt("content-editor-scroll")
            .max_height(editor_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut cfg.content.text)
                        .desired_width(f32::INFINITY)
                        .min_size(egui::vec2(
                            ui.available_width(),
                            (editor_h - 4.0).max(140.0),
                        ))
                        .hint_text("床前明月光\n疑是地上霜\n举头望明月\n低头思故乡")
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::same(2)),
                );
            });
        ui.add_space(6.0);
        if skipped_punct > 0 {
            hint(
                ui,
                "标点已按设置跳过，可在「高级」中关闭；方格 / 田字格 / 米字格会忽略换行。",
            );
        } else {
            hint(ui, "方格 / 田字格 / 米字格会忽略换行；线本按行排版。");
        }
    });
}

fn font_panel(ui: &mut Ui, cfg: &mut Config, actions: &mut Vec<Action>) {
    card(ui, |ui| {
        panel_heading(
            ui,
            "字体",
            "选择 .ttf / .otf / .ttc 字体文件；缺字会在预览中以朱红虚线标出",
        );
        field_label(ui, "字体文件");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut cfg.font.path)
                    .desired_width(ui.available_width() - 78.0)
                    .hint_text("选择或粘贴字体路径"),
            );
            if ui.add(secondary_button("浏览…")).clicked() {
                actions.push(Action::PickFont);
            }
        });

        ui.add_space(12.0);
        let is_ttc = cfg.font.path.to_lowercase().ends_with(".ttc");
        if is_ttc {
            field_label(ui, "face 序号");
            ui.add(
                egui::DragValue::new(&mut cfg.font.index)
                    .speed(0.05)
                    .range(0..=64),
            );
            hint(ui, "字体集合（.ttc）中的第几个字形面，通常为 0");
        } else {
            hint(ui, "仅 .ttc 字体集合需要指定 face 序号");
        }

        ui.add_space(12.0);
        field_label(ui, "字占格比例");
        ui.add(egui::Slider::new(&mut cfg.font.char_scale, 0.1..=1.0).fixed_decimals(2));
        hint(ui, "字越大越占满格子，建议 0.75 ~ 0.85");
    });
}

fn layout_panel(ui: &mut Ui, cfg: &mut Config) {
    card(ui, |ui| {
        panel_heading(ui, "版式", "纸张、格型、格距与页边距");
        field_label(ui, "纸张");
        segmented_row(
            ui,
            &mut cfg.page.paper,
            &[
                (Paper::A4, paper_label(Paper::A4)),
                (Paper::A5, paper_label(Paper::A5)),
                (Paper::B5, paper_label(Paper::B5)),
                (Paper::Letter, paper_label(Paper::Letter)),
            ],
        );

        ui.add_space(12.0);
        field_label(ui, "格型");
        segmented_row(
            ui,
            &mut cfg.grid.style,
            &[
                (GridStyle::Tian, style_label(GridStyle::Tian)),
                (GridStyle::Mizi, style_label(GridStyle::Mizi)),
                (GridStyle::Fangge, style_label(GridStyle::Fangge)),
                (GridStyle::Xianben, style_label(GridStyle::Xianben)),
            ],
        );

        ui.add_space(12.0);
        field_label(ui, "格子大小");
        ui.horizontal(|ui| {
            ui.add(
                egui::DragValue::new(&mut cfg.grid.cell_mm)
                    .speed(0.1)
                    .range(1.0..=60.0)
                    .suffix(" mm"),
            );
            if cfg.grid.cell_mm < 5.0 {
                warn(ui, "至少 5mm");
            }
        });
        hint(ui, "建议 10 ~ 20mm，格子越小每页能排越多字");

        ui.add_space(12.0);
        field_label(ui, "页边距");
        ui.add(
            egui::Slider::new(&mut cfg.page.margin_mm, 5.0..=30.0)
                .fixed_decimals(0)
                .suffix(" mm"),
        );
    });
}

fn practice_panel(ui: &mut Ui, cfg: &mut Config) {
    card(ui, |ui| {
        panel_heading(ui, "练习", "练习模式与每字所占格数");
        field_label(ui, "练习模式");
        segmented_row(
            ui,
            &mut cfg.content.mode,
            &[
                (Mode::Fanhong, mode_label(Mode::Fanhong)),
                (Mode::Trace, mode_label(Mode::Trace)),
                (Mode::Solid, mode_label(Mode::Solid)),
            ],
        );
        ui.add_space(4.0);
        hint(
            ui,
            match cfg.content.mode {
                Mode::Fanhong => "每字第一格为实心范字，其余为描红",
                Mode::Trace => "全部为浅色描红，适合直接临摹",
                Mode::Solid => "全部为实心范字",
            },
        );

        ui.add_space(12.0);
        let line_mode = cfg.grid.style == GridStyle::Xianben;
        if line_mode {
            counter_row(
                ui,
                "线本空行",
                "每行范字后空几行用于仿写",
                &mut cfg.content.blank_lines,
            );
            hint(ui, "线本样式下，重复 / 留空不起作用");
        } else {
            counter_row(ui, "每字重复", "每个字连续写几格", &mut cfg.content.repeat);
            counter_row(ui, "留空", "每字后留几个空格临写", &mut cfg.content.blanks);
        }
    });
}

fn colors_panel(ui: &mut Ui, cfg: &mut Config) {
    card(ui, |ui| {
        panel_heading(ui, "配色与标题", "格线、字色、页眉标题与缺字处理");
        field_label(ui, "颜色");
        let mut grid_rgb = rgb_array(&cfg.grid.line_color, [200, 200, 200]);
        let mut trace_rgb = rgb_array(&cfg.content.trace_color, [180, 180, 180]);
        let mut solid_rgb = rgb_array(&cfg.content.solid_color, [26, 26, 26]);
        let mut changed = false;

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            changed |= color_item(ui, "格线", &mut grid_rgb);
            changed |= color_item(ui, "描红", &mut trace_rgb);
            changed |= color_item(ui, "实心", &mut solid_rgb);
        });
        if changed {
            cfg.grid.line_color = rgb8_to_hex((grid_rgb[0], grid_rgb[1], grid_rgb[2]));
            cfg.content.trace_color = rgb8_to_hex((trace_rgb[0], trace_rgb[1], trace_rgb[2]));
            cfg.content.solid_color = rgb8_to_hex((solid_rgb[0], solid_rgb[1], solid_rgb[2]));
        }

        ui.add_space(12.0);
        field_label(ui, "页眉标题");
        ui.add(
            egui::TextEdit::singleline(&mut cfg.output.title)
                .desired_width(f32::INFINITY)
                .hint_text("留空则不显示"),
        );

        ui.add_space(12.0);
        field_label(ui, "缺字处理");
        segmented_row(
            ui,
            &mut cfg.content.on_missing,
            &[
                (OnMissing::Warn, missing_label(OnMissing::Warn)),
                (OnMissing::Error, missing_label(OnMissing::Error)),
                (OnMissing::Ignore, missing_label(OnMissing::Ignore)),
            ],
        );
        ui.add_space(4.0);
        hint(
            ui,
            match cfg.content.on_missing {
                OnMissing::Warn => "缺字仍生成 PDF，并在状态栏与 stderr 提示",
                OnMissing::Error => "缺字时禁止导出 PDF",
                OnMissing::Ignore => "不提示缺字",
            },
        );
    });
}

fn color_item(ui: &mut Ui, label: &str, rgb_value: &mut [u8; 3]) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(12.0).color(rgb(style::INK_MUTED)));
        if ui.color_edit_button_srgb(rgb_value).changed() {
            changed = true;
        }
    });
    changed
}

fn secondary_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).size(13.0).color(rgb(style::INK)))
        .fill(rgb(style::CARD_BG))
        .stroke(Stroke::new(1.0, rgb(style::BORDER)))
        .corner_radius(CornerRadius::same(9))
}

/// 通用卡片背景。
fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(rgb(style::CARD_BG))
        .stroke(Stroke::new(1.0, rgb(style::BORDER)))
        .corner_radius(12)
        .inner_margin(egui::Margin::symmetric(14, 14))
}

fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    card_frame().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
}

fn scroll_body(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::ScrollArea::vertical()
        .id_salt("form-scroll")
        .auto_shrink([false, false])
        .show(ui, add);
}

fn panel_heading(ui: &mut Ui, title: &str, desc: &str) {
    ui.label(
        RichText::new(title)
            .size(15.5)
            .strong()
            .color(rgb(style::INK)),
    );
    ui.add_space(2.0);
    ui.label(RichText::new(desc).size(12.0).color(rgb(style::INK_MUTED)));
    ui.add_space(12.0);
}

fn field_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(12.0)
            .strong()
            .color(rgb(style::INK_MUTED)),
    );
    ui.add_space(4.0);
}

fn choice_button(ui: &mut Ui, selected: bool, label: &str, width: f32, height: f32) -> bool {
    let text = RichText::new(label).size(13.0).color(if selected {
        egui::Color32::WHITE
    } else {
        rgb(style::INK)
    });
    let mut button = egui::Button::new(text)
        .corner_radius(CornerRadius::same(9))
        .min_size(egui::vec2(width, height));
    button = if selected {
        button.fill(rgb(style::INK)).stroke(Stroke::NONE)
    } else {
        button
            .fill(rgb(style::CARD_BG))
            .stroke(Stroke::new(1.0, rgb(style::BORDER)))
    };
    ui.add(button).clicked()
}

fn segmented_row<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) {
    let gap = 6.0;
    let count = options.len() as f32;
    let col_w = ((ui.available_width() - gap * (count - 1.0)) / count)
        .floor()
        .max(48.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for &(option, label) in options {
            if choice_button(ui, *value == option, label, col_w, 32.0) {
                *value = option;
            }
        }
    });
}

/// 高级分组：单独抽出便于无头渲染测试。
fn advanced_panel(ui: &mut Ui, cfg: &mut Config, actions: &mut Vec<Action>) {
    card(ui, |ui| {
        panel_heading(ui, "高级", "网格细节、界面字体与默认值");
        field_label(ui, "格线宽度");
        ui.add(
            egui::DragValue::new(&mut cfg.grid.line_width)
                .speed(0.05)
                .range(0.1..=3.0)
                .suffix(" pt"),
        );
        ui.add_space(10.0);
        ui.checkbox(&mut cfg.grid.guide_dashed, "辅助线使用虚线");
        ui.checkbox(&mut cfg.content.skip_punctuation, "跳过空白与常见标点");
        ui.add_space(14.0);
        field_label(ui, "界面字体");
        if ui.add(secondary_button("选择界面字体…")).clicked() {
            actions.push(Action::PickUiFont);
        }
        hint(ui, "界面出现方框时，用它指定一款中文字体");
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(10.0);
        if ui
            .add_sized(
                [ui.available_width(), 34.0],
                secondary_button("恢复默认参数"),
            )
            .clicked()
        {
            restore_defaults(cfg);
        }
        hint(ui, "「恢复默认」会保留文字与字体路径");
    });
}

/// 恢复默认参数，但保留用户已填写的文字与字体路径。
fn restore_defaults(cfg: &mut Config) {
    let text = std::mem::take(&mut cfg.content.text);
    let path = std::mem::take(&mut cfg.font.path);
    *cfg = Config::default();
    cfg.content.text = text;
    cfg.font.path = path;
}

fn counter_row(ui: &mut Ui, label: &str, desc: &str, value: &mut u32) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(label).size(13.0).color(rgb(style::INK)));
            ui.label(RichText::new(desc).size(11.0).color(rgb(style::INK_MUTED)));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::DragValue::new(value).speed(0.05).range(0..=20));
        });
    });
    ui.add_space(8.0);
}

fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(rgb(style::INK_MUTED)));
}

fn warn(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(rgb(style::ACCENT)));
}

fn rgb(c: (u8, u8, u8)) -> egui::Color32 {
    egui::Color32::from_rgb(c.0, c.1, c.2)
}

fn rgb_array(hex: &str, fallback: [u8; 3]) -> [u8; 3] {
    match hex_to_rgb8(hex) {
        Ok((r, g, b)) => [r, g, b],
        Err(_) => fallback,
    }
}

fn paper_label(p: Paper) -> &'static str {
    match p {
        Paper::A4 => "A4",
        Paper::A5 => "A5",
        Paper::B5 => "B5",
        Paper::Letter => "Letter",
    }
}

fn style_label(s: GridStyle) -> &'static str {
    match s {
        GridStyle::Tian => "田字格",
        GridStyle::Mizi => "米字格",
        GridStyle::Fangge => "方格",
        GridStyle::Xianben => "线本",
    }
}

fn mode_label(m: Mode) -> &'static str {
    match m {
        Mode::Solid => "实心",
        Mode::Trace => "描红",
        Mode::Fanhong => "范红",
    }
}

fn missing_label(v: OnMissing) -> &'static str {
    match v {
        OnMissing::Warn => "告警",
        OnMissing::Error => "报错",
        OnMissing::Ignore => "忽略",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        }
    }

    fn run_ui(ctx: &egui::Context, mut f: impl FnMut(&mut egui::Ui)) {
        let mut out = ctx.run_ui(input(), |ui| f(ui));
        out.textures_delta.clear();
    }

    #[test]
    fn labels_cover_all_enum_variants() {
        assert_eq!(paper_label(Paper::A4), "A4");
        assert_eq!(paper_label(Paper::A5), "A5");
        assert_eq!(paper_label(Paper::B5), "B5");
        assert_eq!(paper_label(Paper::Letter), "Letter");

        assert_eq!(style_label(GridStyle::Tian), "田字格");
        assert_eq!(style_label(GridStyle::Mizi), "米字格");
        assert_eq!(style_label(GridStyle::Fangge), "方格");
        assert_eq!(style_label(GridStyle::Xianben), "线本");

        assert_eq!(mode_label(Mode::Solid), "实心");
        assert_eq!(mode_label(Mode::Trace), "描红");
        assert_eq!(mode_label(Mode::Fanhong), "范红");

        assert_eq!(missing_label(OnMissing::Warn), "告警");
        assert_eq!(missing_label(OnMissing::Error), "报错");
        assert_eq!(missing_label(OnMissing::Ignore), "忽略");

        let labels: Vec<&str> = Tab::ALL.iter().map(|t| t.label()).collect();
        assert_eq!(labels, vec!["内容", "字体", "版式", "练习", "配色", "高级"]);
    }

    #[test]
    fn color_helpers_parse_or_fall_back() {
        assert_eq!(rgb((1, 2, 3)), egui::Color32::from_rgb(1, 2, 3));
        assert_eq!(rgb_array("C8C8C8", [0, 0, 0]), [200, 200, 200]);
        assert_eq!(rgb_array("bad", [9, 8, 7]), [9, 8, 7]);
    }

    #[test]
    fn restore_defaults_keeps_text_and_font_path() {
        let mut cfg = Config::default();
        cfg.content.text = "床前明月光".to_string();
        cfg.font.path = "/tmp/f.ttf".to_string();
        cfg.font.index = 3;
        cfg.page.paper = Paper::A5;
        cfg.grid.style = GridStyle::Xianben;
        cfg.content.repeat = 9;
        cfg.content.mode = Mode::Solid;
        cfg.output.title = "临时标题".to_string();

        restore_defaults(&mut cfg);
        assert_eq!(cfg.content.text, "床前明月光");
        assert_eq!(cfg.font.path, "/tmp/f.ttf");
        assert_eq!(cfg.font.index, 0);
        assert_eq!(cfg.page.paper, Paper::A4);
        assert_eq!(cfg.grid.style, GridStyle::Mizi);
        assert_eq!(cfg.content.repeat, 3);
        assert_eq!(cfg.content.mode, Mode::Fanhong);
        assert_eq!(cfg.output.title, "");
    }

    #[test]
    fn all_tabs_render_headlessly() {
        let ctx = egui::Context::default();
        let mut cfg = Config::default();
        cfg.content.text = "床前明月".to_string();
        cfg.font.path = "/tmp/font.ttf".to_string();
        cfg.grid.line_color = "bad".to_string();
        cfg.content.trace_color = "bad".to_string();
        cfg.content.solid_color = "bad".to_string();
        let mut actions = Vec::new();

        for tab in Tab::ALL {
            let mut current = tab;
            run_ui(&ctx, |ui| {
                show(ui, &mut cfg, &mut current, &mut actions);
            });
            assert_eq!(current, tab);
        }
        assert!(actions.is_empty());

        // 线本模式 + 越界格子 + ttc 路径 + 各分组
        cfg.grid.style = GridStyle::Xianben;
        cfg.grid.cell_mm = 3.0;
        cfg.font.path = "/tmp/font.ttc".to_string();
        cfg.font.index = 2;
        cfg.content.mode = Mode::Trace;
        cfg.page.paper = Paper::Letter;
        cfg.content.on_missing = OnMissing::Ignore;
        cfg.content.text = "，床前".to_string();
        for tab in Tab::ALL {
            let mut current = tab;
            run_ui(&ctx, |ui| {
                show(ui, &mut cfg, &mut current, &mut actions);
            });
        }
        assert!(actions.is_empty());
    }
}
