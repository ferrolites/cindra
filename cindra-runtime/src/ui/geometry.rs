//! Integer pixel rectangles (half-open: x0..x1, y0..y1).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl IRect {
    pub const fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self { x0, y0, x1, y1 }
    }

    pub const fn width(&self) -> i32 {
        self.x1 - self.x0
    }

    pub const fn height(&self) -> i32 {
        self.y1 - self.y0
    }

    pub const fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    pub const fn area(&self) -> u64 {
        if self.is_empty() {
            0
        } else {
            self.width() as u64 * self.height() as u64
        }
    }

    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x < self.x1 && y >= self.y0 && y < self.y1
    }

    /// Overlap of two rects; `None` when they do not overlap.
    pub fn intersect(&self, o: &IRect) -> Option<IRect> {
        let r = IRect::new(
            self.x0.max(o.x0),
            self.y0.max(o.y0),
            self.x1.min(o.x1),
            self.y1.min(o.y1),
        );
        (!r.is_empty()).then_some(r)
    }

    pub fn intersects(&self, o: &IRect) -> bool {
        self.intersect(o).is_some()
    }

    /// Bounding box of both rects. Empty rects are ignored.
    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        IRect::new(
            self.x0.min(o.x0),
            self.y0.min(o.y0),
            self.x1.max(o.x1),
            self.y1.max(o.y1),
        )
    }

    /// Grow by `n` pixels on every side.
    pub const fn expand(&self, n: i32) -> IRect {
        IRect::new(self.x0 - n, self.y0 - n, self.x1 + n, self.y1 + n)
    }

    /// The pixels this covers once multiplied by `factor`, rounded outwards.
    pub fn scaled(&self, factor: f32) -> IRect {
        let down = |n: i32| (n as f32 * factor).floor() as i32;
        let up = |n: i32| (n as f32 * factor).ceil() as i32;
        IRect::new(down(self.x0), down(self.y0), up(self.x1), up(self.y1))
    }

    /// Clip to `bounds`; `None` when nothing remains.
    pub fn clip(&self, bounds: &IRect) -> Option<IRect> {
        self.intersect(bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersect_and_union() {
        let a = IRect::new(0, 0, 10, 10);
        let b = IRect::new(5, 5, 20, 20);
        assert_eq!(a.intersect(&b), Some(IRect::new(5, 5, 10, 10)));
        assert_eq!(a.union(&b), IRect::new(0, 0, 20, 20));
        // Touching edges do not overlap (half-open).
        assert_eq!(a.intersect(&IRect::new(10, 0, 20, 10)), None);
        // Empty rects vanish from a union.
        assert_eq!(a.union(&IRect::default()), a);
        assert_eq!(IRect::default().union(&b), b);
    }

    #[test]
    fn expand_and_clip() {
        let r = IRect::new(1, 1, 5, 5).expand(2);
        assert_eq!(r, IRect::new(-1, -1, 7, 7));
        assert_eq!(
            r.clip(&IRect::new(0, 0, 6, 100)),
            Some(IRect::new(0, 0, 6, 7))
        );
        assert_eq!(r.clip(&IRect::new(50, 50, 60, 60)), None);
    }
}
