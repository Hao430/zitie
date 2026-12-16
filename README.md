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
- **Windows**：使用系统自带图形栈与文件对话框，无额外运行依赖；直接使用 release 的 `zitie.exe`。
- **macOS**：使用系统自带图形栈，无额外依赖。

### Windows 构建与使用

在 Windows 上（PowerShell / cmd）或 GitHub Actions（见 `.github/workflows/windows.yml`）：

```powershell
cargo build --release
# 产物：target\release\zitie.exe
```

从 Linux 交叉编译（需要 `mingw-w64` 的链接器与 `windres`）：

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# 产物：target/x86_64-pc-windows-gnu/release/zitie.exe
```

Windows 版特性：

- release 为 GUI 子系统，双击启动不弹黑色控制台；带参数从命令行启动时会附着到父控制台输出，`>` 重定向保持有效。
- 首次启动自动探测系统中文（或任意可用）字体填入字体路径，可直接输入文字预览与导出；也可手动选择 `.ttf/.otf/.ttc`。
- 最近配置保存在 `%APPDATA%\zitie\recent-configs.txt`。
- 可执行文件内嵌 `assets/icons/zitie.ico` 图标与版本信息（由 `build.rs` 通过 `winresource` 生成，需要 `rc.exe` 或 `windres`）。
- 测试会自动扫描 `%WINDIR%\Fonts` 等目录（也支持 `ZITIE_TEST_FONT` 指定字体）。

### Linux 桌面安装

先构建 release，再用户级安装（默认安装到 `~/.local`，不会修改系统目录）：

```bash
cargo build --release
scripts/install-linux.sh
```

也可以用 `PREFIX=/custom/prefix` 指定安装前缀，或用 `ZITIE_BIN=path/to/zitie` 指定二进制。脚本会安装：

- `bin/zitie`
- `share/applications/zitie.desktop`（应用菜单入口「字帖工坊」）
- `share/icons/hicolor/{16,32,48,64,128,256}x.../apps/zitie.png`

若 `~/.local/bin` 不在 `PATH` 中，桌面入口可能找不到 `zitie`，请把它加入 `PATH`。

### 应用图标

- 矢量母版：`assets/icons/zitie.svg`（线本与笔主题）
- 多尺寸 PNG 与 128×128 RGBA 窗口图标由脚本生成：

```bash
scripts/gen-icons.sh   # 需要带 librsvg 解码器的 ffmpeg
```

窗口图标通过 `include_bytes!` 嵌入，不依赖运行时图片解码库。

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
scripts/check.sh      # fmt --check + clippy -D warnings + 两种特性组合的测试
scripts/coverage.sh   # 覆盖率门槛：全项目（含 GUI）行覆盖率 >= 90%
```

单独运行：

```bash
cargo test                    # 默认启用 GUI
cargo test --no-default-features
cargo clippy --all-targets --all-features -- -D warnings
```

说明：

- 测试不捆绑字体夹具，会从系统字体目录查找字体（或读取 `ZITIE_TEST_FONT` 指定的字体文件）；找不到字体时相关 PDF/字体用例会跳过，覆盖率也会下降。
- `scripts/coverage.sh` 需要预先安装 `llvm-tools-preview` 组件与 `cargo-llvm-cov`；报告输出到 `target/coverage/lcov.info`，同时也可用 `cargo llvm-cov --html` 查看明细。
- 测试覆盖配置校验、排版/几何/颜色纯函数、PDF 生成与缺字策略、CLI 端到端、GUI 状态与无头 egui 渲染、图标资源一致性。
