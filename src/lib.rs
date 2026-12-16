//! zitie 核心库：配置、排版、几何与 PDF 生成。
//!
//! 依赖方向：`config` ← `layout` ← `geometry` ← `render` ← 外壳（CLI / GUI）。
//! 核心模块不依赖任何 UI 库、不做 IO、不打印，便于单测与 GUI 复用。

pub mod config;
pub mod font;
pub mod geometry;
pub mod layout;
pub mod render;
pub mod style;

#[cfg(test)]
mod test_support;

#[cfg(feature = "gui")]
pub mod gui;
