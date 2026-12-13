// --------------------------------------------------------------------------------------------------------------------
// Small 2D vector maths for document space (pixels at zoom 1, y down).

use std::ops::{Add, Mul, Neg, Sub};

/// A point or direction in document space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Vec2 = Vec2 { x: 0.0, y: 0.0 };

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn from_arr(a: [f32; 2]) -> Self {
        Self::new(a[0], a[1])
    }

    pub fn arr(self) -> [f32; 2] {
        [self.x, self.y]
    }

    pub fn dot(self, o: Vec2) -> f32 {
        self.x * o.x + self.y * o.y
    }

    /// z of the 3D cross product; positive when o is clockwise of self on a y-down screen.
    pub fn cross(self, o: Vec2) -> f32 {
        self.x * o.y - self.y * o.x
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// Unit vector, or None for a degenerate (near zero) vector.
    pub fn normalized(self) -> Option<Vec2> {
        let len = self.length();
        (len > 1e-6).then(|| self * (1.0 / len))
    }

    /// Rotated +90 degrees: on a y-down screen this is the right-hand side of travel.
    pub fn perp(self) -> Vec2 {
        Vec2::new(-self.y, self.x)
    }

    pub fn min(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x.min(o.x), self.y.min(o.y))
    }

    pub fn max(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x.max(o.x), self.y.max(o.y))
    }
}

impl Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
}

impl Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

impl Neg for Vec2 {
    type Output = Vec2;
    fn neg(self) -> Vec2 {
        Vec2::new(-self.x, -self.y)
    }
}

/// Distance from p to the segment a..b.
pub fn dist_to_segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let len2 = ab.dot(ab);
    let t = if len2 > 1e-12 { ((p - a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (p - (a + ab * t)).length()
}

/// Intersection of the lines p + t*d and q + s*e, None when parallel.
pub fn line_intersect(p: Vec2, d: Vec2, q: Vec2, e: Vec2) -> Option<Vec2> {
    let denom = d.cross(e);
    if denom.abs() < 1e-9 {
        return None;
    }
    let t = (q - p).cross(e) / denom;
    Some(p + d * t)
}

/// Axis aligned box, min inclusive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb {
    pub fn empty() -> Self {
        Self { min: Vec2::new(f32::MAX, f32::MAX), max: Vec2::new(f32::MIN, f32::MIN) }
    }

    pub fn from_rect(rect: [f32; 4]) -> Self {
        let a = Vec2::new(rect[0], rect[1]);
        let b = Vec2::new(rect[0] + rect[2], rect[1] + rect[3]);
        Self { min: a.min(b), max: a.max(b) }
    }

    pub fn include(&mut self, p: Vec2) {
        self.min = self.min.min(p);
        self.max = self.max.max(p);
    }

    pub fn grown(self, by: f32) -> Self {
        Self { min: self.min - Vec2::new(by, by), max: self.max + Vec2::new(by, by) }
    }

    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.y >= self.min.y && p.x <= self.max.x && p.y <= self.max.y
    }

    pub fn is_valid(&self) -> bool {
        self.min.x <= self.max.x && self.min.y <= self.max.y
    }
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_distance_clamps_to_ends() {
        let a = Vec2::new(0.0, 0.0);
        let b = Vec2::new(10.0, 0.0);
        assert!((dist_to_segment(Vec2::new(5.0, 3.0), a, b) - 3.0).abs() < 1e-5);
        assert!((dist_to_segment(Vec2::new(13.0, 4.0), a, b) - 5.0).abs() < 1e-5);
    }

    #[test]
    fn lines_intersect_and_parallels_do_not() {
        let hit = line_intersect(Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(3.0, -2.0), Vec2::new(0.0, 1.0));
        assert_eq!(hit, Some(Vec2::new(3.0, 0.0)));
        assert!(line_intersect(Vec2::ZERO, Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0), Vec2::new(2.0, 0.0)).is_none());
    }

    #[test]
    fn perp_is_right_hand_on_y_down_screen() {
        // Travelling right (+x), the right-hand side on a y-down screen is +y (down).
        assert_eq!(Vec2::new(1.0, 0.0).perp(), Vec2::new(-0.0, 1.0));
    }
}
