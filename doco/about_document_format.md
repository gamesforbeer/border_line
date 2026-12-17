# The border document format

A border is a JSON file: a canvas, a light, optional named materials and profiles, and an
ordered list of elements. The model is `src/document.rs`; parsing is strict
(`deny_unknown_fields`), so a misspelt key is an error rather than being silently ignored. Worked
examples are in `data/borders/`.

## Conventions

- **Units** are document pixels, y down. Exporting at `--scale 2` gives twice the pixels.
- **Colours** are sRGB hex strings: `"#e8a83c"`, or `"#rrggbbaa"` with alpha.
- **Draw order** is list order: later elements sit on top and cast their shadows onto
  earlier ones. The editor's list shows the top of the stack first.
- **Image paths** are relative to the document's own folder. A program embedding a border can
  supply the image bytes instead, under the same name (`Border::with_image`).
- **Profile coordinates**: `u` runs 0..1 across the moulding from the *left of travel* to the
  right; `h` is height, in units of the moulding's width. For a frame (drawn clockwise), u = 0
  is the outside edge and u = 1 the inside (sight) edge. A knob revolves the u = 0.5..1 half.

## Top level

```json
{
  "version": 1,
  "canvas": { "width": 1600, "height": 150, "background": "#2a1d18" },
  "light": { ... },
  "materials": { "dark_gold": { "color": "#b08030", "roughness": 0.4, "grime": 0.6 } },
  "profiles": { "my_bead": { "points": [[0, 0], [0.5, 0.3], [1, 0]], "smooth": true } },
  "elements": [ ... ]
}
```

`version` must be 1. A canvas background with zero alpha gives a transparent export.

## Canvas and fitting

| Field        | Default          | Meaning                                                    |
|--------------|------------------|------------------------------------------------------------|
| `width`, `height` | required    | Canvas size in document pixels.                            |
| `background` | transparent      | Fill behind everything.                                    |
| `stretch_x`  | middle third     | `[from, to]`: the span of x that grows or shrinks on a fit. |
| `stretch_y`  | middle third     | The same for y.                                            |

Fitting (`Border::fit_to`, `render --size WxH`, the editor's Canvas > Fit) remaps every point on
each axis: before `from` it stays put, after `to` it moves by the change in size, and inside the
span it spreads out linearly. Rail points, frame and panel corners and knob centres move; widths,
radii, insets, profile heights and ornament periods do not, so rails and frames get longer and
the ornament refits along them. Image panels show more or less of their tiled image.

The smallest size a document fits is its size minus the span (`Border::min_size`). A span of
zero width can grow but not shrink. Fitting also fails if a frame would get too short to keep its
sides apart. The fitted document records its moved spans, so fitting it again composes exactly;
`Border` always fits from the document as loaded in any case.

Put spans where there is nothing but straight run: between the corner pieces of a frame, between
the posts of a rail panel. A knob inside a span moves proportionally (one in the middle stays in
the middle).

## Light

| Field             | Default | Meaning                                                    |
|-------------------|---------|------------------------------------------------------------|
| `azimuth_deg`     | 120     | Where the light comes from, anticlockwise from screen right (135 = top left). |
| `elevation_deg`   | 50      | Height above the page; 90 is straight on.                 |
| `intensity`       | 1.0     | Overall brightness of the metal.                           |
| `environment`     | 1.0     | Strength of the studio surround the metal reflects.        |
| `shadow_length`   | 0.8     | Cast shadow length, times each element's height.           |
| `shadow_softness` | 0.6     | Shadow blur, times each element's height.                  |
| `shadow_opacity`  | 0.6     | 0..1.                                                      |
| `across`          | 0       | 0..1: how far each rail turns the light into its own cross-section. At 0 there is one true light, so a post running towards it looks flat beside the pipes across it; towards 1 every rail gets the same highlight stripe, as an illustrator would draw it. Knobs and shadows are unaffected. |
| `smooth`          | 0       | 0..1, rails only: blend from the crisp studio (a bright soft box, a hot white highlight line, bright grazing edges) to a soft metal one: a gradual roll from a dark floor through a soft horizon to a highlight in the metal's own colour, with a reflected lip at the dark edge. Knobs keep the crisp studio, which reads better on a ball. |

## Materials

Built-in: `gold`, `old_gold`, `brass`, `bronze`, `copper`, `silver`, `iron`. A document
material with the same name overrides the built-in one. Fields: `color`, `roughness` (0 mirror ..
1 satin), `grime` (darkening in the low parts of the profile and around ornament, 0..1).

## Profiles

Built-in (see `BUILTIN_PROFILES` in `src/profile.rs` for the one-line descriptions):
`round`, `flat`, `ridge`, `rim_flat`, `reeded`, `picture_frame`, `cornice`, `ogee`, `cove`,
`collar`, `dome`, `flared`. A custom profile is `points` (`[u, h]` pairs) with `smooth`
choosing a smooth curve through the points (cubic Hermite, Catmull-Rom tangents) over straight facets.

## Elements

Every element takes an optional `name` and `hidden`.

**rail**: an extrusion along a polyline, with mitred joins.
`points` (2+), `width`, `closed` (default false), `caps` (`round` | `butt`, open rails only),
`profile` (default `round`), `material` (default `gold`), `height` (relief multiplier, default 1),
`flip` (mirror the profile), `ornament`.

**frame**: a mitred rectangle. `rect` `[x, y, w, h]` is the outer edge; `width`, `profile`,
`material`, `height`, `flip`, `ornament` as for a rail.

**knob**: a revolved profile (a sphere, boss, rosette or flared bevel). `center`, `radius`,
`profile`, `material`, `height`, `ornament` (runs around the circumference).

**panel**: a flat fill, unlit. `rect`, `color` (also the tint on the image), `image` (a PNG,
tiled), `image_scale`, `inset` (width of the darkening around the inside edge).

## Ornament

Relief laid over part of the profile and repeated along the length.

| Field     | Default   | Meaning                                                          |
|-----------|-----------|------------------------------------------------------------------|
| `pattern` | `scroll`  | `scroll`, `vine`, `laurel`, `beads`, `rope`, `flutes`, `knurl`.  |
| `band`    | [0.2, 0.8]| The part of the profile it covers, in u.                         |
| `period`  | 48        | Repeat length in pixels.                                         |
| `depth`   | 0.25      | Relief height as a fraction of the band width. Negative engraves (and turns `flutes` from reeds into flutes). |
| `count`   | 3         | Strands for `rope`, grooves for `flutes`, diamonds for `knurl`.  |
| `phase`   | 0         | Shift along the length, in periods.                              |
| `weight`  | 1         | Stroke thickness for `scroll`, `vine` and `laurel` (0.2..4).     |
| `fit`     | true      | Stretch the period so each straight run holds whole repeats, so mitres meet cleanly. |
