//! egui 字体管理：界面中文字体 + 用户字帖字体。
//!
//! 说明：egui 的 `FontData` 只能注册单字体字节，`.ttc` 的 face 序号无法透传，
//! 因此 `font.index > 0` 或注册失败时回退到系统 CJK 字体，并给出提示。

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

/// 用户字帖字体的 egui family 名称。
const USER_FAMILY: &str = "zitie-user";

/// 系统 CJK 字体在 egui 中的键名。
const UI_CJK: &str = "zitie-cjk";

/// 常见中文字体族名，按优先级排列。
const PREFERRED_FAMILIES: &[&str] = &[
    "Noto Sans CJK SC",
    "Noto Serif CJK SC",
    "Source Han Sans SC",
    "WenQuanYi Zen Hei",
    "WenQuanYi Micro Hei",
    "Microsoft YaHei",
    "SimSun",
    "PingFang SC",
    "Droid Sans Fallback",
];

/// 从系统字体库挑出的中文字体：界面嵌入用字节 + 可写入配置的文件定位。
pub(super) struct SystemCjkFont {
    family: String,
    data: Vec<u8>,
    /// (字体文件路径, face 序号)；字体以二进制形式加载时为 None。
    file: Option<(String, u32)>,
}

/// 管理 egui 侧的字体注册状态。
pub struct FontManager {
    defs: FontDefinitions,
    /// 已注册到 egui 的用户字体 (path, index)。
    registered: Option<(String, u32)>,
    /// 当前用户字体是否真的可用于预览。
    user_usable: bool,
    /// 面向用户的提示（缺字体、回退等）。
    pub notice: Option<String>,
    /// 启动时探测到的系统字体文件（供首次启动自动填入配置）。
    system_file: Option<(String, u32)>,
}

impl FontManager {
    /// 注册界面字体：系统 CJK 作为兜底。
    pub fn new(ctx: &egui::Context) -> Self {
        let mut defs = FontDefinitions::default();

        let (notice, system_file) = match system_cjk_font() {
            Some(font) => {
                defs.font_data
                    .insert(UI_CJK.to_owned(), Arc::new(FontData::from_owned(font.data)));
                // 追加到末尾：西文仍用默认字体，中文回退到 CJK
                for family_id in [FontFamily::Proportional, FontFamily::Monospace] {
                    defs.families
                        .entry(family_id)
                        .or_default()
                        .push(UI_CJK.to_owned());
                }
                let notice = Some(format!("界面字体：{}", font.family));
                (notice, font.file)
            }
            None => (
                Some("未找到系统中文字体，界面可能显示方框，请手动选择字体".to_string()),
                None,
            ),
        };

        ctx.set_fonts(defs.clone());
        Self {
            defs,
            registered: None,
            user_usable: false,
            notice,
            system_file,
        }
    }

    /// 启动时探测到的系统字体 (路径, face 序号)，用于首次启动自动填入配置。
    pub fn system_font_file(&self) -> Option<(String, u32)> {
        self.system_file.clone()
    }

    /// 用户字帖字体变化时重新注册（仅在 path/index 改变时真正重建 atlas）。
    pub fn sync_user_font(&mut self, ctx: &egui::Context, path: &str, index: u32) {
        let key = (path.trim().to_string(), index);
        if path.trim().is_empty() {
            if self.registered.is_some() {
                self.unregister_user(ctx);
            }
            self.notice = Some("尚未选择字体文件".to_string());
            return;
        }
        if self.registered.as_ref() == Some(&key) {
            return;
        }

        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                self.unregister_user(ctx);
                self.notice = Some(format!("读取字体失败：{e}"));
                return;
            }
        };

        // .ttc 多 face 场景 egui 无法按 index 取 face，只好回退系统字体
        if index > 0 {
            self.unregister_user(ctx);
            self.notice = Some(format!(
                "预览字体非最终字体（不支持 ttc face {index}），请以导出的 PDF 为准"
            ));
            return;
        }

        let mut defs = self.defs.clone();
        defs.font_data.insert(
            USER_FAMILY.to_owned(),
            Arc::new(FontData::from_owned(bytes)),
        );
        // 用户字体作为预览 family 的唯一成员：汉字优先用它
        defs.families.insert(
            FontFamily::Name(USER_FAMILY.into()),
            vec![USER_FAMILY.to_owned(), UI_CJK.to_owned()],
        );
        ctx.set_fonts(defs.clone());
        self.defs = defs;
        self.registered = Some(key);
        self.user_usable = true;
        self.notice = None;
    }

    fn unregister_user(&mut self, ctx: &egui::Context) {
        if self.registered.is_none() && !self.user_usable {
            return;
        }
        let mut defs = self.defs.clone();
        defs.font_data.remove(USER_FAMILY);
        self.defs = defs;
        ctx.set_fonts(self.defs.clone());
        self.registered = None;
        self.user_usable = false;
    }

    /// 手动指定界面字体（系统探测不到 CJK 字体时的兜底）。
    pub fn set_ui_font(&mut self, ctx: &egui::Context, path: &str) {
        match std::fs::read(path) {
            Ok(bytes) => {
                let mut defs = self.defs.clone();
                defs.font_data
                    .insert(UI_CJK.to_owned(), Arc::new(FontData::from_owned(bytes)));
                for family_id in [FontFamily::Proportional, FontFamily::Monospace] {
                    let list = defs.families.entry(family_id).or_default();
                    if !list.iter().any(|name| name == UI_CJK) {
                        list.push(UI_CJK.to_owned());
                    }
                }
                ctx.set_fonts(defs.clone());
                self.defs = defs;
                self.notice = Some(format!("界面字体已切换：{path}"));
            }
            Err(e) => self.notice = Some(format!("读取界面字体失败：{e}")),
        }
    }

    /// 预览汉字使用的字体族。
    pub fn preview_family(&self) -> FontFamily {
        if self.user_usable {
            FontFamily::Name(USER_FAMILY.into())
        } else {
            FontFamily::Proportional
        }
    }
}

/// 从系统字体库挑一款覆盖中文的字体。
fn system_cjk_font() -> Option<SystemCjkFont> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();

    let id = pick_face_id(&db)?;
    let info = db.face(id)?;
    let family = info.families.first().map(|(n, _)| n.clone());
    let file = match &info.source {
        fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) => {
            Some((path.to_string_lossy().to_string(), info.index))
        }
        _ => None,
    };
    let mut data = None;
    db.with_face_data(id, |bytes, _index| {
        data = Some(bytes.to_vec());
    });
    data.map(|data| SystemCjkFont {
        family: family.unwrap_or_else(|| "系统字体".to_string()),
        data,
        file,
    })
}

/// 按优先级挑一款中文字体：先匹配常见族名，再按关键字兜底。
fn pick_face_id(db: &fontdb::Database) -> Option<fontdb::ID> {
    let preferred = db.faces().find(|f| {
        f.families.iter().any(|(name, _)| {
            PREFERRED_FAMILIES
                .iter()
                .any(|want| name.eq_ignore_ascii_case(want))
        })
    });
    preferred.map(|f| f.id).or_else(|| {
        db.faces()
            .find(|f| f.families.iter().any(|(name, _)| is_cjk_name(name)))
            .map(|f| f.id)
    })
}

fn is_cjk_name(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("cjk")
        || n.contains("hei")
        || n.contains("song")
        || n.contains("kai")
        || n.contains("simsun")
        || name.contains('黑')
        || name.contains('宋')
        || name.contains('楷')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_name_keywords_are_recognized() {
        assert!(is_cjk_name("Noto Sans CJK SC"));
        assert!(is_cjk_name("WenQuanYi Zen Hei"));
        assert!(is_cjk_name("SimSun"));
        assert!(is_cjk_name("KaiTi"));
        assert!(is_cjk_name("文泉驿正黑"));
        assert!(is_cjk_name("宋体"));
        assert!(is_cjk_name("楷体"));
        assert!(!is_cjk_name("DejaVu Sans"));
        assert!(!is_cjk_name("Liberation Serif"));
    }

    #[test]
    fn pick_face_id_handles_empty_and_system_database() {
        let empty = fontdb::Database::new();
        assert!(pick_face_id(&empty).is_none());

        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        if db.faces().next().is_some() {
            // 本机通常能匹配到 WQY/Noto 等中文字体
            let _ = pick_face_id(&db);
        }

        // 用确定的系统字体构造只含单款字体的数据库
        if let Some(path) = crate::test_support::system_font() {
            let bytes = std::fs::read(path).unwrap();
            let mut one = fontdb::Database::new();
            one.load_font_data(bytes);
            // 只要数据库非空，选择函数必须能返回一个有效 ID
            if one.faces().next().is_some() {
                assert!(pick_face_id(&one).is_some());
            }
        }
    }

    #[test]
    fn system_cjk_font_returns_loadable_data_or_none() {
        match system_cjk_font() {
            Some(font) => {
                assert!(!font.family.is_empty());
                assert!(font.data.len() > 12);
                if let Some((path, index)) = font.file {
                    assert!(std::path::Path::new(&path).exists(), "{path}");
                    assert!(std::fs::metadata(&path).unwrap().len() > 0);
                    let _ = index;
                }
            }
            None => eprintln!("跳过：系统未找到中文字体"),
        }
    }

    #[test]
    fn font_manager_exposes_system_font_file() {
        let ctx = egui::Context::default();
        let fm = FontManager::new(&ctx);
        match fm.system_font_file() {
            Some((path, _index)) => {
                assert!(std::path::Path::new(&path).exists(), "{path}");
            }
            None => {
                // 有些环境字体只以内存数据形式存在或没有系统字体
                assert!(fm.notice.is_some());
            }
        }
    }

    #[test]
    fn font_manager_registers_user_font_and_handles_fallbacks() {
        let ctx = egui::Context::default();
        let mut fm = FontManager::new(&ctx);
        assert_eq!(fm.preview_family(), FontFamily::Proportional);

        // 未选择字体
        fm.sync_user_font(&ctx, "  ", 0);
        assert_eq!(fm.notice.as_deref(), Some("尚未选择字体文件"));
        assert!(!fm.user_usable);

        let Some(path) = crate::test_support::system_font() else {
            eprintln!("跳过：系统未找到可用字体");
            return;
        };
        let path = path.to_string_lossy().to_string();

        // 正常注册
        fm.sync_user_font(&ctx, &path, 0);
        assert!(fm.user_usable);
        assert!(fm.registered.is_some());
        assert!(fm.notice.is_none());
        let user_family = FontFamily::Name(USER_FAMILY.into());
        assert_eq!(fm.preview_family(), user_family);

        // 相同 key 不重复注册（early return）
        let before = fm.registered.clone();
        fm.sync_user_font(&ctx, &path, 0);
        assert_eq!(fm.registered, before);

        // 取消：传入空路径走 unregister
        fm.sync_user_font(&ctx, "", 0);
        assert!(!fm.user_usable);
        assert_eq!(fm.preview_family(), FontFamily::Proportional);

        // 再次注册后切到 ttc face>0：应注销并提示回退
        fm.sync_user_font(&ctx, &path, 0);
        fm.sync_user_font(&ctx, &path, 1);
        assert!(!fm.user_usable);
        assert!(fm
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("非最终字体")));
        assert_eq!(fm.preview_family(), FontFamily::Proportional);

        // 读取失败
        let missing = crate::test_support::temp_path("no-ui-font", "ttf")
            .to_string_lossy()
            .to_string();
        fm.sync_user_font(&ctx, &missing, 0);
        assert!(!fm.user_usable);
        assert!(fm
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("读取字体失败")));

        // 手动指定界面字体
        fm.set_ui_font(&ctx, &path);
        assert!(fm
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("界面字体已切换")));
        fm.set_ui_font(&ctx, &missing);
        assert!(fm
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("读取界面字体失败")));
    }
}
