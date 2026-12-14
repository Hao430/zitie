# zitie · 字帖工坊

生成中文练字字帖 PDF。提供命令行与图形界面两种用法：不带任何参数启动图形界面，带配置文件参数仍走命令行。

支持田字格 / 米字格 / 方格 / 线本，描红 / 范红 / 实心三种练习模式，以及字体缺字检测。

## 构建

```bash
cargo build --release          # 含图形界面（默认启用 gui feature）
cargo build --release --no-default-features   # 只编命令行，不依赖任何 GUI 库
```

首次构建需要能访问 crates 源（依赖较多）。

### 平台运行依赖

- **Linux**：需要 OpenGL 运行时（Mesa 即可）与 `libxkbcommon-x11`（X11 后端）或 wayland 相关库；文件对话框走 `xdg-desktop-portal`（`rfd` 的 `xdg-portal` 后端，不需要 GTK 开发包）。
  - Ubuntu/Debian 可安装：`libxkbcommon-x11-0`、`libgl1`、`xdg-desktop-portal`
- **Windows / macOS**：使用系统自带图形栈，无额外依赖。

## 命令行用法

```bash
zitie 配置.toml                 # 生成 PDF
zitie 配置.toml -o 输出.pdf     # 覆盖输出路径
zitie --dump-geometry 配置.toml # 只打印页面几何与排版统计（JSON），不生成 PDF
```

`--dump-geometry` 用于回归预览与 PDF 的几何一致性，不需要字体文件即可运行。

## 图形界面用法

```bash
zitie
```

- 左侧参数面板调整内容、字体、版式、练习模式与颜色，右侧实时预览。
- 顶栏可打开/保存 TOML 配置、导出 PDF（后台线程生成，不阻塞界面）。
- 缺字会以朱红虚线框标出（可由"缺字标注"开关关闭），状态栏显示缺字数量；`on_missing = "error"` 时导出会被阻止。
- 预览与 PDF 共用同一份页面几何，版式一致；字体渲染细节以 PDF 为准。

配置字段说明见 [`zitie.example.toml`](zitie.example.toml)。

## 测试

```bash
cargo test
cargo clippy --all-targets
```

测试覆盖排版纯函数、页面几何、网格图元与 `--dump-geometry` 的一致性断言。
