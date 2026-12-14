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

/// 管理 egui 侧的字体注册状态。
pub struct FontManager {
    defs: FontDefinitions,
    /// 已注册到 egui 的用户字体 (path, index)。
    registered: Option<(String, u32)>,
    /// 当前用户字体是否真的可用于预览。
    user_usable: bool,
    /// 面向用户的提示（缺字体、回退等）。
    pub notice: Option<String>,
}

impl FontManager {
    /// 注册界面字体：系统 CJK 作为兜底。
    pub fn new(ctx: &egui::Context) -> Self {
        let mut defs = FontDefinitions::default();

        let notice = match system_cjk_font() {
            Some((family, data)) => {
                defs.font_data
                    .insert(UI_CJK.to_owned(), Arc::new(FontData::from_owned(data)));
                // 追加到末尾：西文仍用默认字体，中文回退到 CJK
                for family_id in [FontFamily::Proportional, FontFamily::Monospace] {
                    defs.families
                        .entry(family_id)
                        .or_default()
                        .push(UI_CJK.to_owned());
                }
                Some(format!("界面字体：{family}"))
            }
            None => Some("未找到系统中文字体，界面可能显示方框，请手动选择字体".to_string()),
        };

        ctx.set_fonts(defs.clone());
        Self {
            defs,
            registered: None,
            user_usable: false,
            notice,
        }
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
        defs.font_data
            .insert(USER_FAMILY.to_owned(), Arc::new(FontData::from_owned(bytes)));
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

/// 从系统字体库挑一款覆盖中文的字体，返回 (族名, 字体字节)。
fn system_cjk_font() -> Option<(String, Vec<u8>)> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();

    let pick = PREFERRED_FAMILIES
        .iter()
        .find_map(|want| {
            db.faces()
                .find(|f| {
                    f.families
                        .iter()
                        .any(|(name, _)| name.eq_ignore_ascii_case(want))
                })
                .map(|f| (f.id, f.families.first().map(|(n, _)| n.clone())))
        })
        .or_else(|| {
            db.faces()
                .find(|f| {
                    f.families.iter().any(|(name, _)| {
                        let n = name.to_lowercase();
                        n.contains("cjk")
                            || n.contains("hei")
                            || n.contains("song")
                            || n.contains("kai")
                            || n.contains("黑")
                            || n.contains("宋")
                            || n.contains("楷")
                    })
                })
                .map(|f| (f.id, f.families.first().map(|(n, _)| n.clone())))
        })?;

    let (id, family) = pick;
    let mut data = None;
    db.with_face_data(id, |bytes, _index| {
        data = Some(bytes.to_vec());
    });
    data.map(|d| (family.unwrap_or_else(|| "系统字体".to_string()), d))
}
