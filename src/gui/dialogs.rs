//! 文件对话框抽象：真实实现走 `rfd`，测试注入假实现。
//!
//! 这样 `Action` 处理逻辑（选择字体/配置、导出）可以在无窗口、无桌面环境下测试。

use std::path::PathBuf;

pub(super) trait FileDialogs {
    fn pick_font(&self) -> Option<PathBuf>;
    fn pick_ui_font(&self) -> Option<PathBuf>;
    fn pick_config(&self) -> Option<PathBuf>;
    fn save_config(&self) -> Option<PathBuf>;
    fn save_pdf(&self) -> Option<PathBuf>;
}

pub(super) struct RfdDialogs;

impl FileDialogs for RfdDialogs {
    fn pick_font(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("字体文件", &["ttf", "otf", "ttc"])
            .add_filter("全部文件", &["*"])
            .pick_file()
    }

    fn pick_ui_font(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("字体文件", &["ttf", "otf", "ttc"])
            .pick_file()
    }

    fn pick_config(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .add_filter("TOML 配置", &["toml"])
            .pick_file()
    }

    fn save_config(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_file_name("字帖配置.toml")
            .add_filter("TOML 配置", &["toml"])
            .save_file()
    }

    fn save_pdf(&self) -> Option<PathBuf> {
        rfd::FileDialog::new()
            .set_file_name("字帖.pdf")
            .add_filter("PDF", &["pdf"])
            .save_file()
    }
}
