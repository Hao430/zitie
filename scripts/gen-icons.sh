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

# 生成多尺寸 ICO（PNG 压缩条目，Vista+ 支持），供 Windows 可执行文件资源使用
python3 - <<'PY'
import pathlib
import struct

sizes = [16, 32, 48, 64, 128, 256]
images = []
for size in sizes:
    data = pathlib.Path(f"assets/icons/hicolor/{size}x{size}/apps/zitie.png").read_bytes()
    images.append((size, data))

header = struct.pack("<HHH", 0, 1, len(images))
offset = 6 + 16 * len(images)
entries = []
blobs = []
for size, data in images:
    dimension = 0 if size >= 256 else size
    entries.append(
        struct.pack(
            "<BBBBHHII",
            dimension,
            dimension,
            0,
            0,
            1,
            32,
            len(data),
            offset,
        )
    )
    blobs.append(data)
    offset += len(data)

pathlib.Path("assets/icons/zitie.ico").write_bytes(header + b"".join(entries) + b"".join(blobs))
PY

echo "已生成图标：PNG 16/32/48/64/128/256、$RAW 与 assets/icons/zitie.ico"
