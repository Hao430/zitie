//! 集成测试共用辅助：查找系统字体与唯一临时路径。
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

pub fn system_font() -> Option<PathBuf> {
    let fonts = system_fonts();
    fonts
        .iter()
        .find(|p| font_covers(p, 'A'))
        .or_else(|| fonts.first())
        .cloned()
}

pub fn system_cjk_font() -> Option<PathBuf> {
    system_cjk_font_with("床前明月光")
}

pub fn system_cjk_font_with(text: &str) -> Option<PathBuf> {
    system_fonts()
        .into_iter()
        .find(|p| text.chars().all(|ch| font_covers(p, ch)))
}

pub fn temp_path(prefix: &str, ext: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("zitie-{prefix}-{}-{n}.{ext}", std::process::id()))
}

fn font_covers(path: &Path, ch: char) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let Ok(face) = ttf_parser::Face::parse(&bytes, 0) else {
        return false;
    };
    face.glyph_index(ch).is_some_and(|g| g.0 != 0)
}

fn system_fonts() -> Vec<PathBuf> {
    if let Some(p) = std::env::var_os("ZITIE_TEST_FONT") {
        let p = PathBuf::from(p);
        if is_font_file(&p) {
            return vec![p];
        }
    }
    let mut roots: Vec<PathBuf> = vec![
        PathBuf::from("/usr/share/fonts"),
        PathBuf::from("/usr/local/share/fonts"),
        PathBuf::from("/System/Library/Fonts"),
        PathBuf::from("/Library/Fonts"),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        roots.push(h.join(".fonts"));
        roots.push(h.join(".local/share/fonts"));
    }
    let windir = std::env::var_os("WINDIR")
        .or_else(|| std::env::var_os("SystemRoot"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    roots.push(windir.join("Fonts"));
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(
            PathBuf::from(local)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    let mut out = Vec::new();
    for root in roots {
        collect_fonts(&root, 0, &mut out);
    }
    out.sort_by_key(|p| {
        let name = p.to_string_lossy().to_lowercase();
        let rank = if [
            "wqy", "noto", "msyh", "simsun", "simhei", "simkai", "simfang", "msjh",
        ]
        .iter()
        .any(|k| name.contains(k))
        {
            0
        } else if name.contains("dejavu") || name.contains("liberation") {
            1
        } else {
            2
        };
        (rank, name)
    });
    out
}

fn is_font_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"))
}

fn collect_fonts(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 5 || out.len() >= 500 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_fonts(&path, depth + 1, out);
        } else if is_font_file(&path) {
            out.push(path);
        }
    }
}
