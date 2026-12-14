// --------------------------------------------------------------------------------------------------------------------
// Flattens a Document into the primitive list the shader draws: one quad per panel, knob or straight rail run.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};

use crate::document::{Caps, Document, Element, Frame, Knob, Light, Ornament, Panel, Rail};
use crate::geom::{dist_to_segment, line_intersect, Aabb, Vec2};
use crate::images::{ImageStore, RgbaImage};
use crate::library;
use crate::profile::ProfileTable;

pub const KIND_PANEL: u32 = 0;
pub const KIND_RAIL: u32 = 1;
pub const KIND_KNOB: u32 = 2;

pub const FLAG_ROUND_START: u32 = 1;
pub const FLAG_ROUND_END: u32 = 2;
pub const FLAG_FLIP: u32 = 4;
pub const FLAG_IMAGE: u32 = 8;
/// The start (or end) meets another run: clip hard on the mitre so neighbours tile without a seam.
pub const FLAG_JOINT_START: u32 = 16;
pub const FLAG_JOINT_END: u32 = 32;

/// Mitre tips further than this many widths from the joint are cut off.
const MITER_LIMIT: f32 = 4.0;

/// One primitive as the shader sees it; the WGSL struct Prim must match field for field.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuPrim {
    /// kind, profile index, pattern id (0 = none), flags.
    pub head: [u32; 4],
    /// Rail: p0.xy p1.xy. Knob: centre.xy, radius. Panel: x0 y0 x1 y1.
    pub seg: [f32; 4],
    /// Rail: outward clip normals at p0 (xy) and p1 (zw).
    pub miter: [f32; 4],
    /// Quad to rasterise, document space: min.xy max.xy.
    pub bounds: [f32; 4],
    /// Width, distance along the rail at p0, relief multiplier, top height in pixels (drives the shadow).
    pub shape: [f32; 4],
    /// Relief: linear rgb and roughness. Panel: linear rgba tint.
    pub color: [f32; 4],
    /// Relief: grime, profile max height. Panel: inset, image scale, image width, image height.
    pub mat: [f32; 4],
    /// Ornament band u0, u1, period in pixels, depth.
    pub orn: [f32; 4],
    /// Ornament phase in periods, count, radius of the band (knobs), stroke weight.
    pub orn2: [f32; 4],
}

/// How to draw one primitive: which image to bind and whether it casts a shadow.
#[derive(Clone, Debug)]
pub struct DrawItem {
    pub image: Option<Arc<RgbaImage>>,
    pub shadow: bool,
}

/// Everything the renderer needs for one frame of the document.
#[derive(Clone)]
pub struct Scene {
    /// Unique per build, so the GPU side knows when to re-upload.
    pub generation: u64,
    pub canvas: Aabb,
    pub light: Light,
    pub prims: Vec<GpuPrim>,
    pub items: Vec<DrawItem>,
    /// Every referenced profile, PROFILE_SAMPLES (height, slope) pairs each, indexed by the profile slot in head.
    pub profiles: Vec<[f32; 2]>,
    /// Problems found while building, for the status bar. Each was also logged.
    pub problems: Vec<String>,
}

impl std::fmt::Debug for Scene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Scene(gen {}, {} prims, {} problems)", self.generation, self.prims.len(), self.problems.len())
    }
}

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// The relief settings resolved from names to data.
struct Relief {
    profile: u32,
    max_height: f32,
    color: [f32; 4],
    grime: f32,
    height: f32,
    flip: bool,
    ornament: Option<Ornament>,
}

struct Builder<'a> {
    doc: &'a Document,
    images: &'a mut ImageStore,
    prims: Vec<GpuPrim>,
    items: Vec<DrawItem>,
    profile_index: HashMap<String, u32>,
    profiles: Vec<[f32; 2]>,
    problems: Vec<String>,
}

impl Scene {
    pub fn build(doc: &Document, images: &mut ImageStore) -> Scene {
        let mut b = Builder {
            doc,
            images,
            prims: Vec::new(),
            items: Vec::new(),
            profile_index: HashMap::new(),
            profiles: Vec::new(),
            problems: Vec::new(),
        };
        let canvas = Aabb::from_rect([0.0, 0.0, doc.canvas.width, doc.canvas.height]);
        b.push_background(canvas);
        for (i, el) in doc.elements.iter().enumerate() {
            if el.hidden() {
                continue;
            }
            match el {
                Element::Rail(r) => b.push_rail(i, r),
                Element::Frame(f) => b.push_frame(i, f),
                Element::Knob(k) => b.push_knob(i, k),
                Element::Panel(p) => b.push_panel(i, p),
            }
        }
        // Profile slot 0 must exist even when only panels are drawn, so the storage buffer is never empty.
        if b.profiles.is_empty() {
            b.profile_slot("round").ok();
        }
        Scene {
            generation: NEXT_GENERATION.fetch_add(1, Ordering::Relaxed),
            canvas,
            light: doc.light.clone(),
            prims: b.prims,
            items: b.items,
            profiles: b.profiles,
            problems: b.problems,
        }
    }
}

impl Builder<'_> {
    fn problem(&mut self, element: usize, what: String) {
        let text = format!("element {} ({}): {what}", element, self.doc.elements[element].name());
        log::warn!("{text}");
        self.problems.push(text);
    }

    fn profile_slot(&mut self, name: &str) -> Result<(u32, f32), String> {
        let table: ProfileTable = library::profile_table(self.doc, name)?;
        if let Some(&slot) = self.profile_index.get(name) {
            return Ok((slot, table.max_height));
        }
        let slot = self.profile_index.len() as u32;
        self.profile_index.insert(name.to_string(), slot);
        self.profiles.extend_from_slice(&table.samples);
        Ok((slot, table.max_height))
    }

    #[allow(clippy::too_many_arguments)]
    fn relief(
        &mut self,
        element: usize,
        profile: &str,
        material: &str,
        height: f32,
        flip: bool,
        ornament: &Option<Ornament>,
    ) -> Option<Relief> {
        let (slot, max_height) = match self.profile_slot(profile) {
            Ok(found) => found,
            Err(e) => {
                self.problem(element, format!("{e}; not drawn"));
                return None;
            }
        };
        let mat = match library::material(self.doc, material) {
            Ok(m) => m,
            Err(e) => {
                self.problem(element, format!("{e}; not drawn"));
                return None;
            }
        };
        let lin = mat.color.to_linear();
        Some(Relief {
            profile: slot,
            max_height,
            color: [lin[0], lin[1], lin[2], mat.roughness.clamp(0.02, 1.0)],
            grime: mat.grime.clamp(0.0, 1.0),
            height: height.max(0.0),
            flip,
            ornament: ornament.clone(),
        })
    }

    fn push_background(&mut self, canvas: Aabb) {
        self.prims.push(GpuPrim {
            head: [KIND_PANEL, 0, 0, 0],
            seg: [canvas.min.x, canvas.min.y, canvas.max.x, canvas.max.y],
            bounds: [canvas.min.x, canvas.min.y, canvas.max.x, canvas.max.y],
            color: self.doc.canvas.background.to_linear(),
            mat: [0.0, 1.0, 1.0, 1.0],
            ..Default::default()
        });
        self.items.push(DrawItem { image: None, shadow: false });
    }

    fn push_panel(&mut self, i: usize, p: &Panel) {
        let rect = Aabb::from_rect(p.rect);
        let mut flags = 0;
        let mut size = [1.0, 1.0];
        let mut image = None;
        if let Some(path) = &p.image {
            match self.images.get(path) {
                Ok(img) => {
                    flags |= FLAG_IMAGE;
                    size = [img.width as f32, img.height as f32];
                    image = Some(img);
                }
                Err(e) => self.problem(i, format!("{e}; drawing the colour alone")),
            }
        }
        self.prims.push(GpuPrim {
            head: [KIND_PANEL, 0, 0, flags],
            seg: [rect.min.x, rect.min.y, rect.max.x, rect.max.y],
            bounds: [rect.min.x, rect.min.y, rect.max.x, rect.max.y],
            color: p.color.to_linear(),
            mat: [p.inset.max(0.0), p.image_scale.max(0.01), size[0], size[1]],
            ..Default::default()
        });
        self.items.push(DrawItem { image, shadow: false });
    }

    fn push_knob(&mut self, i: usize, k: &Knob) {
        if k.radius <= 0.0 {
            return self.problem(i, "radius must be positive; not drawn".into());
        }
        let Some(relief) = self.relief(i, &k.profile, &k.material, k.height, false, &k.ornament) else { return };
        let c = Vec2::from_arr(k.center);
        let width = k.radius * 2.0;
        let mut prim = relief_prim(KIND_KNOB, &relief, width);
        prim.seg = [c.x, c.y, k.radius, 0.0];
        let b = Aabb { min: c - Vec2::new(k.radius, k.radius), max: c + Vec2::new(k.radius, k.radius) };
        prim.bounds = [b.min.x, b.min.y, b.max.x, b.max.y];
        if let Some(orn) = &relief.ornament {
            // Knobs use u = 0.5..1, so the band centre sits at radius (2u - 1) * R.
            let band_u = 0.5 * (prim.orn[0] + prim.orn[1]);
            let band_r = ((2.0 * band_u - 1.0).abs() * k.radius).max(1.0);
            let circumference = std::f32::consts::TAU * band_r;
            prim.orn[2] = fitted_period(circumference, orn.period, true);
            prim.orn2[2] = band_r;
        }
        self.prims.push(prim);
        self.items.push(DrawItem { image: None, shadow: relief.height > 0.0 });
    }

    fn push_frame(&mut self, i: usize, f: &Frame) {
        let outer = Aabb::from_rect(f.rect);
        let half = f.width * 0.5;
        let (lo, hi) = (outer.min + Vec2::new(half, half), outer.max - Vec2::new(half, half));
        if f.width <= 0.0 || lo.x >= hi.x || lo.y >= hi.y {
            return self.problem(i, "frame is narrower than its width, or width is not positive; not drawn".into());
        }
        // Clockwise on a y-down screen, so the left of travel (u = 0) is the outside.
        let path = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
        let Some(relief) = self.relief(i, &f.profile, &f.material, f.height, f.flip, &f.ornament) else { return };
        self.push_path(&path, true, f.width, Caps::Butt, &relief);
    }

    fn push_rail(&mut self, i: usize, r: &Rail) {
        let mut pts: Vec<Vec2> = Vec::with_capacity(r.points.len());
        for p in r.points.iter().map(|p| Vec2::from_arr(*p)) {
            if pts.last().is_none_or(|last: &Vec2| (*last - p).length() > 1e-3) {
                pts.push(p);
            }
        }
        if r.closed && pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length() <= 1e-3 {
            pts.pop();
        }
        let needed = if r.closed { 3 } else { 2 };
        if pts.len() < needed || r.width <= 0.0 {
            return self.problem(i, format!("a rail needs {needed}+ distinct points and a positive width; not drawn"));
        }
        let Some(relief) = self.relief(i, &r.profile, &r.material, r.height, r.flip, &r.ornament) else { return };
        self.push_path(&pts, r.closed, r.width, r.caps, &relief);
    }

    /// One prim per straight run, mitred to its neighbours.
    fn push_path(&mut self, pts: &[Vec2], closed: bool, width: f32, caps: Caps, relief: &Relief) {
        let n_pts = pts.len();
        let n_segs = if closed { n_pts } else { n_pts - 1 };
        let dir = |s: usize| (pts[(s + 1) % n_pts] - pts[s]).normalized().unwrap_or(Vec2::new(1.0, 0.0));
        let half = width * 0.5;
        let round = caps == Caps::Round;
        let mut along = 0.0;
        for s in 0..n_segs {
            let (a, b) = (pts[s], pts[(s + 1) % n_pts]);
            let d = dir(s);
            let len = (b - a).length();
            let mut prim = relief_prim(KIND_RAIL, relief, width);
            prim.seg = [a.x, a.y, b.x, b.y];

            let start_joint = closed || s > 0;
            let end_joint = closed || s + 1 < n_segs;
            let m0 = if start_joint { miter_normal(dir((s + n_segs - 1) % n_segs), d).map(|m| -m) } else { None };
            let m1 = if end_joint { miter_normal(d, dir((s + 1) % n_segs)) } else { None };
            let m0 = m0.unwrap_or(-d);
            let m1 = m1.unwrap_or(d);
            prim.miter = [m0.x, m0.y, m1.x, m1.y];
            prim.head[3] |= match (start_joint, round) {
                (true, _) => FLAG_JOINT_START,
                (false, true) => FLAG_ROUND_START,
                (false, false) => 0,
            };
            prim.head[3] |= match (end_joint, round) {
                (true, _) => FLAG_JOINT_END,
                (false, true) => FLAG_ROUND_END,
                (false, false) => 0,
            };

            let mut bounds = Aabb::empty();
            let n = d.perp();
            for (p, m, is_round) in [(a, m0, prim.head[3] & FLAG_ROUND_START != 0), (b, m1, prim.head[3] & FLAG_ROUND_END != 0)] {
                if is_round {
                    bounds.include(p - Vec2::new(half, half));
                    bounds.include(p + Vec2::new(half, half));
                    continue;
                }
                for side in [-half, half] {
                    let edge = a + n * side;
                    let tip = line_intersect(edge, d, p, m.perp()).unwrap_or(p + n * side);
                    // NOTE: very sharp joints are clipped at the mitre limit rather than spiking off the page.
                    let off = tip - p;
                    let limit = MITER_LIMIT * width;
                    let tip = if off.length() > limit { p + off * (limit / off.length()) } else { tip };
                    bounds.include(tip);
                }
            }
            prim.bounds = [bounds.min.x, bounds.min.y, bounds.max.x, bounds.max.y];

            if let Some(orn) = &relief.ornament {
                prim.orn[2] = fitted_period(len, orn.period, orn.fit);
                prim.shape[1] = if orn.fit { 0.0 } else { along };
            } else {
                prim.shape[1] = along;
            }
            along += len;
            self.prims.push(prim);
            self.items.push(DrawItem { image: None, shadow: relief.height > 0.0 });
        }
    }
}

/// Outward clip normal for the end of a run heading d0 that turns into d1; None for a full reversal.
fn miter_normal(d0: Vec2, d1: Vec2) -> Option<Vec2> {
    (d0 + d1).normalized()
}

/// The repeat length actually used: stretched to a whole number of repeats over len when fitting.
fn fitted_period(len: f32, period: f32, fit: bool) -> f32 {
    let period = period.max(2.0);
    if !fit || len <= 0.0 {
        return period;
    }
    let count = (len / period).round().max(1.0);
    len / count
}

fn relief_prim(kind: u32, r: &Relief, width: f32) -> GpuPrim {
    let mut prim = GpuPrim {
        head: [kind, r.profile, 0, if r.flip { FLAG_FLIP } else { 0 }],
        shape: [width, 0.0, r.height, r.max_height * width * r.height],
        color: r.color,
        mat: [r.grime, r.max_height.max(1e-4), 0.0, 0.0],
        ..Default::default()
    };
    if let Some(orn) = &r.ornament {
        let (u0, u1) = (orn.band[0].clamp(0.0, 1.0), orn.band[1].clamp(0.0, 1.0));
        let (u0, u1) = (u0.min(u1), u0.max(u1));
        if u1 - u0 > 1e-3 {
            prim.head[2] = orn.pattern.shader_id();
            prim.orn = [u0, u1, orn.period.max(2.0), orn.depth];
            prim.orn2 = [orn.phase, orn.count.max(1) as f32, 0.0, orn.weight.clamp(0.2, 4.0)];
        }
    }
    prim
}

// --------------------------------------------------------------------------------------------------------------------
// Picking

/// Topmost visible element under p, with a tolerance in document units.
pub fn pick(doc: &Document, p: Vec2, tolerance: f32) -> Option<usize> {
    doc.elements.iter().enumerate().rev().find(|(_, el)| !el.hidden() && hits(el, p, tolerance)).map(|(i, _)| i)
}

fn hits(el: &Element, p: Vec2, tol: f32) -> bool {
    match el {
        Element::Rail(r) => {
            let pts: Vec<Vec2> = r.points.iter().map(|q| Vec2::from_arr(*q)).collect();
            let half = r.width * 0.5 + tol;
            let open = pts.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) <= half);
            let closing = r.closed
                && pts.len() > 2
                && dist_to_segment(p, pts[0], pts[pts.len() - 1]) <= half;
            open || closing
        }
        Element::Frame(f) => {
            let outer = Aabb::from_rect(f.rect).grown(tol);
            let inner = Aabb::from_rect(f.rect).grown(-f.width - tol);
            outer.contains(p) && !(inner.is_valid() && inner.contains(p))
        }
        Element::Knob(k) => (p - Vec2::from_arr(k.center)).length() <= k.radius + tol,
        Element::Panel(pn) => Aabb::from_rect(pn.rect).grown(tol).contains(p),
    }
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Pattern;

    fn doc_with(elements: Vec<Element>) -> Document {
        let mut doc = Document::new(400.0, 300.0);
        doc.elements = elements;
        doc
    }

    fn rail(points: Vec<[f32; 2]>, closed: bool) -> Rail {
        Rail {
            name: "r".into(),
            hidden: false,
            points,
            closed,
            width: 10.0,
            caps: Caps::Round,
            profile: "round".into(),
            material: "gold".into(),
            height: 1.0,
            flip: false,
            ornament: None,
        }
    }

    #[test]
    fn prim_layout_is_what_the_shader_expects() {
        assert_eq!(std::mem::size_of::<GpuPrim>(), 9 * 16);
    }

    #[test]
    fn open_rail_has_round_caps_and_butt_clips() {
        let doc = doc_with(vec![Element::Rail(rail(vec![[10.0, 10.0], [100.0, 10.0], [100.0, 80.0]], false))]);
        let scene = Scene::build(&doc, &mut ImageStore::default());
        assert!(scene.problems.is_empty(), "{:?}", scene.problems);
        // Background plus two runs.
        assert_eq!(scene.prims.len(), 3);
        let (first, second) = (&scene.prims[1], &scene.prims[2]);
        assert_eq!(first.head[3] & FLAG_ROUND_START, FLAG_ROUND_START);
        assert_eq!(first.head[3] & FLAG_ROUND_END, 0);
        assert_eq!(second.head[3] & FLAG_ROUND_END, FLAG_ROUND_END);
        // The 90 degree joint clips on the diagonal: first's end normal and second's start normal are opposite.
        let s = std::f32::consts::FRAC_1_SQRT_2;
        assert!((first.miter[2] - s).abs() < 1e-5 && (first.miter[3] - s).abs() < 1e-5);
        assert!((second.miter[0] + s).abs() < 1e-5 && (second.miter[1] + s).abs() < 1e-5);
        // The second run picks up the length of the first.
        assert!((second.shape[1] - 90.0).abs() < 1e-4);
    }

    #[test]
    fn frame_becomes_four_mitred_runs_with_outside_at_u0() {
        let frame = Frame {
            name: "f".into(),
            hidden: false,
            rect: [0.0, 0.0, 200.0, 100.0],
            width: 20.0,
            profile: "picture_frame".into(),
            material: "gold".into(),
            height: 1.0,
            flip: false,
            ornament: Some(Ornament { pattern: Pattern::Beads, period: 30.0, ..Default::default() }),
        };
        let scene = Scene::build(&doc_with(vec![Element::Frame(frame)]), &mut ImageStore::default());
        assert_eq!(scene.prims.len(), 5);
        let top = &scene.prims[1];
        // Travelling right along the top, the right-hand side (u = 1) is down, inside the frame.
        assert_eq!(&top.seg, &[10.0, 10.0, 190.0, 10.0]);
        assert_eq!(top.bounds, [0.0, 0.0, 200.0, 20.0]);
        // 180 / 30 = 6 repeats exactly, so the fitted period is unchanged.
        assert!((top.orn[2] - 30.0).abs() < 1e-4);
        assert_eq!(top.head[2], Pattern::Beads.shader_id());
        assert_eq!(top.orn2[3], 1.0);
    }

    #[test]
    fn bad_names_are_reported_and_skipped() {
        let mut r = rail(vec![[0.0, 0.0], [10.0, 0.0]], false);
        r.material = "cheese".into();
        let scene = Scene::build(&doc_with(vec![Element::Rail(r)]), &mut ImageStore::default());
        assert_eq!(scene.prims.len(), 1);
        assert_eq!(scene.problems.len(), 1);
        assert!(scene.problems[0].contains("cheese"));
    }

    #[test]
    fn degenerate_rails_are_reported() {
        let scene = Scene::build(&doc_with(vec![Element::Rail(rail(vec![[5.0, 5.0], [5.0, 5.0]], false))]), &mut ImageStore::default());
        assert_eq!(scene.problems.len(), 1);
    }

    #[test]
    fn fitted_period_divides_the_run() {
        assert!((fitted_period(100.0, 30.0, true) - 33.333_332).abs() < 1e-3);
        assert_eq!(fitted_period(100.0, 30.0, false), 30.0);
        assert_eq!(fitted_period(10.0, 30.0, true), 10.0);
    }

    #[test]
    fn every_bundled_sample_builds_cleanly() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/borders");
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|x| x == "json") {
                let doc = Document::load(&path).unwrap();
                let mut images = ImageStore::default();
                images.set_base_dir(Some(dir.clone()));
                let scene = Scene::build(&doc, &mut images);
                assert!(scene.problems.is_empty(), "{}: {:?}", path.display(), scene.problems);
                seen += 1;
            }
        }
        assert!(seen >= 3, "expected the bundled samples in {}", dir.display());
    }

    #[test]
    fn pick_finds_the_topmost() {
        let under = Element::Panel(Panel {
            name: "p".into(),
            hidden: false,
            rect: [0.0, 0.0, 100.0, 100.0],
            color: crate::color::Rgba::rgb(0, 0, 0),
            image: None,
            image_scale: 1.0,
            inset: 0.0,
        });
        let over = Element::Rail(rail(vec![[0.0, 50.0], [100.0, 50.0]], false));
        let doc = doc_with(vec![under, over]);
        assert_eq!(pick(&doc, Vec2::new(50.0, 52.0), 0.0), Some(1));
        assert_eq!(pick(&doc, Vec2::new(50.0, 80.0), 0.0), Some(0));
        assert_eq!(pick(&doc, Vec2::new(150.0, 80.0), 0.0), None);
    }
}
