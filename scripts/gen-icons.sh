#!/usr/bin/env bash
# 从 assets/icons/zitie.svg 生成各尺寸 PNG 与窗口图标用的 128x128 RGBA 原始像素。
# 依赖：ffmpeg（需带 librsvg 解码器，本机已确认可用）。
set -euo pipefail
cd "$(dirname "$0")/.."

SVG="assets/icons/zitie.svg"
RAW="assets/icons/zitie-128.rgba"

FFMPEG=(ffmpeg -hide_banner -loglevel error -y -i "$SVG")

for size in 16 32 48 64 128 256; do
    dir="assets/icons/hicolor/${size}x${size}/apps"
    mkdir -p "$dir"
    "${FFMPEG[@]}" -vf "scale=${size}:${size}:flags=lanczos" -frames:v 1 "$dir/zitie.png"
done

# 生成 128x128 RGBA 原始像素，供 egui IconData 直接使用（免运行时解码依赖）
"${FFMPEG[@]}" -vf "scale=128:128:flags=lanczos" -frames:v 1 -f rawvideo -pix_fmt rgba "$RAW"

echo "已生成图标：PNG 16/32/48/64/128/256 与 $RAW"
