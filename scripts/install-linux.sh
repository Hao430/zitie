#!/usr/bin/env bash
# 用户级安装到 ${PREFIX:-$HOME/.local}：可执行文件、多尺寸图标与 .desktop 入口。
# 先用 `cargo build --release` 构建，或用 ZITIE_BIN 指定二进制路径。
set -euo pipefail
cd "$(dirname "$0")/.."

PREFIX="${PREFIX:-$HOME/.local}"
BIN="${ZITIE_BIN:-target/release/zitie}"

if [[ ! -x "$BIN" ]]; then
    echo "未找到可执行文件：$BIN" >&2
    echo "请先运行 cargo build --release，或用 ZITIE_BIN 指定路径。" >&2
    exit 1
fi

install -Dm755 "$BIN" "$PREFIX/bin/zitie"
for size in 16 32 48 64 128 256; do
    install -Dm644 "assets/icons/hicolor/${size}x${size}/apps/zitie.png" \
        "$PREFIX/share/icons/hicolor/${size}x${size}/apps/zitie.png"
done
install -Dm644 packaging/linux/zitie.desktop "$PREFIX/share/applications/zitie.desktop"

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$PREFIX/share/applications" >/dev/null 2>&1 || true
fi

echo "已安装到 $PREFIX："
echo "  可执行文件：$PREFIX/bin/zitie"
echo "  桌面入口：  $PREFIX/share/applications/zitie.desktop"
echo "  图标：      $PREFIX/share/icons/hicolor/*/apps/zitie.png"
if [[ ":$PATH:" != *":$PREFIX/bin:"* ]]; then
    echo "提示：$PREFIX/bin 不在 PATH 中，桌面入口可能需要把该目录加入 PATH。"
fi
