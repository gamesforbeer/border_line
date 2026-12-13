// --------------------------------------------------------------------------------------------------------------------
// Cross-section profiles: h(u) across a moulding, sampled into the table the shader reads.
//
// u runs 0..1 across the width (left of travel; the outside of a frame), h is height in units of the width.

use crate::document::ProfileSpec;

/// Samples per profile in the GPU table.
pub const PROFILE_SAMPLES: usize = 256;

/// Steep edges are clamped to this slope so normals stay finite.
const MAX_SLOPE: f32 = 24.0;

/// A profile sampled for the GPU: (height, slope) pairs at evenly spaced u.
#[derive(Clone, PartialEq)]
pub struct ProfileTable {
    pub samples: Vec<[f32; 2]>,
    pub max_height: f32,
}

impl std::fmt::Debug for ProfileTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ProfileTable({} samples, max_height {:.3})", self.samples.len(), self.max_height)
    }
}

impl ProfileTable {
    /// Samples h at PROFILE_SAMPLES points; slope comes from a central difference on h itself.
    pub fn from_fn(h: impl Fn(f32) -> f32) -> Self {
        let eps = 0.25 / PROFILE_SAMPLES as f32;
        let samples: Vec<[f32; 2]> = (0..PROFILE_SAMPLES)
            .map(|i| {
                let u = i as f32 / (PROFILE_SAMPLES - 1) as f32;
                let (lo, hi) = ((u - eps).max(0.0), (u + eps).min(1.0));
                let slope = (h(hi) - h(lo)) / (hi - lo);
                [h(u), slope.clamp(-MAX_SLOPE, MAX_SLOPE)]
            })
            .collect();
        let max_height = samples.iter().map(|s| s[0]).fold(0.0f32, f32::max);
        Self { samples, max_height }
    }

    /// Height at u by linear interpolation, as the shader reads it.
    pub fn height_at(&self, u: f32) -> f32 {
        let x = u.clamp(0.0, 1.0) * (PROFILE_SAMPLES - 1) as f32;
        let i = (x.floor() as usize).min(PROFILE_SAMPLES - 2);
        let t = x - i as f32;
        self.samples[i][0] * (1.0 - t) + self.samples[i + 1][0] * t
    }
}

/// Evaluates a user profile; points must already be sorted by u and there must be at least two.
fn eval_points(points: &[[f32; 2]], smooth: bool, u: f32) -> f32 {
    let last = points.len() - 1;
    if u <= points[0][0] {
        return points[0][1];
    }
    if u >= points[last][0] {
        return points[last][1];
    }
    let i = points.windows(2).position(|w| u <= w[1][0]).unwrap_or(last - 1);
    let ([u0, h0], [u1, h1]) = (points[i], points[i + 1]);
    let span = (u1 - u0).max(1e-6);
    let t = (u - u0) / span;
    if !smooth {
        return h0 + (h1 - h0) * t;
    }
    // Cubic Hermite with Catmull-Rom tangents, built on u so the curve stays a function of u.
    let tangent = |k: usize| -> f32 {
        let (a, b) = (points[k.saturating_sub(1)], points[(k + 1).min(last)]);
        if (b[0] - a[0]).abs() < 1e-6 { 0.0 } else { (b[1] - a[1]) / (b[0] - a[0]) }
    };
    let (m0, m1) = (tangent(i) * span, tangent(i + 1) * span);
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * h0 + (t3 - 2.0 * t2 + t) * m0 + (-2.0 * t3 + 3.0 * t2) * h1 + (t3 - t2) * m1
}

/// Samples a user profile spec. Errors name what is wrong so the UI can show it.
pub fn table_from_spec(spec: &ProfileSpec) -> Result<ProfileTable, String> {
    if spec.points.len() < 2 {
        return Err("a profile needs at least two points".into());
    }
    if spec.points.iter().flatten().any(|v| !v.is_finite()) {
        return Err("profile points must be finite numbers".into());
    }
    let mut points = spec.points.clone();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]));
    Ok(ProfileTable::from_fn(|u| eval_points(&points, spec.smooth, u).max(0.0)))
}

// --------------------------------------------------------------------------------------------------------------------
// Built-in profiles

/// Height of a circle of radius r centred at c on the baseline; zero outside it.
fn bead(u: f32, c: f32, r: f32) -> f32 {
    (r * r - (u - c) * (u - c)).max(0.0).sqrt()
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Radius from the centre line, for the profiles meant to be revolved into knobs.
fn radial(u: f32) -> f32 {
    (2.0 * u - 1.0).abs()
}

fn round(u: f32) -> f32 {
    bead(u, 0.5, 0.5)
}

fn flat(u: f32) -> f32 {
    0.05 * smoothstep(0.0, 0.06, u) * smoothstep(1.0, 0.94, u)
}

fn ridge(u: f32) -> f32 {
    0.22 * (1.0 - radial(u))
}

fn rim_flat(u: f32) -> f32 {
    let face = if (0.12..=0.88).contains(&u) { 0.045 } else { 0.0 };
    bead(u, 0.09, 0.09).max(bead(u, 0.91, 0.09)).max(face)
}

fn reeded(u: f32) -> f32 {
    let r = 1.0 / 6.0;
    bead(u, r, r).max(bead(u, 0.5, r)).max(bead(u, 1.0 - r, r))
}

fn picture_frame(u: f32) -> f32 {
    // Outer lip, cove, raised ogee, flat ornament band (0.55..0.85), inner sight bead.
    let lip = 0.10 + bead(u, 0.07, 0.07) * 1.2;
    let cove = 0.10 + 0.05 * (1.0 - ((u - 0.14) / 0.14 * std::f32::consts::PI).sin().max(0.0));
    let ogee = 0.10 + 0.10 * smoothstep(0.28, 0.42, u) * (1.0 - smoothstep(0.44, 0.55, u)) + 0.02;
    let band = 0.08;
    let sight = 0.06 + bead(u, 0.92, 0.06) * 1.1;
    let h = match u {
        x if x < 0.14 => lip,
        x if x < 0.28 => cove,
        x if x < 0.55 => ogee.max(band),
        x if x < 0.86 => band,
        _ => sight.max(band * (1.0 - smoothstep(0.86, 0.98, u))),
    };
    h * smoothstep(0.0, 0.015, u) * smoothstep(1.0, 0.985, u)
}

fn cornice(u: f32) -> f32 {
    // Stepped architectural moulding: lip, fillet, cyma, fillet, astragal, cove.
    let h = match u {
        x if x < 0.12 => 0.30 + bead(x, 0.06, 0.06),
        x if x < 0.18 => 0.30,
        x if x < 0.45 => 0.16 + 0.14 * (0.5 + 0.5 * ((x - 0.18) / 0.27 * std::f32::consts::PI).cos()),
        x if x < 0.52 => 0.16,
        x if x < 0.62 => 0.12 + bead(x, 0.57, 0.05),
        x => 0.02 + 0.10 * ((1.0 - x) / 0.38).powi(2),
    };
    h * smoothstep(0.0, 0.01, u)
}

fn ogee(u: f32) -> f32 {
    (0.04 + 0.22 * (0.5 + 0.5 * (u * std::f32::consts::PI).cos())) * smoothstep(0.0, 0.03, u) * smoothstep(1.0, 0.97, u)
}

fn cove(u: f32) -> f32 {
    (0.02 + 0.26 * (1.0 - u).powi(2)) * smoothstep(0.0, 0.03, u) * smoothstep(1.0, 0.97, u)
}

fn collar(u: f32) -> f32 {
    0.45 * (1.0 - radial(u).powi(6)).max(0.0).powf(1.0 / 6.0)
}

fn dome(u: f32) -> f32 {
    0.22 * (1.0 - radial(u).powi(2))
}

fn flared(u: f32) -> f32 {
    // A sphere sitting on a concave skirt that flares out to the rim.
    let r = radial(u);
    if r < 0.5 { 0.18 + bead(r, 0.0, 0.5) * 0.9 } else { 0.18 * ((1.0 - r) / 0.5).powi(2) }
}

/// A built-in profile: name, what it is for, and h(u).
pub type BuiltinProfile = (&'static str, &'static str, fn(f32) -> f32);

/// Every built-in profile.
pub const BUILTIN_PROFILES: &[BuiltinProfile] = &[
    ("round", "Semicircle: pipes, rods, beads, spheres when revolved", round),
    ("flat", "Flat strap with eased edges", flat),
    ("ridge", "Straight bevels to a central arris", ridge),
    ("rim_flat", "Round rims either side of a sunken flat face; put filigree on 0.2..0.8", rim_flat),
    ("reeded", "Three round reeds side by side", reeded),
    ("picture_frame", "Lip, cove, ogee, flat band (0.55..0.85) and sight bead; u = 0 outside", picture_frame),
    ("cornice", "Stepped architectural moulding, high side at u = 0", cornice),
    ("ogee", "S curve falling from u = 0 to u = 1", ogee),
    ("cove", "Concave scoop rising towards u = 0", cove),
    ("collar", "Squared-off round, for collars and bands", collar),
    ("dome", "Low dome, for bosses", dome),
    ("flared", "Sphere on a flared skirt, revolved into a knob", flared),
];

pub fn builtin_profile(name: &str) -> Option<ProfileTable> {
    BUILTIN_PROFILES.iter().find(|(n, _, _)| *n == name).map(|(_, _, f)| ProfileTable::from_fn(f))
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_is_a_true_semicircle() {
        let table = builtin_profile("round").unwrap();
        assert_eq!(table.samples.len(), PROFILE_SAMPLES);
        assert!((table.max_height - 0.5).abs() < 0.01);
        assert!(table.height_at(0.5) > 0.49);
        assert!(table.height_at(0.0) < 0.05);
        let mid = PROFILE_SAMPLES / 2;
        assert!(table.samples[mid / 2][1] > 0.0, "rising on the left");
        assert!(table.samples[mid + mid / 2][1] < 0.0, "falling on the right");
    }

    #[test]
    fn every_builtin_is_finite_and_non_negative() {
        for (name, _, _) in BUILTIN_PROFILES {
            let table = builtin_profile(name).unwrap();
            assert!(table.samples.iter().flatten().all(|v| v.is_finite()), "{name} has a non-finite sample");
            assert!(table.samples.iter().all(|s| s[0] >= 0.0), "{name} dips below the baseline");
            assert!(table.max_height > 0.0, "{name} is flat");
        }
    }

    #[test]
    fn linear_points_interpolate_and_sort() {
        let spec = ProfileSpec { points: vec![[1.0, 0.0], [0.0, 0.0], [0.5, 0.2]], smooth: false };
        let table = table_from_spec(&spec).unwrap();
        assert!((table.height_at(0.25) - 0.1).abs() < 0.005);
        assert!((table.max_height - 0.2).abs() < 0.005);
    }

    #[test]
    fn smooth_points_pass_through_their_points() {
        let spec = ProfileSpec { points: vec![[0.0, 0.0], [0.3, 0.2], [0.7, 0.1], [1.0, 0.0]], smooth: true };
        let table = table_from_spec(&spec).unwrap();
        assert!((table.height_at(0.3) - 0.2).abs() < 0.01);
        assert!((table.height_at(0.7) - 0.1).abs() < 0.01);
    }

    #[test]
    fn bad_specs_are_errors() {
        assert!(table_from_spec(&ProfileSpec { points: vec![[0.0, 0.0]], smooth: false }).is_err());
        assert!(table_from_spec(&ProfileSpec { points: vec![[0.0, f32::NAN], [1.0, 0.0]], smooth: false }).is_err());
    }
}
