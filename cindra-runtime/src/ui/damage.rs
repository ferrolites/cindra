//! Dirty-rect accumulation.

use super::geometry::IRect;

/// Pixels added around the damage rect to cover anti-aliasing fringes.
pub const DAMAGE_PAD: i32 = 2;

#[derive(Default)]
pub struct Damage {
    rect: Option<IRect>,
}

impl Damage {
    pub fn add(&mut self, r: IRect) {
        if r.is_empty() {
            return;
        }
        self.rect = Some(match self.rect {
            Some(d) => d.union(&r),
            None => r,
        });
    }

    pub fn is_empty(&self) -> bool {
        self.rect.is_none()
    }

    /// Take the accumulated damage: the union, expanded by [`DAMAGE_PAD`] and
    /// clipped to the window. Always clears the accumulator.
    pub fn take(&mut self, window: (u32, u32)) -> Option<IRect> {
        let r = self.rect.take()?;
        r.expand(DAMAGE_PAD)
            .clip(&IRect::new(0, 0, window.0 as i32, window.1 as i32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn union_expand_clip() {
        let mut d = Damage::default();
        assert!(d.is_empty());
        d.add(IRect::new(10, 10, 20, 20));
        d.add(IRect::new(30, 5, 40, 15));
        d.add(IRect::default()); // ignored
        assert_eq!(d.take((100, 100)), Some(IRect::new(8, 3, 42, 22)));
        assert!(d.is_empty());
        assert_eq!(d.take((100, 100)), None);
    }

    #[test]
    fn clipped_to_window() {
        let mut d = Damage::default();
        d.add(IRect::new(-5, 90, 50, 120));
        assert_eq!(d.take((100, 100)), Some(IRect::new(0, 88, 52, 100)));
    }

    #[test]
    fn fully_offscreen_is_none() {
        let mut d = Damage::default();
        d.add(IRect::new(200, 200, 210, 210));
        assert_eq!(d.take((100, 100)), None);
    }
}
