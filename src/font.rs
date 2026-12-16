use anyhow::{Context, Result};
use std::path::Path;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// 1 毫米等于多少 PDF 点（pt）。
pub const MM_TO_PT: f32 = 2.834_646;

/// 读取字体文件字节。
pub fn load_font_bytes(path: &str) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("读取字体失败: {path}"))
}

/// 解析 ttf/otf/ttc 字体。
pub fn parse_face(bytes: &[u8], index: u32) -> Result<Face<'_>> {
    Face::parse(bytes, index).with_context(|| format!("解析字体失败（face index {index}）"))
}

/// 字形在字体坐标系下的包围盒（单位：字体单位）。
pub struct BBox {
    pub x_min: f32,
    pub y_min: f32,
    pub x_max: f32,
    pub y_max: f32,
}

struct BBoxBuilder {
    x_min: f32,
    y_min: f32,
    x_max: f32,
    y_max: f32,
    started: bool,
}

impl BBoxBuilder {
    fn new() -> Self {
        BBoxBuilder {
            x_min: f32::MAX,
            y_min: f32::MAX,
            x_max: f32::MIN,
            y_max: f32::MIN,
            started: false,
        }
    }

    fn add(&mut self, x: f32, y: f32) {
        self.started = true;
        self.x_min = self.x_min.min(x);
        self.y_min = self.y_min.min(y);
        self.x_max = self.x_max.max(x);
        self.y_max = self.y_max.max(y);
    }
}

impl OutlineBuilder for BBoxBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.add(x1, y1);
        self.add(x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.add(x1, y1);
        self.add(x2, y2);
        self.add(x, y);
    }
    fn close(&mut self) {}
}

/// 计算字形包围盒；无轮廓时返回 None。
pub fn glyph_bbox(face: &Face, gid: GlyphId) -> Option<BBox> {
    let mut b = BBoxBuilder::new();
    face.outline_glyph(gid, &mut b)?;
    if !b.started {
        return None;
    }
    Some(BBox {
        x_min: b.x_min,
        y_min: b.y_min,
        x_max: b.x_max,
        y_max: b.y_max,
    })
}

/// 一段文字在给定字号（pt）下的总宽度，单位毫米。
pub fn text_width_mm(face: &Face, text: &str, size_pt: f32) -> f32 {
    let upem = face.units_per_em() as f32;
    let size_mm = size_pt / MM_TO_PT;
    let scale = size_mm / upem;
    let mut width = 0.0;
    for ch in text.chars() {
        if let Some(gid) = face.glyph_index(ch) {
            width += face.glyph_hor_advance(gid).unwrap_or(0) as f32 * scale;
        }
    }
    width
}

/// 把 "RRGGBB" 解析为 8 位分量（GUI 颜色选择器用）。
pub fn hex_to_rgb8(hex: &str) -> Result<(u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        anyhow::bail!("颜色格式应为 6 位十六进制，如 C8C8C8，实际: {hex}");
    }
    let r = u8::from_str_radix(&h[0..2], 16)?;
    let g = u8::from_str_radix(&h[2..4], 16)?;
    let b = u8::from_str_radix(&h[4..6], 16)?;
    Ok((r, g, b))
}

/// 把 8 位分量写回 "RRGGBB"（大写，与示例配置一致）。
pub fn rgb8_to_hex(rgb: (u8, u8, u8)) -> String {
    format!("{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

/// 把 "RRGGBB" 解析为 (r,g,b) 0.0~1.0。
pub fn parse_hex_color(hex: &str) -> Result<(f32, f32, f32)> {
    let (r, g, b) = hex_to_rgb8(hex)?;
    Ok((r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0))
}

/// 校验字体文件是否存在。
pub fn ensure_exists(path: &str) -> Result<()> {
    if !Path::new(path).exists() {
        anyhow::bail!("字体文件不存在: {path}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_roundtrip_is_stable_and_uppercase() {
        let rgb = hex_to_rgb8("b4b4b4").unwrap();
        assert_eq!(rgb, (0xB4, 0xB4, 0xB4));
        assert_eq!(rgb8_to_hex(rgb), "B4B4B4");
    }

    #[test]
    fn hex_accepts_hash_prefix_and_whitespace() {
        assert_eq!(hex_to_rgb8("  #C8C8C8 ").unwrap(), (200, 200, 200));
    }

    #[test]
    fn hex_rejects_wrong_length_and_bad_digits() {
        let err = hex_to_rgb8("C8C8").unwrap_err().to_string();
        assert!(err.contains("6 位十六进制"), "实际错误: {err}");
        assert!(hex_to_rgb8("ZZZZZZ").is_err());
    }

    #[test]
    fn parse_hex_color_scales_to_unit_range() {
        let (r, g, b) = parse_hex_color("FFFFFF").unwrap();
        assert_eq!((r, g, b), (1.0, 1.0, 1.0));
        let (r, _, _) = parse_hex_color("000000").unwrap();
        assert_eq!(r, 0.0);
    }

    fn require_system_font() -> Option<std::path::PathBuf> {
        let Some(p) = crate::test_support::system_font() else {
            eprintln!("跳过：系统未找到可用字体");
            return None;
        };
        Some(p)
    }

    #[test]
    fn load_font_bytes_reads_file_and_reports_missing() {
        let Some(path) = require_system_font() else {
            return;
        };
        let bytes = load_font_bytes(path.to_str().unwrap()).unwrap();
        assert!(bytes.len() > 12);

        let missing = crate::test_support::temp_path("no-such-font", "ttf");
        let err = load_font_bytes(missing.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(err.contains("读取字体失败"), "{err}");
    }

    #[test]
    fn parse_face_handles_valid_and_invalid_input() {
        let Some(path) = require_system_font() else {
            return;
        };
        let bytes = std::fs::read(&path).unwrap();
        let face = parse_face(&bytes, 0).unwrap();
        assert!(face.units_per_em() > 0);

        assert!(parse_face(b"not a font", 0).is_err());
        assert!(parse_face(&bytes, 9999).is_err());
    }

    #[test]
    fn ensure_exists_checks_file_presence() {
        let Some(path) = require_system_font() else {
            return;
        };
        assert!(ensure_exists(path.to_str().unwrap()).is_ok());
        let missing = crate::test_support::temp_path("no-such-font", "ttf");
        let err = ensure_exists(missing.to_str().unwrap())
            .unwrap_err()
            .to_string();
        assert!(err.contains("字体文件不存在"), "{err}");
    }

    #[test]
    fn glyph_bbox_returns_none_for_empty_outline() {
        let Some(path) = require_system_font() else {
            return;
        };
        let bytes = std::fs::read(&path).unwrap();
        let face = parse_face(&bytes, 0).unwrap();

        // 找到有轮廓的字形，再验证空白字符没有轮廓。
        let has_bbox = "A床永静"
            .chars()
            .filter_map(|ch| face.glyph_index(ch))
            .any(|gid| glyph_bbox(&face, gid).is_some());
        assert!(has_bbox, "测试字体应至少包含一个带轮廓的字形");

        if let Some(space) = face.glyph_index(' ') {
            assert!(glyph_bbox(&face, space).is_none());
        }
    }

    #[test]
    fn text_width_accumulates_advances_and_ignores_missing_glyphs() {
        let Some(path) = require_system_font() else {
            return;
        };
        let bytes = std::fs::read(&path).unwrap();
        let face = parse_face(&bytes, 0).unwrap();

        assert_eq!(text_width_mm(&face, "", 16.0), 0.0);
        let a = text_width_mm(&face, "A", 16.0);
        assert!(a > 0.0);
        assert!(text_width_mm(&face, "AA", 16.0) > a);

        // 私有区字符通常不在字体中；找不到时测试退化为验证已有字符宽度不变。
        let missing_char = (0xE000u32..0xF8FF)
            .filter_map(char::from_u32)
            .find(|&ch| face.glyph_index(ch).is_none_or(|g| g.0 == 0));
        if let Some(ch) = missing_char {
            let text = format!("A{ch}");
            assert_eq!(text_width_mm(&face, &text, 16.0), a);
        }
    }
}
