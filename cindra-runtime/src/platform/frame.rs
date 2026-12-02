//! One frame's `softbuffer` buffer, as a [`Surface`].

use std::num::NonZeroU32;
use std::sync::Arc;

use softbuffer::{Buffer, Rect as DamageRect};
use winit::window::Window;

use crate::render::Surface;
use crate::ui::IRect;

/// A buffer borrowed from the window for the length of one paint.
pub(super) struct Frame<'a> {
    /// `None` once it has been presented, which consumes it.
    buffer: Option<Buffer<'a, Arc<Window>, Arc<Window>>>,
    width: u32,
    height: u32,
}

impl<'a> Frame<'a> {
    pub(super) fn new(buffer: Buffer<'a, Arc<Window>, Arc<Window>>, size: (u32, u32)) -> Self {
        Self {
            buffer: Some(buffer),
            width: size.0,
            height: size.1,
        }
    }
}

impl Surface for Frame<'_> {
    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    fn age(&self) -> u8 {
        self.buffer.as_ref().map_or(0, Buffer::age)
    }

    fn pixels(&mut self) -> &mut [u32] {
        self.buffer
            .as_mut()
            .expect("pixels are read before the frame is presented")
    }

    fn present(&mut self, damage: IRect) {
        let Some(buffer) = self.buffer.take() else {
            return;
        };
        let (Some(width), Some(height)) = (
            NonZeroU32::new(damage.width().max(0) as u32),
            NonZeroU32::new(damage.height().max(0) as u32),
        ) else {
            return; // nothing to show
        };
        let rect = DamageRect {
            x: damage.x0.max(0) as u32,
            y: damage.y0.max(0) as u32,
            width,
            height,
        };
        if let Err(error) = buffer.present_with_damage(&[rect]) {
            eprintln!("cindra: could not present a frame: {error}");
        }
    }
}
