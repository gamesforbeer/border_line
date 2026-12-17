// --------------------------------------------------------------------------------------------------------------------
// Border Line shader: extruded and revolved profiles shaded as metal, plus flat panels and soft cast shadows.
// One quad per primitive; the fragment works out where it sits across and along the moulding.
// The Prim struct must match scene::GpuPrim field for field.

struct Globals {
    view: vec4<f32>,      // doc x, y at the viewport's top left; doc units per pixel; smooth (soft studio blend)
    viewport: vec4<f32>,  // width px, height px, 1 to encode sRGB on output, across (turn the light across rails)
    light: vec4<f32>,     // unit vector towards the light (x right, y down, z at the viewer), intensity
    light2: vec4<f32>,    // environment, shadow length, shadow softness, shadow opacity
};

struct Prim {
    head: vec4<u32>,      // kind, profile slot, pattern id, flags
    seg: vec4<f32>,
    miter: vec4<f32>,
    bounds: vec4<f32>,
    shape: vec4<f32>,     // width, along at p0, relief multiplier, top height px
    color: vec4<f32>,
    mat: vec4<f32>,
    orn: vec4<f32>,       // band u0, u1, period px, depth
    orn2: vec4<f32>,      // phase, count, band radius (knobs), stroke weight
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> prims: array<Prim>;
@group(0) @binding(2) var<storage, read> profiles: array<vec2<f32>>;
@group(1) @binding(0) var panel_tex: texture_2d<f32>;
@group(1) @binding(1) var panel_samp: sampler;

const SAMPLES: u32 = 256u;
const PI: f32 = 3.14159265;
const TAU: f32 = 6.28318531;

const KIND_PANEL: u32 = 0u;
const KIND_RAIL: u32 = 1u;
const KIND_KNOB: u32 = 2u;
const FLAG_ROUND_START: u32 = 1u;
const FLAG_ROUND_END: u32 = 2u;
const FLAG_FLIP: u32 = 4u;
const FLAG_IMAGE: u32 = 8u;
const FLAG_JOINT_START: u32 = 16u;
const FLAG_JOINT_END: u32 = 32u;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) doc: vec2<f32>,
    @location(1) @interpolate(flat) id: u32,
};

// --------------------------------------------------------------------------------------------------------------------
// Vertex stage

fn quad_corner(vi: u32) -> vec2<f32> {
    var c = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0));
    return c[vi];
}

fn to_clip(p: vec2<f32>) -> vec4<f32> {
    let px = (p - g.view.xy) / g.view.z;
    return vec4<f32>(px.x / g.viewport.x * 2.0 - 1.0, 1.0 - px.y / g.viewport.y * 2.0, 0.0, 1.0);
}

fn shadow_offset(pr: Prim) -> vec2<f32> {
    let lxy = g.light.xy / max(g.light.z, 0.2);
    return -lxy * pr.shape.w * g.light2.y;
}

fn shadow_blur(pr: Prim) -> f32 {
    return max(pr.shape.w * g.light2.z, g.view.z);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let pr = prims[ii];
    let pad = 2.0 * g.view.z;
    let p = mix(pr.bounds.xy - vec2<f32>(pad), pr.bounds.zw + vec2<f32>(pad), quad_corner(vi));
    return VOut(to_clip(p), p, ii);
}

@vertex
fn vs_shadow(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VOut {
    let pr = prims[ii];
    let pad = 2.0 * g.view.z + 2.0 * shadow_blur(pr);
    let off = shadow_offset(pr);
    // The shadow runs from the element's foot to the offset tip, so cover both ends.
    let lo = min(pr.bounds.xy, pr.bounds.xy + off) - vec2<f32>(pad);
    let hi = max(pr.bounds.zw, pr.bounds.zw + off) + vec2<f32>(pad);
    let p = mix(lo, hi, quad_corner(vi));
    return VOut(to_clip(p), p, ii);
}

// --------------------------------------------------------------------------------------------------------------------
// Where a point sits on a primitive

struct Geo {
    u: f32,               // across the profile, 0..1
    v: f32,               // along the moulding, doc px
    across: vec2<f32>,    // direction of increasing u
    along: vec2<f32>,     // direction of increasing v
    inside: f32,          // signed distance to the soft edge, doc px, positive inside
    keep: bool,           // false when clipped hard by a mitre
    on_cap: bool,         // in a round end cap, where the ornament fades out
};

fn geo_rail(pr: Prim, p: vec2<f32>) -> Geo {
    let a = pr.seg.xy;
    let b = pr.seg.zw;
    let len = max(length(b - a), 1e-6);
    let d = (b - a) / len;
    let n = vec2<f32>(-d.y, d.x);
    let w = pr.shape.x;
    let half_w = 0.5 * w;
    let flags = pr.head.w;
    let rel = p - a;
    let t = dot(rel, d);
    let s = dot(rel, n);

    var o: Geo;
    o.u = 0.5 + s / w;
    o.v = pr.shape.y + t;
    o.across = n;
    o.along = d;
    o.inside = half_w - abs(s);
    o.keep = true;
    o.on_cap = false;

    if (t < 0.0 && (flags & FLAG_ROUND_START) != 0u) {
        let r = length(rel);
        let dir = select(-d, rel / r, r > 1e-5);
        o.u = 0.5 + r / w;
        o.across = dir;
        o.along = vec2<f32>(-dir.y, dir.x);
        o.v = pr.shape.y;
        o.inside = half_w - r;
        o.on_cap = true;
    }
    if (t > len && (flags & FLAG_ROUND_END) != 0u) {
        let q = p - b;
        let r = length(q);
        let dir = select(d, q / r, r > 1e-5);
        o.u = 0.5 + r / w;
        o.across = dir;
        o.along = vec2<f32>(-dir.y, dir.x);
        o.v = pr.shape.y + len;
        o.inside = half_w - r;
        o.on_cap = true;
    }
    if ((flags & FLAG_JOINT_START) != 0u) {
        o.keep = o.keep && dot(p - a, pr.miter.xy) <= 0.0;
    } else if ((flags & FLAG_ROUND_START) == 0u) {
        o.inside = min(o.inside, -dot(p - a, pr.miter.xy));
    }
    if ((flags & FLAG_JOINT_END) != 0u) {
        o.keep = o.keep && dot(p - b, pr.miter.zw) <= 0.0;
    } else if ((flags & FLAG_ROUND_END) == 0u) {
        o.inside = min(o.inside, -dot(p - b, pr.miter.zw));
    }
    return o;
}

fn geo_knob(pr: Prim, p: vec2<f32>) -> Geo {
    let rel = p - pr.seg.xy;
    let radius = pr.seg.z;
    let r = length(rel);
    let dir = select(vec2<f32>(1.0, 0.0), rel / r, r > 1e-5);
    var o: Geo;
    o.u = 0.5 + 0.5 * r / radius;
    o.v = atan2(rel.y, rel.x) * pr.orn2.z;
    o.across = dir;
    o.along = vec2<f32>(-dir.y, dir.x);
    o.inside = radius - r;
    o.keep = true;
    o.on_cap = false;
    return o;
}

fn geo_of(pr: Prim, p: vec2<f32>) -> Geo {
    if (pr.head.x == KIND_KNOB) {
        return geo_knob(pr, p);
    }
    return geo_rail(pr, p);
}

// --------------------------------------------------------------------------------------------------------------------
// Profiles and ornament relief

fn profile_at(slot: u32, u: f32) -> vec2<f32> {
    let x = clamp(u, 0.0, 1.0) * f32(SAMPLES - 1u);
    let i = min(u32(floor(x)), SAMPLES - 2u);
    let base = slot * SAMPLES;
    return mix(profiles[base + i], profiles[base + i + 1u], x - f32(i));
}

// Rounded stroke of half width hw at distance d: 1 on the crest, easing to 0 at the edge with a finite slope.
fn tube(d: f32, hw: f32) -> f32 {
    let t = clamp(d / hw, 0.0, 1.0);
    return 1.0 - t * t;
}

// Distance to an Archimedean spiral arm of spacing gap, out to radius rmax; turn flips the hand.
fn spiral_dist(q: vec2<f32>, gap: f32, rmax: f32, turn: f32) -> f32 {
    let r = length(q);
    if (r > rmax) {
        return 1e3;
    }
    let th = fract(atan2(q.y * turn, q.x) / TAU) * TAU;
    let b = gap / TAU;
    let k = round((r / b - th) / TAU);
    return abs(r - b * (th + TAU * max(k, 0.0)));
}

fn leaf(q: vec2<f32>, angle: f32, half_len: f32, half_wid: f32) -> f32 {
    let c = cos(angle);
    let s = sin(angle);
    let l = vec2<f32>(c * q.x + s * q.y, -s * q.x + c * q.y);
    // Pointed at both ends: the width tapers along the length.
    let taper = max(1.0 - pow(abs(l.x) / half_len, 2.0), 0.0);
    let wid = half_wid * sqrt(taper);
    if (wid <= 1e-4) {
        return 0.0;
    }
    let h = tube(abs(l.y), wid) * sqrt(taper);
    let vein = 1.0 - 0.45 * exp(-pow(l.y / (0.18 * half_wid), 2.0));
    return h * vein;
}

// X is along in band widths (centred on the cell), Y across the band (-0.5..0.5), a = cell length in band widths.
fn scroll_cell(x: f32, y: f32, a: f32, wt: f32) -> f32 {
    let cx = x / a + 0.5;
    let amp = 0.3;
    let wave = amp * sin(TAU * cx);
    let dwave = amp * TAU * cos(TAU * cx) / a;
    var h = tube(abs(y - wave) / sqrt(1.0 + dwave * dwave), 0.075 * wt);
    // A curl in each hollow of the vine, turning opposite ways, and a ringed eye beside each.
    let q = vec2<f32>(x, y);
    let c1 = vec2<f32>(0.06 * a, -0.08);
    let c2 = vec2<f32>(0.5 * a + 0.06 * a, 0.08);
    h = max(h, 0.9 * tube(spiral_dist(q - c1, 0.16, 0.36, 1.0), 0.06 * wt));
    h = max(h, 0.9 * tube(spiral_dist(q - c2, 0.16, 0.36, -1.0), 0.06 * wt));
    let e1 = length(q - vec2<f32>(-0.24 * a, 0.2));
    let e2 = length(q - vec2<f32>(0.26 * a, -0.2));
    h = max(h, 0.8 * max(tube(abs(e1 - 0.19), 0.05 * wt), tube(e1, 0.075 * wt)));
    h = max(h, 0.8 * max(tube(abs(e2 - 0.19), 0.05 * wt), tube(e2, 0.075 * wt)));
    return h;
}

fn laurel_cell(x: f32, y: f32, a: f32, wt: f32) -> f32 {
    let q = vec2<f32>(x, y);
    var h = 0.6 * tube(abs(y), 0.07 * wt);
    let len = min(0.42, 0.48 * a);
    h = max(h, leaf(q - vec2<f32>(-0.22 * a, -0.2), -0.55, len, 0.16));
    h = max(h, leaf(q - vec2<f32>(0.22 * a, 0.2), 0.55, len, 0.16));
    return h;
}

// Flat-topped stroke: a plateau with a rounded shoulder, so the work reads as cast metal with a crisp edge.
fn strap(d: f32, hw: f32) -> f32 {
    let t = clamp(d / max(hw, 1e-4), 0.0, 1.0);
    return 1.0 - t * t * t;
}

// A spiral arm that thins as it winds in, ending in a round eye: hw at the outside.
fn curl(q: vec2<f32>, gap: f32, rmax: f32, turn: f32, hw: f32) -> f32 {
    let r = length(q);
    let taper = 0.35 + 0.65 * clamp(r / rmax, 0.0, 1.0);
    let arm = strap(spiral_dist(q, gap, rmax, turn), hw * taper);
    return max(arm, strap(r, 1.3 * hw));
}

// One half wave of the vine, crest at the origin on the -y side, its hollow towards +y; offsets in band widths.
fn vine_half(q: vec2<f32>, wt: f32) -> f32 {
    let lw = mix(1.0, wt, 0.5);
    // A C-scroll hanging from the crest into the hollow, a leaf springing before it and a ringed eye after it.
    var h = curl(q - vec2<f32>(0.45, 0.04), 0.3, 0.42, 1.0, 0.13 * wt);
    h = max(h, leaf(q - vec2<f32>(-1.05, 0.12), 0.7, 0.45, 0.2 * lw));
    let e = length(q - vec2<f32>(1.5, 0.2));
    h = max(h, 0.9 * max(strap(abs(e - 0.16), 0.065 * wt), strap(e, 0.08 * wt)));
    // A bud on the outer side of the stem, where it heads back across the band.
    h = max(h, 0.85 * leaf(q - vec2<f32>(-2.1, -0.26), -0.35, 0.28, 0.12 * lw));
    return h;
}

// X is along in band widths (centred on the cell), Y across the band (-0.5..0.5), a = cell length in band widths.
fn vine_cell(x: f32, y: f32, a: f32, wt: f32) -> f32 {
    let k = TAU / a;
    let amp = 0.3;
    let s = sin(k * x);
    let wave = amp * s;
    let dwave = amp * k * cos(k * x);
    // The stem swells at the crests and pinches where it crosses the middle, like a pen stroke.
    var h = strap(abs(y - wave) / sqrt(1.0 + dwave * dwave), wt * (0.08 + 0.06 * s * s));
    // The two half waves are a glide reflection of each other.
    h = max(h, vine_half(vec2<f32>(x + 0.25 * a, y), wt));
    h = max(h, vine_half(vec2<f32>(x - 0.25 * a, -y), wt));
    return h;
}

// Relief 0..1 at band position bu (0..1 across) and cell position cx (periods, any range).
fn pattern_at(pattern: u32, bu: f32, cx: f32, a: f32, count: f32, wt: f32) -> f32 {
    let y = bu - 0.5;
    let f = fract(cx);
    let x = (f - 0.5) * a;
    var h = 0.0;
    switch pattern {
        case 1u: {
            // Neighbouring cells too, so features near a cell edge are not cut off.
            h = max(scroll_cell(x, y, a, wt), max(scroll_cell(x - a, y, a, wt), scroll_cell(x + a, y, a, wt)));
        }
        case 2u: {
            h = max(laurel_cell(x, y, a, wt), max(laurel_cell(x - a, y, a, wt), laurel_cell(x + a, y, a, wt)));
        }
        case 3u: {
            let rb = 0.46 * min(1.0, a);
            h = tube(length(vec2<f32>(x, y)), rb);
        }
        case 4u: {
            let t = fract(count * (cx + y / a));
            h = sqrt(max(sin(PI * t), 0.0)) * tube(abs(y), 0.5);
        }
        case 5u: {
            h = sqrt(abs(sin(PI * bu * count)));
        }
        case 6u: {
            let t1 = fract(count * (cx + y / a));
            let t2 = fract(count * (cx - y / a));
            h = min(1.0 - abs(2.0 * t1 - 1.0), 1.0 - abs(2.0 * t2 - 1.0)) * 2.0;
            h = min(h, 1.0);
        }
        case 7u: {
            h = max(vine_cell(x, y, a, wt), max(vine_cell(x - a, y, a, wt), vine_cell(x + a, y, a, wt)));
        }
        default: {}
    }
    return h * smoothstep(0.0, 0.04, bu) * smoothstep(1.0, 0.96, bu);
}

// --------------------------------------------------------------------------------------------------------------------
// Lighting

// Studio surround the metal reflects, as seen by reflection vector r:
// bright soft box on the light's side, mid tone straight back at the viewer, dark floor opposite, faint rim behind.
fn environment(r: vec3<f32>, l: vec3<f32>, rough: f32) -> f32 {
    let lxy = normalize(vec2<f32>(l.x, l.y) + vec2<f32>(1e-5, 0.0));
    let toward = dot(r.xy, lxy);
    let blur = 0.1 + 0.35 * rough;
    let soft_box = smoothstep(0.3 - blur, 0.55 + blur, toward);
    let floor_dark = smoothstep(-0.1 + blur * 0.5, -0.55 - blur, toward);
    let rim = smoothstep(0.1, -0.5, r.z) * smoothstep(0.2, -0.6, toward);
    return 0.72 + 1.1 * soft_box - 0.62 * floor_dark + 0.5 * rim;
}

// A soft studio for tubes, by k = r.l: dark floor, a soft horizon shoulder, a key lobe and a bounce at the far edge.
fn environment_smooth(r: vec3<f32>, l: vec3<f32>) -> f32 {
    let k = dot(r, l);
    let horizon = 0.6 * smoothstep(-0.05, 0.35, k);
    let key = 0.9 * pow(0.5 + 0.5 * k, 6.0);
    let bounce = 0.25 * smoothstep(-0.35, -0.8, k);
    return 0.05 + horizon + key + bounce;
}

// Soft is the blend towards the smooth studio, where the highlight takes the metal's own colour, never white.
fn shade_metal(n: vec3<f32>, base: vec3<f32>, rough: f32, ao: f32, l: vec3<f32>, soft: f32) -> vec3<f32> {
    let v = vec3<f32>(0.0, 0.0, 1.0);
    let r = reflect(-v, n);
    let env = environment(r, l, rough) * g.light2.x;
    let shininess = mix(220.0, 12.0, rough);
    let spec = pow(max(dot(r, l), 0.0), shininess) * (shininess + 2.0) / 30.0;
    let diffuse = 0.18 * max(dot(n, l), 0.0);
    let fresnel = base + (vec3<f32>(1.0) - base) * pow(1.0 - clamp(n.z, 0.0, 1.0), 5.0);
    let crisp = fresnel * (env + diffuse) + base * spec * 0.6 + vec3<f32>(spec) * 0.4;
    let core = 0.6 * pow(max(dot(r, l), 0.0), 24.0);
    let smooth_lit = base * (environment_smooth(r, l) * g.light2.x + core);
    return mix(crisp, smooth_lit, soft) * g.light.w * ao;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn finish(rgb: vec3<f32>, alpha: f32) -> vec4<f32> {
    // Light past full brightness bleeds into the other channels, so hot gold goes to cream rather than lemon.
    let peak = max(rgb.r, max(rgb.g, rgb.b));
    let spill = max(peak - 1.0, 0.0);
    let toned = rgb + vec3<f32>(spill * 0.55);
    var out = clamp(toned, vec3<f32>(0.0), vec3<f32>(1.0));
    if (g.viewport.z > 0.5) {
        out = to_srgb(out);
    }
    return vec4<f32>(out * alpha, alpha);
}

// --------------------------------------------------------------------------------------------------------------------
// Fragment stages

fn shade_panel(pr: Prim, p: vec2<f32>) -> vec4<f32> {
    let lo = pr.seg.xy;
    let hi = pr.seg.zw;
    let inside = min(min(p.x - lo.x, hi.x - p.x), min(p.y - lo.y, hi.y - p.y));
    let cov = clamp(inside / g.view.z + 0.5, 0.0, 1.0);
    var col = pr.color;
    if ((pr.head.w & FLAG_IMAGE) != 0u) {
        let uv = (p - lo) / (pr.mat.zw * pr.mat.y);
        let texel = textureSampleLevel(panel_tex, panel_samp, uv, 0.0);
        col = col * texel;
    }
    var shade = 1.0;
    if (pr.mat.x > 0.0) {
        shade = mix(0.35, 1.0, smoothstep(0.0, pr.mat.x, inside));
    }
    // Panel colours are not lit, so they bypass the tone shoulder.
    var rgb = col.rgb * shade;
    if (g.viewport.z > 0.5) {
        rgb = to_srgb(rgb);
    }
    let alpha = col.a * cov;
    return vec4<f32>(rgb * alpha, alpha);
}

// The light a relief is shaded by: across swings it into a rail's own section, so posts shine as pipes do.
fn relief_light(pr: Prim, geo: Geo) -> vec3<f32> {
    let l = g.light.xyz;
    if (pr.head.x != KIND_RAIL) {
        return l;
    }
    let axis = vec3<f32>(geo.along, 0.0);
    let section = l - axis * dot(l, axis);
    if (length(section) < 1e-4) {
        return l;
    }
    return normalize(mix(l, normalize(section), g.viewport.w));
}

fn shade_relief(pr: Prim, p: vec2<f32>) -> vec4<f32> {
    var geo = geo_of(pr, p);
    if (!geo.keep) {
        return vec4<f32>(0.0);
    }
    let cov = clamp(geo.inside / g.view.z + 0.5, 0.0, 1.0);
    if (cov <= 0.0) {
        return vec4<f32>(0.0);
    }
    if ((pr.head.w & FLAG_FLIP) != 0u) {
        geo.u = 1.0 - geo.u;
        geo.across = -geo.across;
    }
    let w = pr.shape.x;
    let prof = profile_at(pr.head.y, geo.u);
    var h = prof.x;
    var slope_u = prof.y;
    var slope_v = 0.0;
    var orn_ao = 1.0;

    let pattern = pr.head.z;
    if (pattern != 0u && !geo.on_cap) {
        let b0 = pr.orn.x;
        let b1 = pr.orn.y;
        let band = b1 - b0;
        let period = pr.orn.z;
        let depth = pr.orn.w;
        let a = period / max(band * w, 1e-3);
        let bu = (geo.u - b0) / band;
        if (bu > 0.0 && bu < 1.0) {
            let cx = geo.v / period + pr.orn2.x;
            let count = pr.orn2.y;
            let e = 0.01;
            let wt = pr.orn2.w;
            let r0 = pattern_at(pattern, bu, cx, a, count, wt);
            let ru = pattern_at(pattern, bu + e, cx, a, count, wt);
            let rv = pattern_at(pattern, bu, cx + e / a, a, count, wt);
            let amp = depth * band;
            h = h + amp * r0;
            slope_u = slope_u + amp * (ru - r0) / (e * band);
            slope_v = amp * (rv - r0) / (e / a) * w / period;
            // Raised work leaves dirt in the ground around it; engraved work holds it in the cuts.
            let cavity = select(r0, 1.0 - r0, depth > 0.0);
            orn_ao = 1.0 - 0.6 * cavity * smoothstep(0.0, 0.08, bu) * smoothstep(1.0, 0.92, bu);
        }
    }

    let relief = pr.shape.z;
    let grad = (geo.across * slope_u + geo.along * slope_v) * relief;
    let n = normalize(vec3<f32>(-grad, 1.0));
    // Grime settles by height including the relief, so raised work stands up out of it.
    let h_norm = clamp(h / pr.mat.y, 0.0, 1.0);
    let ao = mix(1.0, (0.25 + 0.75 * smoothstep(0.0, 0.85, h_norm)) * orn_ao, pr.mat.x);
    // Smooth is for tubes; knobs keep the crisp studio, whose horizon reads as metal on a ball.
    let soft = select(0.0, g.view.w, pr.head.x == KIND_RAIL);
    let rgb = shade_metal(n, pr.color.rgb, pr.color.a, ao, relief_light(pr, geo), soft);
    return finish(rgb, cov);
}

@fragment
fn fs_main(in: VOut) -> @location(0) vec4<f32> {
    let pr = prims[in.id];
    if (pr.head.x == KIND_PANEL) {
        return shade_panel(pr, in.doc);
    }
    return shade_relief(pr, in.doc);
}

@fragment
fn fs_shadow(in: VOut) -> @location(0) vec4<f32> {
    let pr = prims[in.id];
    let off = shadow_offset(pr);
    let blur = shadow_blur(pr);
    // Sweep the outline from the foot (t = 0) to the full offset, so the shadow stays attached and
    // softens with distance from the element, as a penumbra does.
    let taps = clamp(i32(length(off) / max(0.5 * blur, 2.0 * g.view.z)), 2, 48);
    var a = 0.0;
    for (var i = 0; i <= taps; i = i + 1) {
        let t = f32(i) / f32(taps);
        let geo = geo_of(pr, in.doc - off * t);
        let b = mix(g.view.z, blur, t);
        let cov = select(0.0, smoothstep(-b, b * 0.5, geo.inside), geo.keep);
        a = max(a, cov * mix(1.0, 0.75, t));
    }
    return vec4<f32>(0.0, 0.0, 0.0, a * g.light2.w);
}
