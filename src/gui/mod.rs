//! GUI 外壳：即时模式下「状态 + 意图」。
//!
//! 每帧只渲染与收集 `Action`，副作用（对话框、落盘、线程）在帧末由 `handle` 集中执行，
//! 这样新增功能只需扩 `Action`，不用在控件回调里塞 IO。

mod fonts;
mod form;
mod preview;

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use egui::{Color32, RichText};

use crate::config::{Config, OnMissing};
use crate::render;
use crate::style;

use fonts::FontManager;
use preview::{FontProbe, PreviewCache, ZoomState};

/// 参数改动到预览刷新之间的防抖间隔。
const DEBOUNCE: Duration = Duration::from_millis(200);

/// 打开窗口并进入事件循环。
pub fn run() -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("字帖工坊"),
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
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        style_up(&cc.egui_ctx);
        let cfg = Config::default();
        let fonts = FontManager::new(&cc.egui_ctx);
        Self {
            saved: cfg.clone(),
            cfg,
            path: None,
            page: 0,
            zoom: ZoomState::default(),
            show_missing: true,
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
            recent: load_recent(),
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
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("字体文件", &["ttf", "otf", "ttc"])
                    .add_filter("全部文件", &["*"])
                    .pick_file()
                {
                    self.cfg.font.path = path.to_string_lossy().to_string();
                    if !self.cfg.font.path.to_lowercase().ends_with(".ttc") {
                        self.cfg.font.index = 0;
                    }
                }
            }
            Action::PickUiFont => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("字体文件", &["ttf", "otf", "ttc"])
                    .pick_file()
                {
                    self.fonts.set_ui_font(ctx, &path.to_string_lossy());
                    if let Some(notice) = self.fonts.notice.clone() {
                        self.status = notice;
                    }
                }
            }
            Action::OpenConfig => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("TOML 配置", &["toml"])
                    .pick_file()
                {
                    self.open_config(path);
                }
            }
            Action::OpenRecent(path) => self.open_config(path),
            Action::ClearRecent => {
                self.recent.clear();
                save_recent(&self.recent);
                self.status = "已清空最近列表".to_string();
            }
            Action::SaveConfig => match self.path.clone() {
                Some(path) => self.save_to(&path),
                None => {
                    if let Some(path) = ask_save_path() {
                        self.save_to(&path);
                    }
                }
            },
            Action::SaveConfigAs => {
                if let Some(path) = ask_save_path() {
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
        save_recent(&self.recent);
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
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("字帖.pdf")
            .add_filter("PDF", &["pdf"])
            .save_file()
        else {
            return;
        };

        let mut cfg = self.cfg.clone();
        cfg.output.file = path.to_string_lossy().to_string();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let result = render::build_pdf(&cfg)
                .and_then(|out| {
                    std::fs::write(&cfg.output.file, &out.bytes)
                        .with_context(|| format!("写出 PDF 失败: {}", cfg.output.file))?;
                    Ok(ExportDone {
                        summary: out.summary,
                        warnings: out
                            .warnings
                            .iter()
                            .map(|w| format!("{w:?}"))
                            .collect::<Vec<_>>(),
                    })
                })
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(result);
        });
        self.export = Some(ExportJob { rx });
        self.status = format!("正在导出：{}", path.display());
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
            let target = self.path.clone().or_else(ask_save_path);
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

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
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
            .exact_size(46.0)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("字帖工坊")
                            .size(17.0)
                            .strong()
                            .color(rgb(style::INK)),
                    );
                    if dirty {
                        ui.label(
                            RichText::new("·未保存")
                                .size(11.5)
                                .color(rgb(style::ACCENT)),
                        );
                    }
                    ui.add_space(12.0);
                    if ui.button("打开配置").clicked() {
                        actions.push(Action::OpenConfig);
                    }
                    if ui.button("保存配置").clicked() {
                        actions.push(Action::SaveConfig);
                    }
                    if ui.button("另存为…").clicked() {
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
                        let label = if exporting { "导出中…" } else { "导出 PDF" };
                        let enabled = !exporting && !export_blocked;
                        let mut button = egui::Button::new(
                            RichText::new(label).strong().color(Color32::WHITE),
                        );
                        if enabled {
                            button = button.fill(rgb(style::ACCENT));
                        }
                        if ui.add_enabled(enabled, button).clicked() {
                            actions.push(Action::Export);
                        }
                        ui.checkbox(&mut self.show_missing, "缺字标注");
                    });
                });
            });

        let status = self.status.clone();
        let cells = self.cell_count();
        let pages = self.pages();
        egui::Panel::bottom("status")
            .exact_size(28.0)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new(status).size(12.0).color(rgb(style::INK_MUTED)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (text, color) = if missing_count == 0 {
                            ("缺字：无".to_string(), Color32::from_rgb(46, 125, 50))
                        } else {
                            (format!("缺字：{missing_count} 个"), rgb(style::ACCENT))
                        };
                        ui.label(RichText::new(text).size(12.0).color(color));
                        ui.separator();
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
            .default_size(366.0)
            .min_size(300.0)
            .max_size(520.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        form::show(ui, &mut self.cfg, &mut actions);
                    });
            });

        egui::CentralPanel::default().show(ui, |ui| {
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

fn load_config(path: &std::path::Path) -> Result<Config> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("读取配置失败: {}", path.display()))?;
    toml::from_str(&text).context("解析 TOML 配置失败")
}

/// 最近列表的存放位置（XDG 数据目录），不污染用户配置目录。
fn recent_file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("zitie").join("recent-configs.txt"))
}

fn load_recent() -> Vec<PathBuf> {
    let Some(path) = recent_file() else {
        return Vec::new();
    };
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

fn save_recent(list: &[PathBuf]) {
    let Some(path) = recent_file() else { return };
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

fn ask_save_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_file_name("字帖配置.toml")
        .add_filter("TOML 配置", &["toml"])
        .save_file()
}

fn rgb(c: (u8, u8, u8)) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

/// 统一视觉基调：暖白面板、墨色文字、朱红强调、紧凑间距。
fn style_up(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = rgb((255, 253, 247));
    visuals.window_fill = rgb((255, 253, 247));
    visuals.extreme_bg_color = rgb((242, 240, 234));
    visuals.override_text_color = Some(rgb(style::INK));
    visuals.selection.bg_fill = rgb(style::ACCENT).gamma_multiply(0.35);
    visuals.widgets.hovered.bg_fill = rgb((233, 231, 225));
    visuals.widgets.active.bg_fill = rgb((226, 223, 216));
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
    });
}
