#![recursion_limit = "256"]
//! Common windowed and offscreen terminal renderer.
mod emoji;
mod executor;
pub use executor::block_on;
mod font;
mod fontconfig;
pub use font::prewarm_fonts;
mod gpu;
pub mod i18n;
mod images;
mod upload;
pub use upload::UploadMode;
pub mod motion;
mod screen;

pub use gpu::{Decoration, FrameStats, Mode, Renderer, read_bgra};
pub const CELL_WIDTH: u32 = 10;
pub const CELL_HEIGHT: u32 = 22;

#[cfg(test)]
mod motion_gpu_test;
pub use screen::{
    Rect,
    patch::{Blit, Presented},
};
pub mod config;
mod pipeline;
pub mod theme;
pub use pipeline::Pipeline;

/// Physical terminal cell dimensions. Window chrome always uses the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellSize(u32);

impl Default for CellSize {
    fn default() -> Self {
        Self(CELL_WIDTH)
    }
}

impl CellSize {
    pub fn zoom(self, steps: i32) -> Self {
        Self(self.0.saturating_add_signed(steps).clamp(6, 24))
    }
    pub fn width(self) -> u32 {
        self.0
    }
    pub fn height(self) -> u32 {
        (self.0 * CELL_HEIGHT + CELL_WIDTH / 2) / CELL_WIDTH
    }
    pub(crate) fn stride(self) -> u32 {
        (2 * self.0).next_multiple_of(4)
    }
}
