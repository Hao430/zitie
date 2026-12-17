//! 图标与桌面资源一致性：PNG 尺寸、RGBA 窗口图标长度与关键文件存在。

use std::path::Path;

const SIZES: [u32; 6] = [16, 32, 48, 64, 128, 256];

fn png_dimensions(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.len() > 24, "PNG 文件过短");
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "PNG 签名不正确");
    let w = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    (w, h)
}

#[test]
fn generated_png_icons_have_expected_sizes() {
    for size in SIZES {
        let path = format!("assets/icons/hicolor/{size}x{size}/apps/zitie.png");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("读取 {path} 失败: {e}"));
        let (w, h) = png_dimensions(&bytes);
        assert_eq!((w, h), (size, size), "{path} 尺寸不符");
    }
}

#[test]
fn window_icon_raw_rgba_matches_128() {
    let raw = std::fs::read("assets/icons/zitie-128.rgba").unwrap();
    assert_eq!(raw.len(), 128 * 128 * 4);
    assert!(
        raw.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
        "图标不应全透明"
    );
    assert!(
        raw.as_chunks::<4>().0.iter().any(|px| px[3] == 255),
        "图标应有不透明像素"
    );
}

#[test]
fn windows_ico_contains_all_sizes() {
    let bytes = std::fs::read("assets/icons/zitie.ico").unwrap();
    assert!(bytes.len() > 6);
    assert_eq!(u16::from_le_bytes([bytes[0], bytes[1]]), 0, "ICO reserved");
    assert_eq!(u16::from_le_bytes([bytes[2], bytes[3]]), 1, "ICO type");
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    assert_eq!(count, SIZES.len());

    let mut dims = Vec::new();
    for i in 0..count {
        let base = 6 + i * 16;
        let w = bytes[base] as u32;
        let h = bytes[base + 1] as u32;
        let w = if w == 0 { 256 } else { w };
        let h = if h == 0 { 256 } else { h };
        dims.push((w, h));

        let size = u32::from_le_bytes(bytes[base + 8..base + 12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(bytes[base + 12..base + 16].try_into().unwrap()) as usize;
        assert!(offset + size <= bytes.len(), "ICO 条目越界");
        assert_eq!(&bytes[offset..offset + 8], b"\x89PNG\r\n\x1a\n");
        let (pw, ph) = png_dimensions(&bytes[offset..offset + size]);
        assert_eq!((pw, ph), (w, h));
    }
    assert_eq!(dims, SIZES.iter().map(|&s| (s, s)).collect::<Vec<_>>());
}

#[test]
fn icon_svg_and_desktop_entry_exist() {
    let svg = std::fs::read_to_string("assets/icons/zitie.svg").unwrap();
    assert!(svg.contains("<svg"));
    assert!(svg.contains("</svg>"));

    let desktop = std::fs::read_to_string("packaging/linux/zitie.desktop").unwrap();
    assert!(desktop.contains("[Desktop Entry]"));
    assert!(desktop.contains("Exec=zitie"));
    assert!(desktop.contains("Icon=zitie"));
    assert!(desktop.contains("Terminal=false"));
    assert!(Path::new("scripts/install-linux.sh").exists());
    assert!(Path::new("scripts/gen-icons.sh").exists());
}
