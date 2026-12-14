use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

/// 纸张规格（毫米）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Paper {
    #[default]
    A4,
    A5,
    B5,
    Letter,
}

impl Paper {
    /// 返回 (宽, 高)，单位毫米，纵向。
    pub fn size_mm(self) -> (f32, f32) {
        match self {
            Paper::A4 => (210.0, 297.0),
            Paper::A5 => (148.0, 210.0),
            Paper::B5 => (176.0, 250.0),
            Paper::Letter => (215.9, 279.4),
        }
    }
}

/// 格子样式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum GridStyle {
    /// 田字格：边框 + 横竖中线。
    Tian,
    /// 米字格：田字格 + 两条对角线。
    #[default]
    Mizi,
    /// 方格：仅边框。
    Fangge,
    /// 线本：仅横线，一行范字后留空行仿写。
    Xianben,
}

/// 练习模式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// 全部实心黑字（范字）。
    Solid,
    /// 全部浅色描红。
    Trace,
    /// 范红：每字第一格实心，其余描红。
    #[default]
    Fanhong,
}

/// 字体缺字时的处理方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OnMissing {
    /// 仅告警，继续生成（默认）。
    #[default]
    Warn,
    /// 直接报错，不生成。
    Error,
    /// 忽略，不提示。
    Ignore,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Output {
    /// 输出 PDF 路径。
    pub file: String,
    /// 页眉标题，留空则不要标题。
    pub title: String,
}

impl Default for Output {
    fn default() -> Self {
        Output {
            file: "字帖.pdf".to_string(),
            title: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Page {
    pub paper: Paper,
    /// 页边距，毫米。
    pub margin_mm: f32,
}

impl Default for Page {
    fn default() -> Self {
        Page {
            paper: Paper::A4,
            margin_mm: 14.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grid {
    pub style: GridStyle,
    /// 格子边长，毫米。
    pub cell_mm: f32,
    /// 格线颜色，十六进制 RRGGBB。
    pub line_color: String,
    /// 格线宽度，pt。
    pub line_width: f32,
    /// 辅助线（中线/对角线）是否用虚线。
    pub guide_dashed: bool,
}

impl Default for Grid {
    fn default() -> Self {
        Grid {
            style: GridStyle::Mizi,
            cell_mm: 15.0,
            line_color: "C8C8C8".to_string(),
            line_width: 0.5,
            guide_dashed: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FontCfg {
    /// 字体文件路径（.ttf/.otf/.ttc）。
    pub path: String,
    /// 字体集合中的 face 序号（.ttc 用）。
    pub index: u32,
    /// 字占格子的比例 0~1。
    pub char_scale: f32,
}

impl Default for FontCfg {
    fn default() -> Self {
        FontCfg {
            path: String::new(),
            index: 0,
            char_scale: 0.8,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Content {
    /// 要练习的文本，可含换行。
    pub text: String,
    /// 每个字连续写几格。
    pub repeat: u32,
    /// 每字后留几个空白格用于临写。
    pub blanks: u32,
    /// 线本样式下，每行范字后空几行用于仿写。
    pub blank_lines: u32,
    /// 练习模式。
    pub mode: Mode,
    /// 描红颜色，十六进制 RRGGBB。
    pub trace_color: String,
    /// 实心字颜色，十六进制 RRGGBB。
    pub solid_color: String,
    /// 是否跳过空白与常见标点。
    pub skip_punctuation: bool,
    /// 字体缺字时的处理方式。
    pub on_missing: OnMissing,
}

impl Default for Content {
    fn default() -> Self {
        Content {
            text: String::new(),
            repeat: 3,
            blanks: 0,
            blank_lines: 1,
            mode: Mode::Fanhong,
            trace_color: "B4B4B4".to_string(),
            solid_color: "1A1A1A".to_string(),
            skip_punctuation: true,
            on_missing: OnMissing::Warn,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub output: Output,
    pub page: Page,
    pub grid: Grid,
    pub font: FontCfg,
    pub content: Content,
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        if self.font.path.trim().is_empty() {
            bail!("配置缺少 font.path，请指定一个 .ttf/.otf/.ttc 字体文件");
        }
        if self.content.text.trim().is_empty() {
            bail!("配置缺少 content.text，没有要练习的文字");
        }
        if !(0.1..=1.0).contains(&self.font.char_scale) {
            bail!("font.char_scale 应在 0.1~1.0 之间");
        }
        if self.grid.cell_mm < 5.0 {
            bail!("grid.cell_mm 太小（至少 5mm）");
        }
        Ok(())
    }
}
