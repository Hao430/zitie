//! 共享样式常量。
//!
//! PDF 与实时预览共用这一份定义，避免"预览像、导出不像"。
//! 这里只放数值与颜色，不放任何绘制逻辑。

/// 有标题时，页面顶部为标题预留的高度（毫米）。
pub const TITLE_HEIGHT_MM: f32 = 12.0;

/// 标题字号（pt）。
pub const TITLE_FONT_SIZE_PT: f32 = 16.0;

/// 标题基线相对页顶边距的偏移（毫米）。
pub const TITLE_BASELINE_OFFSET_MM: f32 = 8.0;

/// 页码字号（pt）。
pub const PAGE_NO_FONT_SIZE_PT: f32 = 9.0;

/// 页码基线 = 页边距 × 该比例。
pub const PAGE_NO_BASELINE_RATIO: f32 = 0.5;

/// 页码颜色（0.0~1.0 灰）。
pub const PAGE_NO_COLOR: (f32, f32, f32) = (0.5, 0.5, 0.5);

/// 辅助线（中线/对角线）虚线模式：dash 相位 + 实/空长度（pt）。
pub const GUIDE_DASH: (f32, [f32; 2]) = (0.0, [2.0, 2.0]);

/// 缺字标记的虚线模式（预览专用，单位 pt）。
pub const MISSING_DASH: (f32, [f32; 2]) = (0.0, [3.0, 3.0]);

/// 缺字标记颜色（朱红，预览专用）。
pub const MISSING_COLOR: (u8, u8, u8) = (192, 57, 43);

/// 96dpi 下的屏幕换算：1 毫米 = 多少点（px @ 96dpi）。
pub const PX_PER_MM_96DPI: f32 = 3.779_527_6;

/// 预览画布背景（浅灰）。
pub const CANVAS_BG: (u8, u8, u8) = (233, 231, 225);

/// 纸张颜色（宣纸暖白）。
pub const PAPER_BG: (u8, u8, u8) = (255, 253, 247);

/// 侧栏背景（暖白偏灰）。
pub const SIDEBAR_BG: (u8, u8, u8) = (248, 246, 240);

/// 顶栏/底栏背景。
pub const TOOLBAR_BG: (u8, u8, u8) = (255, 254, 250);

/// 卡片/控件背景。
pub const CARD_BG: (u8, u8, u8) = (255, 255, 252);

/// 分隔线/边框。
pub const BORDER: (u8, u8, u8) = (232, 226, 214);

/// 悬停背景。
pub const HOVER_BG: (u8, u8, u8) = (242, 238, 230);

/// 选中/按下背景。
pub const ACTIVE_BG: (u8, u8, u8) = (233, 228, 218);

/// 成功/正常状态色。
pub const SUCCESS: (u8, u8, u8) = (46, 125, 50);

/// 文字主色（墨色）。
pub const INK: (u8, u8, u8) = (26, 26, 26);

/// 次要文字色。
pub const INK_MUTED: (u8, u8, u8) = (107, 107, 107);

/// 强调色（朱红）。
pub const ACCENT: (u8, u8, u8) = (192, 57, 43);
