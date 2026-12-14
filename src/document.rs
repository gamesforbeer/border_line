// --------------------------------------------------------------------------------------------------------------------
// The border document: the JSON arrangement of rails, frames, knobs and panels that the renderer draws.
//
// Units are document pixels, y down. Colours are sRGB hex. See doco/about_document_format.md.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{bail, Context};
use serde::{Deserialize, Serialize};
use strum_macros::{Display, EnumIter};

use crate::color::Rgba;
use crate::geom::Vec2;

pub const FORMAT_VERSION: u32 = 1;

fn format_version() -> u32 {
    FORMAT_VERSION
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn one() -> f32 {
    1.0
}
fn default_profile() -> String {
    "round".into()
}
fn default_material() -> String {
    "gold".into()
}

/// A whole border arrangement, as saved to disk.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    #[serde(default = "format_version")]
    pub version: u32,
    pub canvas: Canvas,
    #[serde(default)]
    pub light: Light,
    /// Named materials; these override the built-ins of the same name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub materials: BTreeMap<String, Material>,
    /// Named cross-section profiles; these override the built-ins of the same name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub profiles: BTreeMap<String, ProfileSpec>,
    /// Drawn in order: later elements sit on top and cast shadows onto earlier ones.
    #[serde(default)]
    pub elements: Vec<Element>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Canvas {
    pub width: f32,
    pub height: f32,
    /// Fill behind everything; give it zero alpha for a transparent export.
    #[serde(default = "Canvas::default_background")]
    pub background: Rgba,
    /// The span [from, to] of x that grows or shrinks when the border is fitted to a new width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stretch_x: Option<[f32; 2]>,
    /// The same for y and the height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stretch_y: Option<[f32; 2]>,
}

impl Canvas {
    fn default_background() -> Rgba {
        Rgba::new(0, 0, 0, 0)
    }

    /// The x stretch span, defaulting to the middle third of the width.
    pub fn stretch_zone_x(&self) -> [f32; 2] {
        self.stretch_x.unwrap_or([self.width / 3.0, self.width * 2.0 / 3.0])
    }

    /// The y stretch span, defaulting to the middle third of the height.
    pub fn stretch_zone_y(&self) -> [f32; 2] {
        self.stretch_y.unwrap_or([self.height / 3.0, self.height * 2.0 / 3.0])
    }
}

/// One directional light plus a studio environment that the metal reflects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Light {
    /// Direction the light comes from, degrees anticlockwise from screen right (135 = top left).
    pub azimuth_deg: f32,
    /// Height of the light above the page, degrees (90 = straight on).
    pub elevation_deg: f32,
    pub intensity: f32,
    /// How much of the studio environment the metal reflects, 0..1.
    pub environment: f32,
    /// Cast shadow length, as a multiple of each element's height.
    pub shadow_length: f32,
    /// Shadow blur, as a multiple of each element's height.
    pub shadow_softness: f32,
    pub shadow_opacity: f32,
    /// How far each rail turns the light to fall across its own section, 0 (one true light) .. 1.
    pub across: f32,
    /// Blend from the crisp studio (0) to a soft one (1) whose gradients roll smoothly round tubes.
    pub smooth: f32,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            azimuth_deg: 120.0,
            elevation_deg: 50.0,
            intensity: 1.0,
            environment: 1.0,
            shadow_length: 0.8,
            shadow_softness: 0.6,
            shadow_opacity: 0.6,
            across: 0.0,
            smooth: 0.0,
        }
    }
}

/// A metal finish.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Material {
    pub color: Rgba,
    /// 0 = mirror, 1 = satin.
    #[serde(default = "Material::default_roughness")]
    pub roughness: f32,
    /// Darkening in the low parts of the profile and the ornament recesses, 0..1.
    #[serde(default = "Material::default_grime")]
    pub grime: f32,
}

impl Material {
    fn default_roughness() -> f32 {
        0.35
    }
    fn default_grime() -> f32 {
        0.4
    }
    pub fn new(color: Rgba, roughness: f32, grime: f32) -> Self {
        Self { color, roughness, grime }
    }
}

/// A user cross-section: height h at position u across the width, both in units of the width.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSpec {
    /// [u, h] pairs, u from 0 (left of travel, the outer edge of a frame) to 1.
    pub points: Vec<[f32; 2]>,
    /// Smooth curve through the points, rather than straight facets.
    #[serde(default)]
    pub smooth: bool,
}

/// How an open rail ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Display, EnumIter)]
#[serde(rename_all = "snake_case")]
pub enum Caps {
    /// Rounded off, as the end of a pipe or a bead.
    #[default]
    Round,
    /// Cut square.
    Butt,
}

/// Relief pattern repeated along the length of a rail (or around a knob).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Display, EnumIter)]
#[serde(rename_all = "snake_case")]
pub enum Pattern {
    /// Running vine with curls, the classic filigree.
    #[default]
    Scroll,
    /// Calligraphic filigree: swelling stems, tapering curls, veined leaves and ringed eyes.
    Vine,
    /// Bay leaves along a stem.
    Laurel,
    /// A string of pearls.
    Beads,
    /// Twisted strands; count sets the number of strands.
    Rope,
    /// Grooves running along the length; count sets the number of grooves.
    Flutes,
    /// Diamond knurling, as on collars.
    Knurl,
}

impl Pattern {
    /// Index the shader switches on. Zero is reserved for no ornament.
    pub fn shader_id(self) -> u32 {
        match self {
            Pattern::Scroll => 1,
            Pattern::Laurel => 2,
            Pattern::Beads => 3,
            Pattern::Rope => 4,
            Pattern::Flutes => 5,
            Pattern::Knurl => 6,
            Pattern::Vine => 7,
        }
    }
}

/// Ornament relief laid over part of the profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Ornament {
    pub pattern: Pattern,
    /// Part of the profile it covers, [u0, u1] in 0..1.
    pub band: [f32; 2],
    /// Repeat length along the rail, document pixels.
    pub period: f32,
    /// Relief height as a fraction of the band width; negative engraves.
    pub depth: f32,
    /// Strand or groove count, for rope and flutes.
    pub count: u32,
    /// Shift along the length, in periods.
    pub phase: f32,
    /// Stretch the period so each straight run holds a whole number of repeats.
    pub fit: bool,
    /// Stroke thickness for the line patterns (scroll, vine, laurel), 1 = as drawn.
    pub weight: f32,
}

impl Default for Ornament {
    fn default() -> Self {
        Self { pattern: Pattern::Scroll, band: [0.2, 0.8], period: 48.0, depth: 0.25, count: 3, phase: 0.0, fit: true, weight: 1.0 }
    }
}

/// An extrusion along a polyline. Joints are mitered.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rail {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    pub points: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub closed: bool,
    pub width: f32,
    #[serde(default)]
    pub caps: Caps,
    #[serde(default = "default_profile")]
    pub profile: String,
    #[serde(default = "default_material")]
    pub material: String,
    /// Relief multiplier: steeper shading and longer shadows above 1.
    #[serde(default = "one")]
    pub height: f32,
    /// Mirror the profile across the rail.
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ornament: Option<Ornament>,
}

/// A mitered rectangular frame; rect is the outer edge. Profile u = 0 is the outside.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    /// [x, y, w, h] of the outer edge.
    pub rect: [f32; 4],
    pub width: f32,
    #[serde(default = "default_profile")]
    pub profile: String,
    #[serde(default = "default_material")]
    pub material: String,
    #[serde(default = "one")]
    pub height: f32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ornament: Option<Ornament>,
}

/// A profile revolved about a point: a sphere, boss, rosette or flared bevel. Uses the u = 0.5..1 half.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Knob {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    pub center: [f32; 2],
    pub radius: f32,
    #[serde(default = "default_profile")]
    pub profile: String,
    #[serde(default = "default_material")]
    pub material: String,
    #[serde(default = "one")]
    pub height: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ornament: Option<Ornament>,
}

/// A flat fill: a colour, or a tiled image multiplied by that colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Panel {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub hidden: bool,
    pub rect: [f32; 4],
    #[serde(default = "Panel::default_color")]
    pub color: Rgba,
    /// PNG tiled across the panel, relative to the document's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default = "one")]
    pub image_scale: f32,
    /// Width of the darkening around the inside edge, document pixels. 0 for none.
    #[serde(default)]
    pub inset: f32,
}

impl Panel {
    fn default_color() -> Rgba {
        Rgba::rgb(255, 255, 255)
    }
}

/// One drawable thing in the arrangement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Display)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Element {
    Rail(Rail),
    Frame(Frame),
    Knob(Knob),
    Panel(Panel),
}

/// The fields every relief element shares, borrowed for editing.
pub struct LookMut<'a> {
    pub profile: &'a mut String,
    pub material: &'a mut String,
    pub height: &'a mut f32,
    pub flip: Option<&'a mut bool>,
    pub ornament: &'a mut Option<Ornament>,
}

impl Element {
    pub fn name(&self) -> &str {
        match self {
            Element::Rail(e) => &e.name,
            Element::Frame(e) => &e.name,
            Element::Knob(e) => &e.name,
            Element::Panel(e) => &e.name,
        }
    }

    pub fn name_mut(&mut self) -> &mut String {
        match self {
            Element::Rail(e) => &mut e.name,
            Element::Frame(e) => &mut e.name,
            Element::Knob(e) => &mut e.name,
            Element::Panel(e) => &mut e.name,
        }
    }

    pub fn hidden(&self) -> bool {
        match self {
            Element::Rail(e) => e.hidden,
            Element::Frame(e) => e.hidden,
            Element::Knob(e) => e.hidden,
            Element::Panel(e) => e.hidden,
        }
    }

    pub fn hidden_mut(&mut self) -> &mut bool {
        match self {
            Element::Rail(e) => &mut e.hidden,
            Element::Frame(e) => &mut e.hidden,
            Element::Knob(e) => &mut e.hidden,
            Element::Panel(e) => &mut e.hidden,
        }
    }

    /// Profile, material and ornament, for the relief elements. None for panels.
    pub fn look_mut(&mut self) -> Option<LookMut<'_>> {
        match self {
            Element::Rail(e) => Some(LookMut {
                profile: &mut e.profile,
                material: &mut e.material,
                height: &mut e.height,
                flip: Some(&mut e.flip),
                ornament: &mut e.ornament,
            }),
            Element::Frame(e) => Some(LookMut {
                profile: &mut e.profile,
                material: &mut e.material,
                height: &mut e.height,
                flip: Some(&mut e.flip),
                ornament: &mut e.ornament,
            }),
            Element::Knob(e) => Some(LookMut {
                profile: &mut e.profile,
                material: &mut e.material,
                height: &mut e.height,
                flip: None,
                ornament: &mut e.ornament,
            }),
            Element::Panel(_) => None,
        }
    }

    /// Points the user can drag in the viewport.
    pub fn handles(&self) -> Vec<Vec2> {
        match self {
            Element::Rail(e) => e.points.iter().map(|p| Vec2::from_arr(*p)).collect(),
            Element::Frame(Frame { rect, .. }) | Element::Panel(Panel { rect, .. }) => {
                vec![Vec2::new(rect[0], rect[1]), Vec2::new(rect[0] + rect[2], rect[1] + rect[3])]
            }
            Element::Knob(e) => vec![Vec2::from_arr(e.center), Vec2::new(e.center[0] + e.radius, e.center[1])],
        }
    }

    /// Moves handle i (as numbered by handles) to p.
    pub fn set_handle(&mut self, i: usize, p: Vec2) {
        match self {
            Element::Rail(e) => {
                if let Some(pt) = e.points.get_mut(i) {
                    *pt = p.arr();
                }
            }
            Element::Frame(Frame { rect, .. }) | Element::Panel(Panel { rect, .. }) => {
                if i == 0 {
                    let far = Vec2::new(rect[0] + rect[2], rect[1] + rect[3]);
                    *rect = [p.x, p.y, far.x - p.x, far.y - p.y];
                } else {
                    rect[2] = p.x - rect[0];
                    rect[3] = p.y - rect[1];
                }
            }
            Element::Knob(e) => {
                if i == 0 {
                    e.center = p.arr();
                } else {
                    e.radius = (p - Vec2::from_arr(e.center)).length().max(1.0);
                }
            }
        }
    }

    pub fn translate(&mut self, by: Vec2) {
        let shift = |p: &mut [f32; 2]| {
            p[0] += by.x;
            p[1] += by.y;
        };
        match self {
            Element::Rail(e) => e.points.iter_mut().for_each(shift),
            Element::Frame(Frame { rect, .. }) | Element::Panel(Panel { rect, .. }) => {
                rect[0] += by.x;
                rect[1] += by.y;
            }
            Element::Knob(e) => shift(&mut e.center),
        }
    }
}

impl Document {
    /// An empty canvas of the given size.
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            version: FORMAT_VERSION,
            canvas: Canvas { width, height, background: Rgba::rgb(40, 36, 34), stretch_x: None, stretch_y: None },
            light: Light::default(),
            materials: BTreeMap::new(),
            profiles: BTreeMap::new(),
            elements: Vec::new(),
        }
    }

    pub fn from_json(text: &str) -> anyhow::Result<Self> {
        let doc: Document = serde_json::from_str(text)?;
        if doc.version != FORMAT_VERSION {
            bail!("document format version {} is not supported (expected {FORMAT_VERSION})", doc.version);
        }
        Ok(doc)
    }

    pub fn to_json(&self) -> anyhow::Result<String> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }

    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::from_json(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        std::fs::write(path, self.to_json()?).with_context(|| format!("writing {}", path.display()))
    }
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r##"{
        "canvas": { "width": 200, "height": 100 },
        "elements": [
            { "type": "rail", "points": [[10, 10], [190, 10]], "width": 12 },
            { "type": "knob", "center": [10, 10], "radius": 9, "material": "brass" },
            { "type": "frame", "rect": [0, 0, 200, 100], "width": 20, "profile": "picture_frame",
              "ornament": { "pattern": "laurel", "band": [0.5, 0.8] } },
            { "type": "panel", "rect": [20, 20, 160, 60], "color": "#80402080" }
        ]
    }"##;

    #[test]
    fn minimal_document_fills_defaults() {
        let doc = Document::from_json(MINIMAL).unwrap();
        assert_eq!(doc.version, FORMAT_VERSION);
        assert_eq!(doc.elements.len(), 4);
        let Element::Rail(rail) = &doc.elements[0] else { panic!("expected a rail") };
        assert_eq!(rail.profile, "round");
        assert_eq!(rail.material, "gold");
        assert_eq!(rail.caps, Caps::Round);
        let Element::Frame(frame) = &doc.elements[2] else { panic!("expected a frame") };
        let orn = frame.ornament.as_ref().unwrap();
        assert_eq!(orn.pattern, Pattern::Laurel);
        assert!(orn.fit);
        assert_eq!(orn.weight, 1.0);
        assert_eq!(doc.light.across, 0.0);
        assert_eq!(doc.light.smooth, 0.0);
    }

    #[test]
    fn vine_weight_and_across_parse() {
        let json = r#"{ "canvas": { "width": 10, "height": 10 }, "light": { "across": 0.8, "smooth": 0.5 },
                        "elements": [ { "type": "rail", "points": [[0, 5], [10, 5]], "width": 4,
                                        "ornament": { "pattern": "vine", "weight": 1.5 } } ] }"#;
        let doc = Document::from_json(json).unwrap();
        assert_eq!(doc.light.across, 0.8);
        assert_eq!(doc.light.smooth, 0.5);
        let Element::Rail(rail) = &doc.elements[0] else { panic!("expected a rail") };
        let orn = rail.ornament.as_ref().unwrap();
        assert_eq!(orn.pattern, Pattern::Vine);
        assert_eq!(orn.weight, 1.5);
    }

    #[test]
    fn round_trip_is_lossless() {
        let doc = Document::from_json(MINIMAL).unwrap();
        let again = Document::from_json(&doc.to_json().unwrap()).unwrap();
        assert_eq!(doc, again);
    }

    #[test]
    fn typos_are_errors_not_ignored() {
        let bad = r#"{ "canvas": { "width": 10, "height": 10 },
                       "elements": [ { "type": "rail", "points": [], "width": 3, "widht": 4 } ] }"#;
        assert!(Document::from_json(bad).is_err());
        let bad_type = r#"{ "canvas": { "width": 10, "height": 10 }, "elements": [ { "type": "blob" } ] }"#;
        assert!(Document::from_json(bad_type).is_err());
    }

    #[test]
    fn future_versions_are_refused() {
        let doc = r#"{ "version": 99, "canvas": { "width": 10, "height": 10 } }"#;
        assert!(Document::from_json(doc).is_err());
    }

    #[test]
    fn handles_move_the_shape() {
        let mut el = Element::Panel(Panel {
            name: String::new(),
            hidden: false,
            rect: [10.0, 10.0, 20.0, 20.0],
            color: Rgba::rgb(1, 2, 3),
            image: None,
            image_scale: 1.0,
            inset: 0.0,
        });
        el.set_handle(0, Vec2::new(5.0, 0.0));
        assert_eq!(el.handles(), vec![Vec2::new(5.0, 0.0), Vec2::new(30.0, 30.0)]);
        el.translate(Vec2::new(1.0, 1.0));
        assert_eq!(el.handles()[0], Vec2::new(6.0, 1.0));
    }
}
