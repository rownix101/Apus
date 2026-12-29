#![recursion_limit = "256"]
//! Common windowed and offscreen terminal renderer.
mod font;
mod gpu;
mod upload;
pub use upload::UploadMode;
pub mod motion;
mod screen;

pub use gpu::{FrameStats, Mode, Renderer};
pub const CELL_WIDTH: u32 = 10;
pub const CELL_HEIGHT: u32 = 22;

#[cfg(test)]
mod motion_gpu_test;
pub use screen::Rect;
mod pipeline;
pub mod theme;
pub use pipeline::Pipeline;
