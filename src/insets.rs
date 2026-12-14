// --------------------------------------------------------------------------------------------------------------------
// The margins between the canvas edges and the content area a border goes round, for callers laying out controls
// or a viewport inside it. Only edge pieces count: a rail segment or frame side whose box crosses the canvas centre
// line on one axis while lying wholly to one side of it on the other. Knobs, collars, rings and other short pieces
// are ignored, as are panels (the content shows through those).

use anyhow::{bail, Result};

use crate::document::{Document, Element};

/// Distances in document pixels from each canvas edge to the content area; times the render scale for image pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

/// The box [x0, y0, x1, y1] a straight run of metal covers, and which element it is, for error messages.
struct Piece<'a> {
    kind: &'static str,
    name: &'a str,
    rect: [f32; 4],
}

/// Every rail segment and frame side of the visible elements, as boxes. A slanted segment counts as its bounding box.
fn pieces(doc: &Document) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    for element in &doc.elements {
        match element {
            Element::Rail(r) if !r.hidden => {
                let half = r.width / 2.0;
                let mut segments: Vec<([f32; 2], [f32; 2])> = r.points.windows(2).map(|w| (w[0], w[1])).collect();
                if let (true, Some(&last), Some(&first)) = (r.closed, r.points.last(), r.points.first()) {
                    segments.push((last, first));
                }
                out.extend(segments.into_iter().map(|(a, b)| Piece {
                    kind: "rail",
                    name: &r.name,
                    rect: [a[0].min(b[0]) - half, a[1].min(b[1]) - half, a[0].max(b[0]) + half, a[1].max(b[1]) + half],
                }));
            }
            Element::Frame(f) if !f.hidden => {
                let [x, y, w, h] = f.rect;
                let t = f.width;
                let sides = [[x, y, x + w, y + t], [x, y + h - t, x + w, y + h], [x, y, x + t, y + h], [x + w - t, y, x + w, y + h]];
                out.extend(sides.map(|rect| Piece { kind: "frame", name: &f.name, rect }));
            }
            _ => {}
        }
    }
    out
}

/// The margins of the content area; an edge with no edge piece on it has a margin of 0.
pub fn insets(doc: &Document) -> Result<Insets> {
    let [w, h] = [doc.canvas.width, doc.canvas.height];
    let [cx, cy] = [w / 2.0, h / 2.0];
    let mut insets = Insets::default();
    for Piece { kind, name, rect: [x0, y0, x1, y1] } in pieces(doc) {
        let across_x = x0 < cx && cx < x1;
        let across_y = y0 < cy && cy < y1;
        match (across_x, across_y) {
            (true, true) => bail!("{kind} \"{name}\" covers the middle of the canvas, so the border has no inside"),
            (true, false) if y1 <= cy => insets.top = insets.top.max(y1),
            (true, false) => insets.bottom = insets.bottom.max(h - y0),
            (false, true) if x1 <= cx => insets.left = insets.left.max(x1),
            (false, true) => insets.right = insets.right.max(w - x0),
            (false, false) => {}
        }
    }
    Ok(insets)
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fit;

    fn sample(name: &str) -> Document {
        Document::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("data/borders").join(name)).unwrap()
    }

    fn with_elements(width: f32, height: f32, elements: &str) -> Document {
        Document::from_json(&format!(
            r#"{{ "version": 1, "canvas": {{ "width": {width}, "height": {height} }}, "elements": [{elements}] }}"#
        ))
        .unwrap()
    }

    fn all(v: f32) -> Insets {
        Insets { left: v, right: v, top: v, bottom: v }
    }

    #[test]
    fn a_frame_border_is_inset_to_its_innermost_frame_edge() {
        assert_eq!(insets(&sample("picture_frame.json")).unwrap(), all(70.0));
        assert_eq!(insets(&sample("ui_frame.json")).unwrap(), all(39.0));
    }

    #[test]
    fn rails_and_posts_make_the_edges_and_short_pieces_do_not_count() {
        // The pipes reach 34 in, the posts 20; the collars on the pipe ends reach 36.5 but are short pieces.
        assert_eq!(insets(&sample("s1_panel.json")).unwrap(), Insets { left: 20.0, right: 20.0, top: 34.0, bottom: 34.0 });
    }

    #[test]
    fn fitting_keeps_the_margins_of_the_framed_samples() {
        for name in ["picture_frame.json", "s1_panel.json", "ui_frame.json"] {
            let doc = sample(name);
            let before = insets(&doc).unwrap();
            let [w, h] = [doc.canvas.width, doc.canvas.height];
            let [min_w, min_h] = fit::min_size(&doc);
            for [fw, fh] in [[w * 1.5, h * 1.25], [min_w, min_h]] {
                assert_eq!(insets(&fit::fit(&doc, fw, fh).unwrap()).unwrap(), before, "{name} at {fw}x{fh}");
            }
        }
    }

    #[test]
    fn knobs_hidden_pieces_and_panels_are_ignored() {
        let doc = with_elements(
            200.0,
            100.0,
            r#"{ "type": "knob", "center": [100, 50], "radius": 30 },
               { "type": "rail", "points": [[0, 50], [200, 50]], "width": 10, "hidden": true },
               { "type": "panel", "rect": [0, 0, 200, 100] }"#,
        );
        assert_eq!(insets(&doc).unwrap(), Insets::default());
    }

    #[test]
    fn a_closed_rail_counts_every_side_including_the_closing_one() {
        let doc = with_elements(
            200.0,
            100.0,
            r#"{ "type": "rail", "points": [[10, 10], [190, 10], [190, 90], [10, 90]], "closed": true, "width": 8 }"#,
        );
        assert_eq!(insets(&doc).unwrap(), all(14.0));
    }

    #[test]
    fn metal_across_the_middle_means_no_inside_and_names_the_piece() {
        let doc = with_elements(200.0, 100.0, r#"{ "type": "rail", "name": "divider", "points": [[0, 50], [200, 50]], "width": 6 }"#);
        let err = insets(&doc).unwrap_err().to_string();
        assert!(err.contains("rail \"divider\""), "{err}");
    }
}
