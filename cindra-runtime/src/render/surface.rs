//! The one seam between painting and the screen.

use crate::ui::IRect;

/// Somewhere to put finished pixels.
///
/// Painting needs memory to write into and a way to say "this part is ready".
/// A window provides that over `softbuffer`; tests provide it over a plain
/// `Vec<u32>`, so painting can be checked without a window.
pub trait Surface {
    /// Width and height in pixels.
    fn size(&self) -> (u32, u32);

    /// How many frames old the buffer is. Only 1 means it still holds the
    /// previous frame; anything else means the whole window must be repainted.
    fn age(&self) -> u8;

    /// The pixels, row after row, `size().0` to a row, as `0x00RRGGBB`.
    fn pixels(&mut self) -> &mut [u32];

    /// Tells the screen that `damage` holds a finished frame.
    fn present(&mut self, damage: IRect);
}
