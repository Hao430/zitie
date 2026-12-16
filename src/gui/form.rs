//! 参数面板：把 `Config` 的每个字段映射到一个控件。
//!
//! 这里只改数据与收集意图（`Action`），不读盘、不弹对话框、不起线程。

use egui::{RichText, Ui};

use crate::config::{Config, GridStyle, Mode, OnMissing, Paper};
use crate::font::{hex_to_rgb8, rgb8_to_hex};
use crate::style;

use super::Action;

/// 渲染整个参数面板。
pub fn show(ui: &mut Ui, cfg: &mut Config, actions: &mut Vec<Action>) {
    section(ui, "内容", true, |ui| {
        ui.add(
            egui::TextEdit::multiline(&mut cfg.content.text)
                .desired_rows(5)
                .desired_width(f32::INFINITY)
                .hint_text("床前明月光"),
        );
        hint(ui, "方格样式会忽略换行；线本是按行排版");
    });

    section(ui, "字体", true, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut cfg.font.path)
                    .desired_width(ui.available_width() - 64.0)
                    .hint_text("选择 .ttf / .otf / .ttc"),
            );
            if ui.button("选择…").clicked() {
                actions.push(Action::PickFont);
            }
        });

        let is_ttc = cfg.font.path.to_lowercase().ends_with(".ttc");
        ui.horizontal(|ui| {
            ui.add_enabled_ui(is_ttc, |ui| {
                ui.label("face 序号");
                ui.add(
                    egui::DragValue::new(&mut cfg.font.index)
                        .speed(0.05)
                        .range(0..=64),
                );
            });
            if !is_ttc {
                hint(ui, "仅 .ttc 需要");
            }
        });

        ui.add(
            egui::Slider::new(&mut cfg.font.char_scale, 0.1..=1.0)
                .text("字占格")
                .fixed_decimals(2),
        );
    });

    section(ui, "版式", true, |ui| {
        ui.horizontal(|ui| {
            ui.label("纸张");
            egui::ComboBox::from_id_salt("paper")
                .selected_text(paper_label(cfg.page.paper))
                .show_ui(ui, |ui| {
                    for p in [Paper::A4, Paper::A5, Paper::B5, Paper::Letter] {
                        ui.selectable_value(&mut cfg.page.paper, p, paper_label(p));
                    }
                });
            ui.add_space(8.0);
            ui.label("格型");
            egui::ComboBox::from_id_salt("style")
                .selected_text(style_label(cfg.grid.style))
                .show_ui(ui, |ui| {
                    for s in [
                        GridStyle::Tian,
                        GridStyle::Mizi,
                        GridStyle::Fangge,
                        GridStyle::Xianben,
                    ] {
                        ui.selectable_value(&mut cfg.grid.style, s, style_label(s));
                    }
                });
        });

        ui.horizontal(|ui| {
            ui.label("格子");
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

        ui.add(
            egui::Slider::new(&mut cfg.page.margin_mm, 5.0..=30.0)
                .text("边距 mm")
                .fixed_decimals(0),
        );
    });

    section(ui, "练习", true, |ui| {
        ui.horizontal(|ui| {
            ui.label("模式");
            egui::ComboBox::from_id_salt("mode")
                .selected_text(mode_label(cfg.content.mode))
                .show_ui(ui, |ui| {
                    for m in [Mode::Solid, Mode::Trace, Mode::Fanhong] {
                        ui.selectable_value(&mut cfg.content.mode, m, mode_label(m));
                    }
                });
        });

        let line_mode = cfg.grid.style == GridStyle::Xianben;
        ui.add_enabled_ui(!line_mode, |ui| {
            counter(ui, "每字重复", &mut cfg.content.repeat);
            counter(ui, "留空", &mut cfg.content.blanks);
        });
        ui.add_enabled_ui(line_mode, |ui| {
            counter(ui, "线本空行", &mut cfg.content.blank_lines);
        });
        if line_mode {
            hint(ui, "线本样式下，重复/留空不起作用");
        }
    });

    section(ui, "颜色 / 标题", true, |ui| {
        let mut grid_rgb = rgb_array(&cfg.grid.line_color, [200, 200, 200]);
        let mut trace_rgb = rgb_array(&cfg.content.trace_color, [180, 180, 180]);
        let mut solid_rgb = rgb_array(&cfg.content.solid_color, [26, 26, 26]);
        let mut changed = false;

        ui.horizontal(|ui| {
            ui.label("格线");
            changed |= ui.color_edit_button_srgb(&mut grid_rgb).changed();
            ui.add_space(6.0);
            ui.label("描红");
            changed |= ui.color_edit_button_srgb(&mut trace_rgb).changed();
            ui.add_space(6.0);
            ui.label("实心");
            changed |= ui.color_edit_button_srgb(&mut solid_rgb).changed();
        });
        if changed {
            cfg.grid.line_color = rgb8_to_hex((grid_rgb[0], grid_rgb[1], grid_rgb[2]));
            cfg.content.trace_color = rgb8_to_hex((trace_rgb[0], trace_rgb[1], trace_rgb[2]));
            cfg.content.solid_color = rgb8_to_hex((solid_rgb[0], solid_rgb[1], solid_rgb[2]));
        }

        ui.horizontal(|ui| {
            ui.label("标题");
            ui.add(
                egui::TextEdit::singleline(&mut cfg.output.title)
                    .desired_width(ui.available_width())
                    .hint_text("留空则不显示"),
            );
        });

        ui.horizontal(|ui| {
            ui.label("缺字");
            egui::ComboBox::from_id_salt("on_missing")
                .selected_text(missing_label(cfg.content.on_missing))
                .show_ui(ui, |ui| {
                    for v in [OnMissing::Warn, OnMissing::Error, OnMissing::Ignore] {
                        ui.selectable_value(&mut cfg.content.on_missing, v, missing_label(v));
                    }
                });
        });
    });

    section(ui, "高级", false, |ui| {
        advanced_section(ui, cfg, actions);
    });

    ui.add_space(12.0);
    if ui.button("恢复默认参数").clicked() {
        restore_defaults(cfg);
    }
    hint(ui, "「恢复默认」会保留文字与字体路径");
}

/// 高级分组：单独抽出便于无头渲染测试。
fn advanced_section(ui: &mut Ui, cfg: &mut Config, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label("格线宽");
        ui.add(
            egui::DragValue::new(&mut cfg.grid.line_width)
                .speed(0.05)
                .range(0.1..=3.0)
                .suffix(" pt"),
        );
    });
    ui.checkbox(&mut cfg.grid.guide_dashed, "辅助线使用虚线");
    ui.checkbox(&mut cfg.content.skip_punctuation, "跳过空白与常见标点");
    if ui.button("选择界面字体…").clicked() {
        actions.push(Action::PickUiFont);
    }
    hint(ui, "界面出现方框时，用它指定一款中文字体");
}

/// 恢复默认参数，但保留用户已填写的文字与字体路径。
fn restore_defaults(cfg: &mut Config) {
    let text = std::mem::take(&mut cfg.content.text);
    let path = std::mem::take(&mut cfg.font.path);
    *cfg = Config::default();
    cfg.content.text = text;
    cfg.font.path = path;
}

fn section(ui: &mut Ui, title: &str, default_open: bool, add: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).strong().size(13.5))
        .default_open(default_open)
        .show(ui, |ui| {
            ui.add_space(4.0);
            add(ui);
            ui.add_space(6.0);
        });
}

fn counter(ui: &mut Ui, label: &str, value: &mut u32) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).speed(0.05).range(0..=20));
    });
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
    fn show_and_advanced_section_render_headlessly() {
        let ctx = egui::Context::default();
        let mut cfg = Config::default();
        cfg.content.text = "床前明月".to_string();
        cfg.font.path = "/tmp/font.ttf".to_string();
        cfg.grid.line_color = "bad".to_string();
        cfg.content.trace_color = "bad".to_string();
        cfg.content.solid_color = "bad".to_string();
        let mut actions = Vec::new();
        run_ui(&ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                show(ui, &mut cfg, &mut actions);
            });
        });
        assert!(actions.is_empty());

        // 线本模式 + 越界格子 + ttc 路径 + 高级分组
        cfg.grid.style = GridStyle::Xianben;
        cfg.grid.cell_mm = 3.0;
        cfg.font.path = "/tmp/font.ttc".to_string();
        cfg.font.index = 2;
        cfg.content.mode = Mode::Trace;
        cfg.page.paper = Paper::Letter;
        cfg.content.on_missing = OnMissing::Ignore;
        run_ui(&ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                show(ui, &mut cfg, &mut actions);
                advanced_section(ui, &mut cfg, &mut actions);
            });
        });
        assert!(actions.is_empty());
    }
}
