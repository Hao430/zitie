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
    assert!(raw.chunks_exact(4).any(|px| px[3] > 0), "图标不应全透明");
    assert!(
        raw.chunks_exact(4).any(|px| px[3] == 255),
        "图标应有不透明像素"
    );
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
