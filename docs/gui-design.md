# 字帖工坊 · GUI 设计稿

> 状态：设计稿 v2（已评审修订，已实现；含 Linux 收尾、图标、测试与 90% 覆盖率门槛）。本文档只描述界面与交互设计，不含实现代码。
> 相对 v1 的实质变更：① 新增"前置门禁"（依赖可获取性 + 几何一致性）；② 修正"config/layout/font 直接复用、无需改动"的前提，改为抽 `Metrics` / 拆 `detect_missing` / 补 `Serialize+Clone`；③ 补齐空状态、ttc 字体回退、保存配置语义；④ 修正单 exe 的参数判定规则；⑤ 新增编程范式与代码组织约定。

## 背景

`zitie` 目前是命令行工具，由 `config::Config` + `render::generate` 驱动，已支持田字格/米字格/方格/线本、描红/范红/实心、缺字检测。为降低使用门槛，计划增加图形界面。

已确认方向：

- 框架：**egui / eframe**（纯 Rust、单 exe、无 WebView 依赖）
- **实时预览**
- **单 exe**：无参数启动 GUI，带配置文件参数仍走 CLI

## 〇、前置门禁（实现前必须先确认）

这两条不通过，后续阶段不应开始。

**G1. 依赖可获取性**

当前构建环境 crates.io 不可达，本地 cargo 缓存仅约 130 个 crate（对应现有 150 条依赖记录），而 `eframe` 依赖树是数百个 crate。因此"加依赖 + `cargo build --offline`"这一假设**不成立**，先做一次最小验证：

- 能在目标环境 fetch / vendor `eframe + egui + rfd + fontdb`，则按本文档推进；
- 不能获取，则整份方案回退：GUI 代码与依赖放进 `gui` feature 且**默认关闭**，`cargo build` 默认只编 CLI，保证离线环境仍可构建；
- 若连 vendor 都不可行，GUI 计划挂起，仅保留本文档。

**G2. 几何一致性可回归**

预览与 PDF 必须共用同一份页面几何（见第六节），并提供一个可自动化的比对手段（`--dump-geometry` 输出 JSON 或测试内直接断言），否则"预览像但导出的不像"这类问题只能靠肉眼发现。

## 一、整体布局（默认 1280×800，可缩放）

```
┌───────────────────────────────────────────────────────────────┐
│ 字帖工坊   [打开配置] [保存配置]              [导出 PDF ▸]      │  顶部工具栏
├───────────────────────────┬───────────────────────────────────┤
│ 参数面板（可滚动 ~360px） │ 预览区（占满剩余）                 │
│                           │                                   │
│ ▸ 内容                    │   ┌─────────────────────────┐     │
│   [多行文本框           ] │   │ 第 1 / 1 页   [<] [>]     │     │
│   （方格模式忽略换行）    │   │  ┌──┬──┬──┬──┐           │     │
│                           │   │  │床│床│床│  │  米字格    │     │
│ ▸ 字体                    │   │  ├──┼──┼──┼──┤           │     │
│   路径 [_______] [选择…]  │   │  │前│前│前│  │           │     │
│   face 序号 [-] 0 [+]     │   │  └──┴──┴──┴──┘           │     │
│   字占格 [——●——] 0.80     │   │   [适配窗口] [100%]        │     │
│                           │   └─────────────────────────┘     │
│ ▸ 版式                    │                                   │
│   纸张 [A4 ▾] 格型[米字▾] │                                   │
│   格子 [——●——] 15mm       │                                   │
│   边距 [——●——] 14mm       │                                   │
│                           │                                   │
│ ▸ 练习                    │                                   │
│   模式 [范红 ▾]           │                                   │
│   每字重复 [-] 3 [+]      │                                   │
│   留空     [-] 2 [+]      │                                   │
│   线本空行 [-] 1 [+]      │                                   │
│                           │                                   │
│ ▸ 颜色 / 标题             │                                   │
│   格线[■] 描红[■] 实心[■] │                                   │
│   标题 [__________]       │                                   │
│   缺字 [告警 ▾]           │                                   │
│                           │                                   │
│ ▸ 高级（默认折叠）        │                                   │
│   格线宽 [0.5] 虚辅助线☑  │                                   │
│   跳过标点 ☑              │                                   │
├───────────────────────────┴───────────────────────────────────┤
│ 已就绪 · 20 格 · 1 页 · 预览已更新      [缺字告警：无]          │  底部状态栏
└───────────────────────────────────────────────────────────────┘
```

- 状态栏计数用"格"而非"字"：`Summary.cells` 统计的是格子数（含临写空格），与字数不是一回事。
- `face 序号` 仅在所选字体为 `.ttc` 时启用，其余情况置灰。
- 折叠的"高级"组收纳 `grid.line_width`、`grid.guide_dashed`、`content.skip_punctuation`，避免首屏拥挤又不丢字段。

## 二、控件 ↔ 配置字段映射

| 区域 | 控件 | Config 字段 |
|---|---|---|
| 内容 | 多行文本框 | `content.text` |
| 字体 | 路径 + 选择按钮 | `font.path` |
| 字体 | face 序号（仅 ttc） | `font.index` |
| 字体 | 字占格滑块 0.1–1.0 | `font.char_scale` |
| 版式 | 纸张下拉 A4/A5/B5/Letter | `page.paper` |
| 版式 | 格型下拉 田/米/方/线本 | `grid.style` |
| 版式 | 格子边长 5–30mm | `grid.cell_mm` |
| 版式 | 边距滑块 5–30mm | `page.margin_mm` |
| 练习 | 模式下拉 实心/描红/范红 | `content.mode` |
| 练习 | 每字重复 / 留空 | `content.repeat` / `content.blanks` |
| 练习 | 线本空行 | `content.blank_lines` |
| 颜色 | 三个颜色选择器 | `grid.line_color` / `content.trace_color` / `content.solid_color` |
| 标题 | 单行输入 | `output.title` |
| 缺字 | 下拉 告警/报错/忽略 | `content.on_missing` |
| 高级 | 格线宽 / 辅助线虚线 / 跳过标点 | `grid.line_width` / `grid.guide_dashed` / `content.skip_punctuation` |
| 导出 | 输出路径（保存对话框） | `output.file` |

**未暴露字段与保存策略**：上表已覆盖 `Config` 全部字段；若后续新增字段而未加控件，保存时必须以**打开时的原配置**回填，不能用默认值覆盖。写 TOML 会做全字段序列化，因而会丢掉手写注释与未知字段——因此：

- "保存配置"对已有文件先提示"将按当前界面重写（注释会丢失）"；
- 默认行为偏向"另存为"，仅在用户确认后原地覆盖。

**数值控件不做静默裁剪**：`cell_mm` 滑块上限 30 但 `Config::validate` 只有下限（至少 5mm），若配置里写 40mm，滑块一旦被拖动就会把值改成 30 并写入文件。改用 `DragValue`，越界时给出行内提示而不是改写数据。

## 三、交互流程

1. **启动分流**：`std::env::args().count() == 1` → GUI；其余一律 CLI。**不能**用"clap 解析后 `config` 为 None"判定，否则 `zitie --help` / `--version` / 只有 `-o` 的调用都会弹窗。
2. **空状态**：无配置启动时 `font.path` 与 `content.text` 为空，`Config::validate()` 必然失败——此时预览画空白纸 + 引导语（"请选择字体 / 输入要练习的文字"），状态栏给出下一步提示，**不弹错误框**。
3. **参数改动**：防抖 ~200ms → 重算布局 → 重绘预览（**不生成 PDF**）。改动只涉及颜色/标题等不影响几何的字段时，跳过重排版。
4. **导出 PDF**：`rfd` 保存对话框 → 后台线程调核心 `build_pdf` → 写文件 → 状态栏提示，并把 `PdfWarnMsg` 显示在 UI（不是 stderr）。导出期间禁用按钮 + 进度提示，避免多页时阻塞界面。
5. **选择字体**：`rfd` 打开对话框，过滤 `ttf/otf/ttc`；选中后立即用于预览。ttc 时启用 face 序号并重新注册预览字体。
6. **打开/保存配置**：读写 TOML，回填/持久化全部控件（含高级组）。打开路径记入"最近"。
7. **缺字**：预览以"诊断叠加层"形式用红色虚线框标出缺字格（可关闭）+ 状态栏告警；`on_missing=error` 时导出前阻止并列出缺字。注意：**叠加层只存在于预览**，PDF 中缺字呈现为空白。
8. **翻页**：多页时 `[<] [>]` 切换预览页，页码处显示"第 i / n 页"。
9. **脏状态**：任何控件改动置脏，标题栏加 `*`；关窗或打开新配置前弹确认。
10. **非法参数**：`cols == 0 || rows_per_page == 0`（格子放不下）等情形复用核心错误文案，就地显示在预览区，不弹模态框。

## 四、实时预览实现

- **几何一律取自共享的 `render::metrics(&Config)`**（见第六节）：预览不做任何独立的尺寸推导，只做 `mm → 屏幕` 的线形缩放。
- **整页网格**：PDF 每页都画满 `cols × rows_per_page` 个格子（不是只画有字的格），预览必须同样画满，否则末行留白会不一致。
- **绘制内容**（`egui::Painter`）：
  - 纸张白底 + 阴影；
  - 格线：田/米/方为边框 + 辅助线（中线/对角线，受 `guide_dashed` 控制），线本只画横线；线宽按 `grid.line_width` (pt) 换算；
  - 汉字：按 `font.char_scale × cell` 求字号，居中于格（近似），描红用 `trace_color`、实心用 `solid_color`；
  - 标题仅首页（字号 16pt，基线 `page_h - margin - 8.0`）；页码在多页时绘制（9pt，基线 `margin × 0.5`，灰色）——这些常量与 PDF 共用同一份定义；
  - 缺字红框为预览专属叠加层，可开关。
- **缩放**：定义清楚——`100%` 按 96dpi 基准换算（3.7795 px/mm），"适配窗口"按可用区域等比缩放；缩放/平移优先用 egui 的 `Scene`（若所用版本提供），否则自实现。
- **缓存与失效**：预览的输入键为（配置快照, 当前页, 字体句柄版本）；只有涉及几何或字体的字段变化才重建行数据，颜色/缩放变化只重绘。
- 说明：预览用 egui 字体度量近似居中，**最终以 PDF 为准**；为减小差异，居中算法尽量复用 `font::glyph_bbox` 的包围盒思路。

## 五、中文字体（关键点）

egui 默认字体不含 CJK，界面与预览都会出现方框。方案：

- 启动时用 `fontdb` 扫描系统字体，挑一款覆盖中文的注册为 egui UI 字体（Win：微软雅黑/宋体；Linux：文泉驿/Noto；macOS：苹方）。
- 用户选择的字帖字体也注册进 egui，优先用于预览汉字（更真实）。
- **ttc / 多 face 限制**：egui 的 `FontData` 按单字体字节注册，`font.index` 无法透传，多 face 集合很可能取到 face 0。处理规则：
  - `index == 0` 且能解析 → 直接注册；
  - `index > 0` 或注册/解析失败 → 回退到系统 CJK 字体渲染预览，状态栏提示"预览字体非最终字体，请以导出的 PDF 为准"。
- **失效键**：仅在 `(font.path, font.index)` 变化时重新注册（atlas 重建开销大），`char_scale` 变化只影响绘制字号。
- 找不到系统 CJK 字体时：状态栏提示，并提供"选择界面字体"入口。

## 六、与核心解耦（重构点）

`src/render.rs` 拆分，且 `config` / `layout` **需要小幅改动**（v1 的"无需改动"不成立）：

**6.1 页面几何抽取**

新增 `pub struct Metrics { page_w, page_h, margin, cell, content_w, title_h, grid_top, cols, rows_per_page, avail_h }` 与 `pub fn metrics(cfg: &Config) -> Result<Metrics>`，把当前内联在 `generate` 里的推导集中一处，连同样式常量（标题 12mm 预留、标题字号 16pt、页码 9pt 与基线 `margin*0.5`、页脚灰色）一并上移为共享常量。PDF 与预览都只读 `Metrics`。

**6.2 缺字检测拆分**

- `pub fn detect_missing(face: &Face, rows: &[Vec<Cell>]) -> Vec<char>`：纯检测，不触发策略。
- `check_missing(...)`：只保留策略层（`error` → `bail`，`warn` → 收集告警，`ignore` → 跳过）。
- `Summary` 增加 `missing: Vec<char>`，供状态栏与红框叠加层使用；导出时按策略决定是否阻止。

**6.3 生成与落盘分离**

- `pub fn build_pdf(cfg: &Config) -> Result<PdfOutput>`，其中 `PdfOutput { bytes: Vec<u8>, summary: Summary, warnings: Vec<PdfWarnMsg> }`——纯生成、不落盘、不打印到 stderr。
- `pub fn generate(cfg: &Config) -> Result<Summary>`：调用 `build_pdf` 后写文件、把 warnings 打到 stderr（CLI 行为不变）。

**6.4 配置结构补齐 derive**

保存配置需要 TOML 序列化，但当前 `Output/Page/Grid/FontCfg/Content/Config` 只有 `Deserialize`，且缺 `Clone`；`Paper` 还缺 `PartialEq`（egui 下拉需要）。需补齐：结构体加 `Clone + Serialize`，`Paper` 加 `PartialEq`。这是第六节里唯一无法回避的 `config` 改动。

## 七、编程范式与代码组织约定

实现时统一按下列范式，避免"能跑但越写越乱"。

**7.1 分层与依赖方向（核心永不依赖 UI）**

- 单向依赖：`config` ← `layout` ← `render` ← `main` / `gui`；`gui` 可以依赖核心，核心模块**不得** `use egui / eframe / rfd`。
- 这条靠编译保证，不靠自觉：`cargo build --no-default-features`（关闭 `gui` feature）必须通过，等于每次 CI 都在验证解耦成立。

**7.2 纯函数核心 + 命令式外壳（Functional Core / Imperative Shell）**

- 纯函数：`metrics`、`build_groups`、`pack_rows`、`build_line_rows`、`page_count`、`detect_missing`、`build_pdf`——入参 `&Config`，返回值，无 IO、无打印、无全局状态。现有 `layout` 已经是这个形态，继续保持。
- 副作用集中在三处外壳：`generate`（落盘）、`main`（参数/退出码）、`gui`（事件循环/对话框/线程）。
- 核心禁止 `eprintln!`：一律以 `warnings` 返回，由外壳决定是打终端还是进状态栏（现有 `render` 里的 `eprintln!` 属于要挪走的点）。

**7.3 单一数据源，派生数据不落地**

- 唯一可写状态是 `Config`；`Metrics` / 行数据 / 缺字列表都是派生值，按输入键缓存，不存为可手改的字段，预览不得反向写 `Config`。
- 导出使用 `Config` 的副本，避免"导出过程改动了编辑态"这类隐式耦合。

**7.4 即时模式 GUI 的范式：状态 + 意图**

- `App { cfg, ui_state, cache }`；`update()` 只负责渲染与**收集意图**（`enum Action { Open, Save, Export, PickFont, Page(..), ... }`），副作用在同一帧末尾由一个 `handle(action)` 集中执行。
- 不在按钮闭包里直接做 IO、起线程、弹对话框；不在 `update()` 里 `unwrap()`。这样加"最近文件 / 撤销 / 自动保存"时只改 `Action` 与 `handle`，不动散落的控件代码。

**7.5 声明式配置 + 集中样式常量**

- 配置以 serde 为唯一通道：新增字段 = 补默认值 + 补映射表一行 + 补表单一行，不写分散的 if-else。
- 样式常量（标题预留高度、字号、页码基线、虚线模式、缺字框颜色）集中在一处（建议 `style.rs`），绘制代码只引用符号，不写字面量——这是预览与 PDF 不漂移的前提。

**7.6 单位与域类型**

- 核心几何一律为"以 mm 为单位的 `f32`"，字段名带 `_mm`；pt 只出现在 `printpdf` 边界（`mm()` / `MM_TO_PT`）。禁止同一变量既当 mm 又当 pt（现有 `font_size_mm` / `font_size_pt` 分开的写法即正确示范）。
- 用域类型传值：`Cell` / `Group` 这类小枚举与结构体，不用 `(char, bool, u32)` 元组表达语义。

**7.7 错误与不变量**

- 核心统一 `anyhow::Result`，`bail!` 文案写成可直接展示给用户的完整句子（GUI 直接显示，不再二次包装）。
- 检测与决策分离：纯函数只报告事实（缺哪些字、放不放得下），策略层才决定报错还是继续。
- UI 层把错误落到状态栏/内联提示；`unwrap` / `expect` 仅限逻辑上不可能失败处，并写明理由。

**7.8 测试范式**

- 纯函数用 table-driven 单测：`pack_rows` 的"恰好满行 / 整组超行 / 空组 / `repeat=0`"、`page_count` 边界、`metrics` 的行列数。
- 与 GUI 相关的纯逻辑（启动分流判定、mm→px 换算、hex↔rgb 互转）抽成不依赖 egui 上下文的函数后再测；不做像素快照测试，几何一致性交给 `--dump-geometry`。

**7.9 明确避免的写法**

- 全局可变单例（字体缓存放 `App` 字段，不放 `static`）。
- 同一份几何推导出现两次——G2 的根因就是"顺手在预览里算一遍"。
- 在 GUI 里用 `if style == ...` 复制格线分支：格线绘制应抽成"按样式产出图元"的纯函数，PDF 与预览各自消费同一结果（若两端仍需各自适配，至少共享坐标计算函数）。
- 在核心模块里引入 UI 相关依赖或做 `eprintln!` 副作用。

## 八、技术选型与文件

- `eframe` / `egui`（glow 后端，版本在 `Cargo.toml` 中锁定，不随文档漂移）
- `rfd`（原生文件对话框；Linux 优先 `xdg-portal` feature，减少 GTK3 构建依赖）
- `fontdb`（系统字体探测）
- 新增 `src/gui/`：`mod.rs`（窗口/状态机 + `Action` 分发）、`form.rs`（参数表单）、`preview.rs`（预览绘制）、`fonts.rs`（egui 字体注册）
- 新增 `src/style.rs`（共享样式常量）
- `src/main.rs`：`config` 参数改为 `Option<String>`，按第三节第 1 条的规则分流

**平台构建依赖（需在 README 注明）**：Linux 需要 OpenGL 运行时与 xkbcommon/wayland 相关库；选 GTK3 版 `rfd` 时还需 `libgtk-3-dev` 与 `xdg-desktop-portal`。这是"无 WebView 依赖"之外的真实成本。

## 九、打包形态

- 单 exe：无参数开 GUI，带参数走 CLI（判定规则见第三节第 1 条）。
- Windows release 使用 `windows_subsystem="windows"`：双击启动 GUI 不弹控制台；带参数启动时通过 `AttachConsole(ATTACH_PARENT_PROCESS)` 附着父控制台并按需重绑 `CONOUT$`/`CONIN$`，命令行输出与 `--dump-geometry` 重定向仍可用。exe 通过 `build.rs` + `winresource` 内嵌 `.ico` 与版本信息；首次启动自动探测系统字体填入配置；最近配置存放于 `%APPDATA%\zitie\`。

## 十、分阶段实施（前置门禁 G1/G2 通过后）

0. **核心重构（可独立提交、CLI 可回归）**：`Metrics` + `build_pdf` + `detect_missing` + `config` derive 补齐 + `style.rs` + `--dump-geometry`；同时把 `render` 里的 `eprintln!` 收敛为 `warnings`。
1. 依赖落地与门禁验证：`gui` feature、最小 eframe 空窗口、跨平台构建确认、`--no-default-features` 通过。
2. 参数表单 + 导出（无预览），含空状态与错误就地显示；`Action` 分发骨架在这一步定型。
3. 实时预览（整页网格/标题/页码）+ 缺字叠加层。
4. 配置读写、字体选择与 ttc 回退、脏状态确认、打包。

## 十一、验证方式

**自动化**

- `cargo build --offline`（仅当 G1 判定为可离线）与 `cargo clippy --all-targets` 通过；`cargo build --no-default-features` 通过（证明核心与 UI 解耦）。
- CLI 回归：`zitie test.toml` 生成结果与改动前逐字节比对（或比对 `--dump-geometry` 输出的 JSON）。
- 几何一致性断言：同一 `Config` 下 `metrics()` 与预览侧使用的几何完全一致；单元格数、页数、每页行列与 `Summary` 一致。
- 纯函数单测：`pack_rows` / `page_count` / `metrics` / hex↔rgb 的边界用例。

**手动**

- 改参数看预览是否即时刷新；导出 PDF 与预览版式（格子位置/标题/页码/末行留白）一致。
- 缺字格出现红框、状态栏告警，`on_missing=error` 时导出被阻止。
- 多页翻页、缩放切换、脏状态关窗确认。
- ttc 字体（`index > 0`）走回退路径且提示可见。
- 首次启动（无配置）走空状态，无错误弹窗。

## 十二、非目标

- 不做竖排、拼音格/四线格、笔顺动画、模板市场。
- 不做 PDF 内嵌入点阵化预览（即不通过 PDF 渲染器做预览）。
- 本轮不提供"无控制台 GUI"，不做多语言界面。

## 十三、风险与回退

| 风险 | 影响 | 回退 |
|---|---|---|
| crates.io 不可达 / 依赖树过大（G1） | GUI 无法构建 | `gui` feature 默认关闭，CLI 保持可离线构建；必要时挂起 GUI |
| egui 字体度量与 PDF 居中不一致 | 预览与成品有细微偏移 | 以 PDF 为准并在界面注明；居中改用包围盒近似 |
| ttc 多 face 预览取错 | 预览字形不对 | 回退系统 CJK 字体 + 明确提示 |
| 写 TOML 丢注释 | 用户配置被降级 | 默认"另存为"，覆盖前二次确认 |
| 预览/PDF 几何漂移（G2） | 用户按预览校对失真 | 共用 `Metrics` + `--dump-geometry` 回归断言 |
