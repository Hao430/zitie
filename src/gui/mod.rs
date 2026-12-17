//! GUI 外壳：即时模式下「状态 + 意图」。
//!
//! 每帧只渲染与收集 `Action`，副作用（对话框、落盘、线程）在帧末由 `handle` 集中执行，
//! 这样新增功能只需扩 `Action`，不用在控件回调里塞 IO。

mod dialogs;
mod fonts;
mod form;
mod preview;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use egui::{Color32, RichText, Stroke};

use crate::config::{Config, OnMissing};
use crate::render;
use crate::style;

use dialogs::{FileDialogs, RfdDialogs};
use fonts::FontManager;
use preview::{FontProbe, PreviewCache, ZoomState};

/// 参数改动到预览刷新之间的防抖间隔。
const DEBOUNCE: Duration = Duration::from_millis(200);

/// 窗口图标：128×128 RGBA 原始像素（由 scripts/gen-icons.sh 生成）。
const ICON_RGBA: &[u8] = include_bytes!("../../assets/icons/zitie-128.rgba");
const ICON_SIZE: u32 = 128;

fn app_icon() -> egui::IconData {
    egui::IconData {
        rgba: ICON_RGBA.to_vec(),
        width: ICON_SIZE,
        height: ICON_SIZE,
    }
}

/// 打开窗口并进入事件循环。
pub fn run() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("字帖工坊")
            .with_app_id("zitie")
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "字帖工坊",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
    .map_err(|e| anyhow::anyhow!("启动窗口失败：{e}"))
}

/// 帧内收集的意图。所有副作用都由它触发。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Action {
    PickFont,
    PickUiFont,
    OpenConfig,
    OpenRecent(PathBuf),
    ClearRecent,
    SaveConfig,
    SaveConfigAs,
    Export,
}

/// 后台导出任务。
struct ExportJob {
    rx: Receiver<std::result::Result<ExportDone, String>>,
}

#[derive(Debug)]
struct ExportDone {
    summary: render::Summary,
    warnings: Vec<String>,
}

/// 应用状态。
struct App {
    cfg: Config,
    saved: Config,
    path: Option<PathBuf>,
    page: usize,
    zoom: ZoomState,
    show_missing: bool,
    /// 左侧参数面板当前分组。
    panel_tab: form::Tab,
    preview: PreviewCache,
    fonts: FontManager,
    probe: Option<FontProbe>,
    probe_epoch: u64,
    last_font_key: Option<(String, u32)>,
    pending_change_since: Option<Instant>,
    status: String,
    error: Option<String>,
    export: Option<ExportJob>,
    /// 关窗时若为脏数据，弹确认框。
    confirm_discard: bool,
    /// 最近打开/保存的配置（最多 5 条，持久化到数据目录）。
    recent: Vec<PathBuf>,
    /// 最近列表的持久化文件路径；测试可注入临时路径。
    recent_store: Option<PathBuf>,
    /// 文件对话框；测试注入假实现。
    dialogs: Box<dyn FileDialogs>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::from_context(&cc.egui_ctx, Box::new(RfdDialogs))
    }

    /// 用给定 egui 上下文与对话框实现构造应用（无窗口测试入口）。
    fn from_context(ctx: &egui::Context, dialogs: Box<dyn FileDialogs>) -> Self {
        style_up(ctx);
        let mut cfg = Config::default();
        let fonts = FontManager::new(ctx);
        // 首次启动自动填入探测到的系统字体（Windows 上通常是微软雅黑/宋体）。
        if cfg.font.path.trim().is_empty() {
            if let Some((path, index)) = fonts.system_font_file() {
                cfg.font.path = path;
                cfg.font.index = index;
            }
        }
        let recent_store = recent_file();
        let recent = recent_store
            .as_deref()
            .map(load_recent_from)
            .unwrap_or_default();
        Self {
            saved: cfg.clone(),
            cfg,
            path: None,
            page: 0,
            zoom: ZoomState::default(),
            show_missing: true,
            panel_tab: form::Tab::Content,
            preview: PreviewCache::default(),
            fonts,
            probe: None,
            probe_epoch: 0,
            last_font_key: None,
            pending_change_since: None,
            status: "选择一个字体文件，然后输入要练习的文字".to_string(),
            error: None,
            export: None,
            confirm_discard: false,
            recent,
            recent_store,
            dialogs,
        }
    }

    fn dirty(&self) -> bool {
        self.cfg != self.saved
    }

    fn missing(&self) -> &[char] {
        self.preview
            .data
            .as_ref()
            .map(|d| d.missing.as_slice())
            .unwrap_or(&[])
    }

    fn cell_count(&self) -> usize {
        self.preview
            .data
            .as_ref()
            .map(|d| d.rows.iter().map(|r| r.len()).sum())
            .unwrap_or(0)
    }

    fn pages(&self) -> usize {
        self.preview.data.as_ref().map(|d| d.pages()).unwrap_or(1)
    }

    /// 字体变化时重新加载探测与 egui 字体注册。
    fn sync_font(&mut self, ctx: &egui::Context) {
        let key = (self.cfg.font.path.clone(), self.cfg.font.index);
        if self.last_font_key.as_ref() == Some(&key) {
            return;
        }
        self.last_font_key = Some(key);
        self.fonts
            .sync_user_font(ctx, &self.cfg.font.path, self.cfg.font.index);
        match FontProbe::load(&self.cfg.font.path, self.cfg.font.index) {
            Ok(probe) => {
                self.probe = Some(probe);
                if !self.cfg.font.path.trim().is_empty() {
                    let name = std::path::Path::new(&self.cfg.font.path)
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| self.cfg.font.path.clone());
                    self.status = format!("字体已加载：{name}");
                }
                if let Some(notice) = self.fonts.notice.clone() {
                    if notice.contains("非最终字体") {
                        self.status = notice;
                    }
                }
            }
            Err(e) => {
                self.probe = None;
                if !self.cfg.font.path.trim().is_empty() {
                    self.status = e;
                }
            }
        }
        self.probe_epoch += 1;
    }

    /// 防抖刷新预览。
    fn tick_preview(&mut self, ctx: &egui::Context, now: Instant) {
        if !self.preview.needs_rebuild(&self.cfg, self.probe_epoch) {
            self.pending_change_since = None;
            return;
        }
        let since = *self.pending_change_since.get_or_insert(now);
        let elapsed = now.saturating_duration_since(since);
        if self.preview.data.is_none() || elapsed >= DEBOUNCE {
            self.preview
                .refresh(&self.cfg, self.probe.as_ref(), self.probe_epoch);
            self.pending_change_since = None;
        } else {
            ctx.request_repaint_after(DEBOUNCE - elapsed);
        }
    }

    /// 帧末统一执行副作用。
    fn handle(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::PickFont => {
                if let Some(path) = self.dialogs.pick_font() {
                    self.cfg.font.path = path.to_string_lossy().to_string();
                    if !self.cfg.font.path.to_lowercase().ends_with(".ttc") {
                        self.cfg.font.index = 0;
                    }
                }
            }
            Action::PickUiFont => {
                if let Some(path) = self.dialogs.pick_ui_font() {
                    self.fonts.set_ui_font(ctx, &path.to_string_lossy());
                    if let Some(notice) = self.fonts.notice.clone() {
                        self.status = notice;
                    }
                }
            }
            Action::OpenConfig => {
                if let Some(path) = self.dialogs.pick_config() {
                    self.open_config(path);
                }
            }
            Action::OpenRecent(path) => self.open_config(path),
            Action::ClearRecent => {
                self.recent.clear();
                self.save_recent();
                self.status = "已清空最近列表".to_string();
            }
            Action::SaveConfig => match self.path.clone() {
                Some(path) => self.save_to(&path),
                None => {
                    if let Some(path) = self.dialogs.save_config() {
                        self.save_to(&path);
                    }
                }
            },
            Action::SaveConfigAs => {
                if let Some(path) = self.dialogs.save_config() {
                    self.save_to(&path);
                }
            }
            Action::Export => self.start_export(ctx),
        }
    }

    fn open_config(&mut self, path: PathBuf) {
        match load_config(&path) {
            Ok(cfg) => {
                self.cfg = cfg;
                self.saved = self.cfg.clone();
                self.path = Some(path.clone());
                self.page = 0;
                self.last_font_key = None;
                self.error = None;
                self.status = "已打开配置".to_string();
                self.remember(&path);
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    /// 记录最近使用的配置（去重、最多 5 条）。
    fn remember(&mut self, path: &std::path::Path) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(5);
        self.save_recent();
    }

    fn save_recent(&self) {
        if let Some(store) = &self.recent_store {
            save_recent_to(store, &self.recent);
        }
    }

    fn save_to(&mut self, path: &std::path::Path) {
        let text = match toml::to_string_pretty(&self.cfg) {
            Ok(t) => t,
            Err(e) => {
                self.error = Some(format!("序列化配置失败：{e}"));
                return;
            }
        };
        match std::fs::write(path, text) {
            Ok(()) => {
                self.saved = self.cfg.clone();
                self.path = Some(path.to_path_buf());
                self.status = format!("已保存配置：{}", path.display());
                self.error = None;
                self.remember(path);
            }
            Err(e) => self.error = Some(format!("写出配置失败：{e}")),
        }
    }

    fn start_export(&mut self, ctx: &egui::Context) {
        if self.cfg.content.on_missing == OnMissing::Error && !self.missing().is_empty() {
            self.error = Some(render::missing_notice(self.missing()));
            return;
        }
        let Some(path) = self.dialogs.save_pdf() else {
            return;
        };

        let cfg = self.cfg.clone();
        let (tx, rx) = channel();
        let status_path = path.clone();
        std::thread::spawn(move || {
            let result = export_pdf(&cfg, &path);
            let _ = tx.send(result);
        });
        self.export = Some(ExportJob { rx });
        self.status = format!("正在导出：{}", status_path.display());
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    fn poll_export(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.export else { return };
        match job.rx.try_recv() {
            Ok(Ok(done)) => {
                self.status = format!(
                    "已导出 {} 页 / {} 格",
                    done.summary.pages, done.summary.cells
                );
                self.error = None;
                if !done.warnings.is_empty() {
                    self.status = format!("{} · {} 条告警", self.status, done.warnings.len());
                }
                self.export = None;
            }
            Ok(Err(e)) => {
                self.error = Some(e);
                self.export = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.error = Some("导出线程意外退出".to_string());
                self.export = None;
            }
        }
    }

    fn show_error_window(&mut self, ctx: &egui::Context) {
        let Some(msg) = self.error.clone() else {
            return;
        };
        let mut open = true;
        egui::Window::new(RichText::new("提示").strong())
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(RichText::new(&msg).size(12.5));
                ui.add_space(6.0);
                if ui.button("知道了").clicked() {
                    self.error = None;
                }
            });
        if !open {
            self.error = None;
        }
    }

    fn show_discard_dialog(&mut self, ctx: &egui::Context) {
        let mut open = true;
        let mut saved_and_close = false;
        let mut force_close = false;
        let mut cancel = false;

        egui::Window::new("有未保存的修改")
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("当前参数尚未保存到配置文件。");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("保存并退出").clicked() {
                        saved_and_close = true;
                    }
                    if ui.button("直接退出").clicked() {
                        force_close = true;
                    }
                    if ui.button("取消").clicked() {
                        cancel = true;
                    }
                });
            });

        if saved_and_close {
            let target = self.path.clone().or_else(|| self.dialogs.save_config());
            if let Some(p) = target {
                self.save_to(&p);
                if !self.dirty() {
                    self.confirm_discard = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        if force_close {
            self.saved = self.cfg.clone();
            self.confirm_discard = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if cancel || !open {
            self.confirm_discard = false;
        }
    }
}

/// 生成 PDF 并写到指定路径（后台导出线程与测试共用）。
fn export_pdf(cfg: &Config, path: &Path) -> std::result::Result<ExportDone, String> {
    let mut cfg = cfg.clone();
    cfg.output.file = path.to_string_lossy().to_string();
    let out = render::build_pdf(&cfg).map_err(|e| format!("{e:#}"))?;
    std::fs::write(&cfg.output.file, &out.bytes)
        .with_context(|| format!("写出 PDF 失败: {}", cfg.output.file))
        .map_err(|e| format!("{e:#}"))?;
    Ok(ExportDone {
        summary: out.summary,
        warnings: out
            .warnings
            .iter()
            .map(|w| format!("{w:?}"))
            .collect::<Vec<_>>(),
    })
}

impl App {
    /// 渲染一帧界面主体。抽为固有方法，便于测试用无头 egui pass 调用。
    fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let now = Instant::now();
        self.sync_font(&ctx);
        self.tick_preview(&ctx, now);
        self.poll_export(&ctx);

        let mut actions: Vec<Action> = Vec::new();

        let dirty = self.dirty();
        let exporting = self.export.is_some();
        let missing_count = self.missing().len();
        let export_blocked = self.cfg.content.on_missing == OnMissing::Error && missing_count > 0;
        let recent = self.recent.clone();

        egui::Panel::top("toolbar")
            .exact_size(56.0)
            .frame(
                egui::Frame::new()
                    .fill(rgb(style::TOOLBAR_BG))
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    egui::Frame::new()
                        .fill(rgb(style::INK))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::symmetric(9, 5))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("字")
                                    .size(17.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("字帖工坊")
                            .size(18.0)
                            .strong()
                            .color(rgb(style::INK)),
                    );
                    if dirty {
                        egui::Frame::new()
                            .fill(rgb(style::ACCENT).gamma_multiply(0.10))
                            .corner_radius(8)
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("未保存")
                                        .size(11.0)
                                        .strong()
                                        .color(rgb(style::ACCENT)),
                                );
                            });
                    }
                    ui.add_space(14.0);
                    if ui.add(secondary_button("打开配置")).clicked() {
                        actions.push(Action::OpenConfig);
                    }
                    if ui.add(secondary_button("保存配置")).clicked() {
                        actions.push(Action::SaveConfig);
                    }
                    if ui.add(secondary_button("另存为…")).clicked() {
                        actions.push(Action::SaveConfigAs);
                    }
                    if !recent.is_empty() {
                        ui.menu_button("最近 ▾", |ui| {
                            for path in &recent {
                                let name = path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_else(|| path.display().to_string());
                                if ui
                                    .button(name)
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    actions.push(Action::OpenRecent(path.clone()));
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui.button("清空列表").clicked() {
                                actions.push(Action::ClearRecent);
                                ui.close();
                            }
                        });
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if exporting {
                            "导出中…"
                        } else {
                            "导出 PDF"
                        };
                        let enabled = !exporting && !export_blocked;
                        let fill = if enabled {
                            rgb(style::ACCENT)
                        } else {
                            rgb(style::ACCENT).gamma_multiply(0.45)
                        };
                        let button =
                            egui::Button::new(RichText::new(label).strong().color(Color32::WHITE))
                                .fill(fill)
                                .stroke(Stroke::NONE)
                                .corner_radius(10)
                                .min_size(egui::vec2(108.0, 34.0));
                        if ui.add_enabled(enabled, button).clicked() {
                            actions.push(Action::Export);
                        }
                        ui.add_space(10.0);
                        ui.checkbox(&mut self.show_missing, "缺字标注");
                    });
                });
            });

        let status = self.status.clone();
        let cells = self.cell_count();
        let pages = self.pages();
        egui::Panel::bottom("status")
            .exact_size(30.0)
            .frame(
                egui::Frame::new()
                    .fill(rgb(style::TOOLBAR_BG))
                    .inner_margin(egui::Margin::symmetric(16, 4)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new(status)
                            .size(12.0)
                            .color(rgb(style::INK_MUTED)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (text, color) = if missing_count == 0 {
                            ("缺字：无".to_string(), rgb(style::SUCCESS))
                        } else {
                            (format!("缺字：{missing_count} 个"), rgb(style::ACCENT))
                        };
                        ui.label(RichText::new(text).size(12.0).color(color));
                        ui.label(RichText::new("·").size(12.0).color(rgb(style::INK_MUTED)));
                        ui.label(
                            RichText::new(format!("{cells} 格 · {pages} 页"))
                                .size(12.0)
                                .color(rgb(style::INK_MUTED)),
                        );
                    });
                });
            });

        egui::Panel::left("params")
            .resizable(true)
            .default_size(392.0)
            .min_size(340.0)
            .max_size(560.0)
            .frame(
                egui::Frame::new()
                    .fill(rgb(style::SIDEBAR_BG))
                    .inner_margin(egui::Margin::symmetric(16, 14)),
            )
            .show(ui, |ui| {
                form::show(ui, &mut self.cfg, &mut self.panel_tab, &mut actions);
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(rgb(style::TOOLBAR_BG))
                    .inner_margin(egui::Margin::symmetric(16, 12)),
            )
            .show(ui, |ui| {
                preview::show(
                    ui,
                    &self.cfg,
                    &self.preview,
                    &self.fonts,
                    &mut self.page,
                    &mut self.zoom,
                    self.show_missing,
                );
            });

        // 关窗确认：脏数据时暂缓关闭
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_discard = true;
        }
        if self.confirm_discard {
            self.show_discard_dialog(&ctx);
        }
        self.show_error_window(&ctx);

        for action in actions {
            self.handle(action, &ctx);
        }

        // 字体回退等提示进状态栏
        if let Some(notice) = self.fonts.notice.clone() {
            if self.status.is_empty() {
                self.status = notice;
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

fn load_config(path: &std::path::Path) -> Result<Config> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("读取配置失败: {}", path.display()))?;
    toml::from_str(&text).context("解析 TOML 配置失败")
}

/// 最近列表的存放位置，不污染用户配置目录：
/// Windows 用 `%APPDATA%\zitie\recent-configs.txt`，其他平台用 XDG 数据目录。
fn recent_file_from(
    xdg: Option<OsString>,
    home: Option<OsString>,
    appdata: Option<OsString>,
    localappdata: Option<OsString>,
    windows: bool,
) -> Option<PathBuf> {
    if windows {
        let base = appdata.or(localappdata).or(home)?;
        return Some(PathBuf::from(base).join("zitie").join("recent-configs.txt"));
    }
    let base = xdg
        .map(PathBuf::from)
        .or_else(|| home.map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(recent_file_in(&base))
}

fn recent_file_in(base: &Path) -> PathBuf {
    base.join("zitie").join("recent-configs.txt")
}

fn recent_file() -> Option<PathBuf> {
    recent_file_from(
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("HOME"),
        std::env::var_os("APPDATA"),
        std::env::var_os("LOCALAPPDATA"),
        cfg!(windows),
    )
}

fn load_recent_from(path: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .take(5)
        .collect()
}

fn save_recent_to(path: &Path, list: &[PathBuf]) {
    if let Some(dir) = path.parent() {
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
    }
    let text = list
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let _ = std::fs::write(path, text);
}

fn rgb(c: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

fn secondary_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).size(13.0).color(rgb(style::INK)))
        .fill(rgb(style::CARD_BG))
        .stroke(Stroke::new(1.0, rgb(style::BORDER)))
        .corner_radius(9)
}

/// 统一视觉基调：暖白纸感、圆角卡片、墨色主文字、朱红强调。
fn style_up(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = rgb(style::TOOLBAR_BG);
    visuals.window_fill = rgb(style::CARD_BG);
    visuals.extreme_bg_color = rgb(style::SIDEBAR_BG);
    visuals.text_edit_bg_color = Some(rgb(style::CARD_BG));
    visuals.faint_bg_color = rgb(style::SIDEBAR_BG);
    visuals.override_text_color = Some(rgb(style::INK));
    visuals.selection.bg_fill = rgb(style::ACCENT).gamma_multiply(0.22);
    visuals.selection.stroke = Stroke::new(1.0, rgb(style::ACCENT));
    visuals.window_corner_radius = egui::CornerRadius::same(12);
    visuals.menu_corner_radius = egui::CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0, rgb(style::BORDER));
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, rgb(style::BORDER));
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(8);
    visuals.widgets.inactive.bg_fill = rgb(style::CARD_BG);
    visuals.widgets.inactive.weak_bg_fill = rgb(style::CARD_BG);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, rgb(style::BORDER));
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, rgb(style::INK));
    visuals.widgets.hovered.bg_fill = rgb(style::HOVER_BG);
    visuals.widgets.hovered.weak_bg_fill = rgb(style::HOVER_BG);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, rgb(style::BORDER));
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, rgb(style::INK));
    visuals.widgets.active.bg_fill = rgb(style::ACTIVE_BG);
    visuals.widgets.active.weak_bg_fill = rgb(style::ACTIVE_BG);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, rgb(style::BORDER));
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, rgb(style::INK));
    visuals.slider_trailing_fill = true;
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    use crate::config::{GridStyle, Mode, Paper};
    use crate::gui::preview::{PreviewData, ZoomMode};
    use crate::layout;

    #[derive(Default)]
    struct FakeState {
        font: Option<PathBuf>,
        ui_font: Option<PathBuf>,
        config: Option<PathBuf>,
        save_config: Option<PathBuf>,
        save_pdf: Option<PathBuf>,
    }

    struct FakeDialogs(Rc<RefCell<FakeState>>);

    impl FileDialogs for FakeDialogs {
        fn pick_font(&self) -> Option<PathBuf> {
            self.0.borrow().font.clone()
        }
        fn pick_ui_font(&self) -> Option<PathBuf> {
            self.0.borrow().ui_font.clone()
        }
        fn pick_config(&self) -> Option<PathBuf> {
            self.0.borrow().config.clone()
        }
        fn save_config(&self) -> Option<PathBuf> {
            self.0.borrow().save_config.clone()
        }
        fn save_pdf(&self) -> Option<PathBuf> {
            self.0.borrow().save_pdf.clone()
        }
    }

    fn test_app() -> (App, egui::Context, Rc<RefCell<FakeState>>) {
        let state = Rc::new(RefCell::new(FakeState::default()));
        let dialogs = FakeDialogs(state.clone());
        let ctx = egui::Context::default();
        let mut app = App::from_context(&ctx, Box::new(dialogs));
        app.recent.clear();
        app.recent_store = Some(crate::test_support::temp_path("recent-store", "txt"));
        (app, ctx, state)
    }

    fn system_font_path() -> Option<PathBuf> {
        crate::test_support::system_font()
    }

    fn screen_input() -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            ..Default::default()
        }
    }

    fn run_ui(ctx: &egui::Context, mut f: impl FnMut(&mut egui::Ui)) {
        let mut out = ctx.run_ui(screen_input(), |ui| f(ui));
        out.textures_delta.clear();
    }

    fn write_cfg_file(cfg: &Config, prefix: &str) -> PathBuf {
        let path = crate::test_support::temp_path(prefix, "toml");
        std::fs::write(&path, toml::to_string_pretty(cfg).unwrap()).unwrap();
        path
    }

    #[test]
    fn app_icon_has_expected_dimensions() {
        let icon = app_icon();
        assert_eq!(icon.width, ICON_SIZE);
        assert_eq!(icon.height, ICON_SIZE);
        assert_eq!(icon.rgba.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        assert!(icon.rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0));
    }

    #[test]
    fn startup_autofills_detected_system_font() {
        let (app, _ctx, _state) = test_app();
        if let Some((path, index)) = app.fonts.system_font_file() {
            assert_eq!(app.cfg.font.path, path, "启动时应自动填入系统字体路径");
            assert_eq!(app.cfg.font.index, index);
            assert!(std::path::Path::new(&app.cfg.font.path).exists());
            assert!(!app.dirty(), "自动发现字体不应标记为未保存");
        } else {
            assert!(app.cfg.font.path.is_empty());
        }
    }

    #[test]
    fn dirty_and_counts_follow_state() {
        let (mut app, _ctx, _state) = test_app();
        assert!(!app.dirty());
        assert_eq!(app.missing().len(), 0);
        assert_eq!(app.cell_count(), 0);
        assert_eq!(app.pages(), 1);

        app.cfg.content.text = "床前明月".to_string();
        assert!(app.dirty());

        app.preview
            .refresh(&app.cfg, app.probe.as_ref(), app.probe_epoch);
        assert_eq!(app.cell_count(), 4 * 3);
        assert_eq!(app.pages(), 1);
        assert!(app.preview.data.is_some());
    }

    #[test]
    fn sync_font_loads_fallback_and_reports_errors() {
        let Some(font) = system_font_path() else {
            eprintln!("跳过：系统未找到可用字体");
            return;
        };
        let (mut app, ctx, _state) = test_app();
        app.cfg.font.path = font.to_string_lossy().to_string();
        app.sync_font(&ctx);
        assert!(app.probe.is_some());
        assert!(app.status.starts_with("字体已加载："), "{}", app.status);
        let epoch = app.probe_epoch;

        // 同一路径再次调用直接返回，不递增版本号
        app.sync_font(&ctx);
        assert_eq!(app.probe_epoch, epoch);

        // ttc face 序号 > 0 触发回退提示
        app.cfg.font.index = 1;
        app.sync_font(&ctx);
        assert!(app.status.contains("非最终字体"), "{}", app.status);

        // 读取失败：probe 置空并更新状态
        app.cfg.font.index = 0;
        app.cfg.font.path = crate::test_support::temp_path("no-font", "ttf")
            .to_string_lossy()
            .to_string();
        app.sync_font(&ctx);
        assert!(app.probe.is_none());
        assert!(app.status.contains("读取字体失败"), "{}", app.status);

        // 空路径：不覆盖已有状态
        let prev = app.status.clone();
        app.cfg.font.path = String::new();
        app.sync_font(&ctx);
        assert!(app.probe.is_none());
        assert_eq!(app.status, prev);
    }

    #[test]
    fn tick_preview_debounces_and_refreshes() {
        let (mut app, ctx, _state) = test_app();
        let t0 = Instant::now();
        app.cfg.content.text = "床".to_string();
        app.tick_preview(&ctx, t0);
        assert!(app.preview.data.is_some());
        assert!(app.pending_change_since.is_none());

        app.cfg.content.text = "床前".to_string();
        let t1 = t0 + Duration::from_millis(10);
        app.tick_preview(&ctx, t1);
        assert!(app.preview.needs_rebuild(&app.cfg, app.probe_epoch));
        assert!(app.pending_change_since.is_some());

        // 未到防抖时间：仍不重建
        let t2 = t1 + Duration::from_millis(10);
        app.tick_preview(&ctx, t2);
        assert!(app.preview.needs_rebuild(&app.cfg, app.probe_epoch));

        // 到时间后重建并清空计时
        let t3 = t1 + DEBOUNCE;
        app.tick_preview(&ctx, t3);
        assert!(!app.preview.needs_rebuild(&app.cfg, app.probe_epoch));
        assert!(app.pending_change_since.is_none());

        // 无变化时直接返回
        app.tick_preview(&ctx, t3);
        assert!(app.pending_change_since.is_none());
    }

    #[test]
    fn pick_font_handles_ttf_and_ttc() {
        let (mut app, ctx, state) = test_app();
        state.borrow_mut().font = Some(PathBuf::from("/tmp/a.ttc"));
        app.cfg.font.index = 3;
        app.handle(Action::PickFont, &ctx);
        assert_eq!(app.cfg.font.path, "/tmp/a.ttc");
        assert_eq!(app.cfg.font.index, 3, ".ttc 保留 face 序号");

        state.borrow_mut().font = Some(PathBuf::from("/tmp/b.ttf"));
        app.handle(Action::PickFont, &ctx);
        assert_eq!(app.cfg.font.path, "/tmp/b.ttf");
        assert_eq!(app.cfg.font.index, 0, "非 .ttc 重置 face 序号");

        // 取消对话框：不改配置
        state.borrow_mut().font = None;
        app.cfg.font.path = "keep.ttf".to_string();
        app.handle(Action::PickFont, &ctx);
        assert_eq!(app.cfg.font.path, "keep.ttf");
    }

    #[test]
    fn pick_ui_font_updates_status() {
        let Some(font) = system_font_path() else {
            eprintln!("跳过：系统未找到可用字体");
            return;
        };
        let (mut app, ctx, state) = test_app();
        state.borrow_mut().ui_font = Some(font.clone());
        app.handle(Action::PickUiFont, &ctx);
        assert!(app.status.contains("界面字体已切换"), "{}", app.status);

        state.borrow_mut().ui_font = Some(PathBuf::from("/no/such/font.ttf"));
        app.handle(Action::PickUiFont, &ctx);
        assert!(app.status.contains("读取界面字体失败"), "{}", app.status);

        state.borrow_mut().ui_font = None;
        let prev = app.status.clone();
        app.handle(Action::PickUiFont, &ctx);
        assert_eq!(app.status, prev);
    }

    #[test]
    fn open_config_loads_sets_dirty_and_records_recent() {
        let (mut app, ctx, state) = test_app();
        let mut cfg = Config::default();
        cfg.font.path = "/tmp/f.ttf".to_string();
        cfg.content.text = "床前明月".to_string();
        cfg.page.paper = Paper::A5;
        cfg.grid.style = GridStyle::Xianben;
        cfg.content.mode = Mode::Trace;
        let path = write_cfg_file(&cfg, "gui-open");

        state.borrow_mut().config = Some(path.clone());
        app.handle(Action::OpenConfig, &ctx);
        assert_eq!(app.cfg, cfg);
        assert!(!app.dirty());
        assert_eq!(app.path.as_deref(), Some(path.as_path()));
        assert_eq!(app.recent.first(), Some(&path));
        assert_eq!(app.status, "已打开配置");
        assert!(app.recent_store.as_ref().is_some_and(|p| p.exists()));
        let _ = std::fs::remove_file(&path);
        if let Some(store) = &app.recent_store {
            let _ = std::fs::remove_file(store);
        }

        // 打开损坏配置：error 就地展示，不覆盖当前配置
        let bad = crate::test_support::temp_path("gui-bad", "toml");
        std::fs::write(&bad, "font = [").unwrap();
        state.borrow_mut().config = Some(bad.clone());
        let before = app.cfg.clone();
        app.handle(Action::OpenConfig, &ctx);
        assert!(app.error.is_some());
        assert_eq!(app.cfg, before);
        let _ = std::fs::remove_file(&bad);

        // 取消选择
        app.error = None;
        state.borrow_mut().config = None;
        app.handle(Action::OpenConfig, &ctx);
        assert!(app.error.is_none());
    }

    #[test]
    fn open_recent_loads_and_clear_recent_persists() {
        let (mut app, ctx, _state) = test_app();
        let mut cfg = Config::default();
        cfg.content.text = "床".to_string();
        let path = write_cfg_file(&cfg, "gui-recent");
        app.handle(Action::OpenRecent(path.clone()), &ctx);
        assert_eq!(app.cfg.content.text, "床");
        assert_eq!(app.recent, vec![path.clone()]);

        app.handle(Action::ClearRecent, &ctx);
        assert!(app.recent.is_empty());
        assert_eq!(app.status, "已清空最近列表");
        let store = app.recent_store.clone().unwrap();
        assert_eq!(std::fs::read_to_string(&store).unwrap(), "");
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&store);
    }

    #[test]
    fn remember_dedups_and_keeps_latest_five() {
        let (mut app, _ctx, _state) = test_app();
        let mut paths = Vec::new();
        for i in 0..6 {
            let p = crate::test_support::temp_path(&format!("recent-{i}"), "toml");
            std::fs::write(&p, "x").unwrap();
            paths.push(p);
        }
        app.remember(&paths[0]);
        app.remember(&paths[1]);
        app.remember(&paths[0]); // 重复项移到最前
        for p in &paths[2..] {
            app.remember(p);
        }
        assert_eq!(app.recent.len(), 5);
        assert_eq!(app.recent[0], paths[5]);
        assert_eq!(app.recent[4], paths[0]);
        let store = app.recent_store.clone().unwrap();
        let saved = load_recent_from(&store);
        assert_eq!(saved, app.recent);
        for p in &paths {
            let _ = std::fs::remove_file(p);
        }
        let _ = std::fs::remove_file(store);
    }

    #[test]
    fn save_config_uses_current_path_or_dialog() {
        let (mut app, ctx, state) = test_app();
        app.cfg.content.text = "床前".to_string();
        app.cfg.output.title = "标题".to_string();

        // 无当前路径：走保存对话框
        let first = crate::test_support::temp_path("gui-save1", "toml");
        state.borrow_mut().save_config = Some(first.clone());
        app.handle(Action::SaveConfig, &ctx);
        assert!(!app.dirty());
        assert_eq!(app.path.as_deref(), Some(first.as_path()));
        assert!(app.status.starts_with("已保存配置："));
        let text = std::fs::read_to_string(&first).unwrap();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed.content.text, "床前");

        // 已有路径：直接覆写，不再询问
        app.cfg.content.text = "明月".to_string();
        state.borrow_mut().save_config = None;
        app.handle(Action::SaveConfig, &ctx);
        let parsed: Config = toml::from_str(&std::fs::read_to_string(&first).unwrap()).unwrap();
        assert_eq!(parsed.content.text, "明月");

        // 另存为
        let second = crate::test_support::temp_path("gui-save2", "toml");
        state.borrow_mut().save_config = Some(second.clone());
        app.handle(Action::SaveConfigAs, &ctx);
        assert_eq!(app.path.as_deref(), Some(second.as_path()));
        assert!(second.exists());

        // 取消另存为不变
        app.cfg.content.text = "又改".to_string();
        state.borrow_mut().save_config = None;
        app.handle(Action::SaveConfigAs, &ctx);
        assert!(app.dirty());
        assert_eq!(app.path.as_deref(), Some(second.as_path()));

        // 写出失败（目标是目录）
        let dir = crate::test_support::temp_path("gui-save-dir", "d");
        std::fs::create_dir(&dir).unwrap();
        app.save_to(&dir);
        assert!(app
            .error
            .as_ref()
            .is_some_and(|e| e.contains("写出配置失败")));
        let _ = std::fs::remove_dir(&dir);
        let _ = std::fs::remove_file(&first);
        let _ = std::fs::remove_file(&second);
        if let Some(store) = &app.recent_store {
            let _ = std::fs::remove_file(store);
        }
    }

    #[test]
    fn recent_path_helpers_are_pure_and_safe() {
        let xdg =
            recent_file_from(Some(OsString::from("/data/xdg")), None, None, None, false).unwrap();
        assert_eq!(xdg, PathBuf::from("/data/xdg/zitie/recent-configs.txt"));
        let home =
            recent_file_from(None, Some(OsString::from("/home/u")), None, None, false).unwrap();
        assert_eq!(
            home,
            PathBuf::from("/home/u/.local/share/zitie/recent-configs.txt")
        );
        assert!(recent_file_from(None, None, None, None, false).is_none());

        // Windows：优先 APPDATA，其次 LOCALAPPDATA / HOME
        let win = recent_file_from(
            Some(OsString::from("/unused")),
            Some(OsString::from(r"C:\Users\u")),
            Some(OsString::from(r"C:\Users\u\AppData\Roaming")),
            None,
            true,
        )
        .unwrap();
        assert_eq!(
            win,
            PathBuf::from(r"C:\Users\u\AppData\Roaming")
                .join("zitie")
                .join("recent-configs.txt")
        );
        let win_local = recent_file_from(
            None,
            None,
            None,
            Some(OsString::from(r"C:\Users\u\AppData\Local")),
            true,
        )
        .unwrap();
        assert_eq!(
            win_local,
            PathBuf::from(r"C:\Users\u\AppData\Local")
                .join("zitie")
                .join("recent-configs.txt")
        );
        let win_home =
            recent_file_from(None, Some(OsString::from(r"C:\Users\u")), None, None, true).unwrap();
        assert_eq!(
            win_home,
            PathBuf::from(r"C:\Users\u")
                .join("zitie")
                .join("recent-configs.txt")
        );
        assert!(recent_file_from(None, None, None, None, true).is_none());
        assert_eq!(
            recent_file_in(Path::new("/base")),
            PathBuf::from("/base/zitie/recent-configs.txt")
        );
        // 只覆盖不 panic 的 smoke：环境变量在当前测试进程里可能不存在
        let _ = recent_file();

        // 读取不存在的文件返回空
        let missing = crate::test_support::temp_path("no-recent", "txt");
        assert!(load_recent_from(&missing).is_empty());

        // 过滤空行/不存在路径，最多 5 条
        let mut files = Vec::new();
        for i in 0..7 {
            let p = crate::test_support::temp_path(&format!("recent-file-{i}"), "toml");
            std::fs::write(&p, "x").unwrap();
            files.push(p);
        }
        let store = crate::test_support::temp_path("recent-lines", "txt");
        let mut content = String::new();
        content.push_str("\n  \n");
        for p in &files {
            content.push_str(&p.to_string_lossy());
            content.push('\n');
        }
        content.push_str("/definitely/missing/file\n");
        std::fs::write(&store, content).unwrap();
        let list = load_recent_from(&store);
        assert_eq!(list.len(), 5);
        assert_eq!(list[0], files[0]);

        // 保存到已有父目录；父路径是文件时创建目录失败但不应 panic
        let nested = crate::test_support::temp_path("recent-nested", "d").join("zitie/recent.txt");
        save_recent_to(&nested, &files[..2]);
        assert_eq!(load_recent_from(&nested).len(), 2);
        let blocker = crate::test_support::temp_path("recent-blocker", "txt");
        std::fs::write(&blocker, "x").unwrap();
        save_recent_to(&blocker.join("zitie/recent.txt"), &files[..1]);

        let _ = std::fs::remove_file(&store);
        let _ = std::fs::remove_file(&blocker);
        if let Some(dir) = nested.parent().and_then(|p| p.parent()) {
            let _ = std::fs::remove_dir_all(dir);
        }
        for p in files {
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn export_pdf_writes_file_and_reports_errors() {
        let Some(font) = system_font_path() else {
            eprintln!("跳过：系统未找到可用字体");
            return;
        };
        let (mut app, _ctx, _state) = test_app();
        let text = if let Some(cjk) = crate::test_support::system_cjk_font_with("静夜思床") {
            app.cfg.font.path = cjk.to_string_lossy().to_string();
            "静夜思床".to_string()
        } else {
            app.cfg.font.path = font.to_string_lossy().to_string();
            "ABCD".to_string()
        };
        app.cfg.content.text = text;
        app.cfg.output.title = "标题".to_string();

        let out_path = crate::test_support::temp_path("gui-export", "pdf");
        let done = export_pdf(&app.cfg, &out_path).unwrap();
        assert!(done.summary.cells > 0);
        let bytes = std::fs::read(&out_path).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        let _ = std::fs::remove_file(&out_path);

        // 写到目录失败
        let dir = crate::test_support::temp_path("gui-export-dir", "d");
        std::fs::create_dir(&dir).unwrap();
        let err = export_pdf(&app.cfg, &dir).unwrap_err();
        assert!(err.contains("写出 PDF 失败"), "{err}");
        let _ = std::fs::remove_dir(&dir);

        // 配置无效
        app.cfg.content.text.clear();
        let err = export_pdf(&app.cfg, &out_path).unwrap_err();
        assert!(
            err.contains("content.text") || err.contains("没有要练习"),
            "{err}"
        );
    }

    #[test]
    fn start_export_blocks_on_missing_and_can_be_cancelled() {
        let (mut app, ctx, state) = test_app();
        app.cfg.content.text = "床".to_string();
        let m = render::metrics(&app.cfg).unwrap();
        app.preview.data = Some(PreviewData {
            metrics: m,
            rows: vec![vec![crate::layout::Cell::Char {
                ch: '\u{E000}',
                trace: false,
            }]],
            missing: vec!['\u{E000}'],
            hint: None,
        });
        app.cfg.content.on_missing = OnMissing::Error;
        app.handle(Action::Export, &ctx);
        assert!(app.export.is_none());
        assert!(app.error.as_ref().is_some_and(|e| e.contains("缺字")));

        // 取消保存对话框
        app.error = None;
        app.cfg.content.on_missing = OnMissing::Warn;
        state.borrow_mut().save_pdf = None;
        app.handle(Action::Export, &ctx);
        assert!(app.export.is_none());
        assert!(app.status != "正在导出" && !app.status.contains("正在导出"));
    }

    #[test]
    fn start_export_spawns_thread_and_poll_updates_status() {
        let Some(font) = system_font_path() else {
            eprintln!("跳过：系统未找到可用字体");
            return;
        };
        let (mut app, ctx, state) = test_app();
        let text = if let Some(cjk) = crate::test_support::system_cjk_font_with("静夜思床") {
            app.cfg.font.path = cjk.to_string_lossy().to_string();
            "静夜思床".to_string()
        } else {
            app.cfg.font.path = font.to_string_lossy().to_string();
            "ABCD".to_string()
        };
        app.cfg.content.text = text;
        let pdf = crate::test_support::temp_path("gui-export-thread", "pdf");
        state.borrow_mut().save_pdf = Some(pdf.clone());
        app.handle(Action::Export, &ctx);
        assert!(app.export.is_some());
        assert!(app.status.starts_with("正在导出："));

        let deadline = Instant::now() + Duration::from_secs(10);
        while app.export.is_some() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            app.poll_export(&ctx);
        }
        assert!(app.export.is_none(), "导出线程未在超时内完成");
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(app.status.starts_with("已导出"), "{}", app.status);
        assert!(pdf.exists());
        let _ = std::fs::remove_file(&pdf);
    }

    #[test]
    fn poll_export_handles_all_result_branches() {
        let (mut app, ctx, _state) = test_app();
        let summary = |missing: Vec<char>| render::Summary {
            cells: 3,
            pages: 1,
            per_page: 204,
            cols: 12,
            rows: 17,
            missing,
        };

        // 成功（带告警）
        let (tx, rx) = channel();
        tx.send(Ok(ExportDone {
            summary: summary(vec![]),
            warnings: vec!["w1".to_string()],
        }))
        .unwrap();
        app.export = Some(ExportJob { rx });
        app.poll_export(&ctx);
        assert!(app.export.is_none());
        assert!(app.status.ends_with("1 条告警"), "{}", app.status);
        assert!(app.error.is_none());

        // 失败
        let (tx, rx) = channel();
        tx.send(Err("boom".to_string())).unwrap();
        app.export = Some(ExportJob { rx });
        app.poll_export(&ctx);
        assert!(app.export.is_none());
        assert_eq!(app.error.as_deref(), Some("boom"));

        // 线程意外退出（发送端断开）
        let (tx, rx) = channel::<std::result::Result<ExportDone, String>>();
        drop(tx);
        app.error = None;
        app.export = Some(ExportJob { rx });
        app.poll_export(&ctx);
        assert!(app.export.is_none());
        assert!(app.error.as_deref().unwrap().contains("导出线程意外退出"));

        // 尚无结果：保持导出中
        let (tx, rx) = channel();
        app.export = Some(ExportJob { rx });
        app.error = None;
        app.poll_export(&ctx);
        assert!(app.export.is_some());
        drop(tx);
        app.export = None;
    }

    #[test]
    fn dialogs_render_headlessly() {
        let (mut app, ctx, _state) = test_app();
        app.error = Some("出错了".to_string());
        let c = ctx.clone();
        run_ui(&ctx, |_ui| app.show_error_window(&c));
        assert!(app.error.is_some());
        app.error = None;
        run_ui(&ctx, |_ui| app.show_error_window(&c));

        app.confirm_discard = true;
        let c = ctx.clone();
        run_ui(&ctx, |_ui| app.show_discard_dialog(&c));
    }

    #[test]
    fn show_renders_headlessly_across_states() {
        let (mut app, ctx, _state) = test_app();

        // 空状态
        run_ui(&ctx, |ui| app.show(ui));

        // 有内容、多页、标题、缺字、手动缩放、第二页
        app.cfg.content.text = "床前明月光疑是地上霜".to_string();
        app.cfg.output.title = "静夜思".to_string();
        app.cfg.grid.cell_mm = 30.0;
        app.cfg.content.repeat = 3;
        app.cfg.content.blanks = 2;
        app.cfg.content.mode = Mode::Fanhong;
        let m = render::metrics(&app.cfg).unwrap();
        let rows = render::build_rows(&app.cfg, m.cols).unwrap();
        assert!(layout::page_count(rows.len(), m.rows_per_page) > 1);
        app.preview.data = Some(PreviewData {
            metrics: m,
            rows,
            missing: vec!['𠀋'],
            hint: Some("提示文案".to_string()),
        });
        app.status = "状态栏文案".to_string();
        app.zoom.mode = ZoomMode::Manual;
        app.zoom.manual = 1.5;
        app.show_missing = true;
        app.page = 99; // 超出页码范围应被 clamp
        run_ui(&ctx, |ui| app.show(ui));
        assert!(app.page < app.pages());

        app.page = 0;
        app.zoom.mode = ZoomMode::Actual;
        app.cfg.content.on_missing = OnMissing::Error;
        run_ui(&ctx, |ui| app.show(ui));

        app.zoom.mode = ZoomMode::Fit;
        app.show_missing = false;
        app.cfg.content.on_missing = OnMissing::Warn;
        app.cfg.grid.style = GridStyle::Xianben;
        app.cfg.grid.guide_dashed = false;
        app.cfg.grid.line_color = "invalid".to_string();
        // 重新按线本构建预览数据
        app.cfg.content.repeat = 1;
        app.cfg.content.blanks = 0;
        let m = render::metrics(&app.cfg).unwrap();
        let rows = render::build_rows(&app.cfg, m.cols).unwrap();
        app.preview.data = Some(PreviewData {
            metrics: m,
            rows,
            missing: Vec::new(),
            hint: None,
        });
        run_ui(&ctx, |ui| app.show(ui));

        // 错误/空数据分支
        app.preview.data = None;
        app.preview.error = Some("预览错误".to_string());
        run_ui(&ctx, |ui| app.show(ui));

        // 最近列表 + 脏状态 + 导出中状态
        let recent_file = crate::test_support::temp_path("gui-recent-menu", "toml");
        std::fs::write(&recent_file, "x").unwrap();
        app.recent = vec![recent_file.clone()];
        app.saved = Config::default();
        let (_tx, rx) = channel();
        app.export = Some(ExportJob { rx });
        app.status = String::new();
        run_ui(&ctx, |ui| app.show(ui));
        app.export = None;
        let _ = std::fs::remove_file(&recent_file);
        if let Some(store) = &app.recent_store {
            let _ = std::fs::remove_file(store);
        }
    }
}
