// --------------------------------------------------------------------------------------------------------------------
// The editor's side panels: element list, property inspector, light, canvas, materials and profiles.

use std::path::Path;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2 as EVec2};
use strum::IntoEnumIterator;

use crate::color::Rgba;
use crate::document::{Canvas, Caps, Document, Element, Frame, Knob, Light, Material, Ornament, Panel, Pattern, ProfileSpec, Rail};
use crate::geom::Vec2;
use crate::images::relative_path;
use crate::fit;
use crate::library;
use crate::profile::ProfileTable;

const ACCENT: Color32 = Color32::from_rgb(90, 170, 255);

// --------------------------------------------------------------------------------------------------------------------
// Element list

/// New elements of each kind, placed around a point.
pub fn new_element(kind: &str, at: Vec2) -> Element {
    match kind {
        "frame" => Element::Frame(Frame {
            name: "frame".into(),
            hidden: false,
            rect: [at.x - 150.0, at.y - 100.0, 300.0, 200.0],
            width: 40.0,
            profile: "picture_frame".into(),
            material: "gold".into(),
            height: 1.0,
            flip: false,
            ornament: Some(Ornament { pattern: Pattern::Laurel, band: [0.56, 0.84], period: 36.0, ..Default::default() }),
        }),
        "knob" => Element::Knob(Knob {
            name: "knob".into(),
            hidden: false,
            center: at.arr(),
            radius: 16.0,
            profile: "round".into(),
            material: "gold".into(),
            height: 1.0,
            ornament: None,
        }),
        "panel" => Element::Panel(Panel {
            name: "panel".into(),
            hidden: false,
            rect: [at.x - 100.0, at.y - 60.0, 200.0, 120.0],
            color: Rgba::rgb(255, 255, 255),
            image: None,
            image_scale: 1.0,
            inset: 0.0,
        }),
        _ => Element::Rail(Rail {
            name: "rail".into(),
            hidden: false,
            points: vec![[at.x - 100.0, at.y], [at.x + 100.0, at.y]],
            closed: false,
            width: 14.0,
            caps: Caps::Round,
            profile: "round".into(),
            material: "gold".into(),
            height: 1.0,
            flip: false,
            ornament: None,
        }),
    }
}

fn kind_label(el: &Element) -> &'static str {
    match el {
        Element::Rail(_) => "rail",
        Element::Frame(_) => "frame",
        Element::Knob(_) => "knob",
        Element::Panel(_) => "panel",
    }
}

/// The ordered element list with add, reorder, duplicate and delete.
pub fn element_list(ui: &mut egui::Ui, doc: &mut Document, selected: &mut Option<usize>, drop_point: Vec2) {
    ui.horizontal_wrapped(|ui| {
        for kind in ["rail", "frame", "knob", "panel"] {
            if ui.button(format!("+ {kind}")).on_hover_text(format!("Add a {kind} at the middle of the view")).clicked() {
                doc.elements.push(new_element(kind, drop_point));
                *selected = Some(doc.elements.len() - 1);
            }
        }
    });
    ui.horizontal(|ui| {
        let sel = selected.filter(|&i| i < doc.elements.len());
        ui.add_enabled_ui(sel.is_some(), |ui| {
            if ui.button("Up").on_hover_text("Draw later (on top)").clicked() {
                if let Some(i) = sel.filter(|&i| i + 1 < doc.elements.len()) {
                    doc.elements.swap(i, i + 1);
                    *selected = Some(i + 1);
                }
            }
            if ui.button("Down").on_hover_text("Draw earlier (underneath)").clicked() {
                if let Some(i) = sel.filter(|&i| i > 0) {
                    doc.elements.swap(i, i - 1);
                    *selected = Some(i - 1);
                }
            }
            if ui.button("Dup").on_hover_text("Duplicate (Ctrl+D)").clicked() {
                duplicate(doc, selected);
            }
            if ui.button("Del").on_hover_text("Delete (Del)").clicked() {
                delete(doc, selected);
            }
        });
    });
    ui.separator();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        // Top of the list is the top of the stack, as in a layers panel.
        for i in (0..doc.elements.len()).rev() {
            ui.horizontal(|ui| {
                let el = &mut doc.elements[i];
                let mut visible = !el.hidden();
                if ui.checkbox(&mut visible, "").on_hover_text("Visible").changed() {
                    *el.hidden_mut() = !visible;
                }
                let text = if el.name().is_empty() { kind_label(el).to_string() } else { el.name().to_string() };
                if ui.selectable_label(*selected == Some(i), text).on_hover_text(kind_label(el)).clicked() {
                    *selected = Some(i);
                }
            });
        }
    });
}

pub fn duplicate(doc: &mut Document, selected: &mut Option<usize>) {
    if let Some(i) = selected.filter(|&i| i < doc.elements.len()) {
        let mut copy = doc.elements[i].clone();
        copy.translate(Vec2::new(10.0, 10.0));
        doc.elements.insert(i + 1, copy);
        *selected = Some(i + 1);
    }
}

pub fn delete(doc: &mut Document, selected: &mut Option<usize>) {
    if let Some(i) = selected.filter(|&i| i < doc.elements.len()) {
        doc.elements.remove(i);
        *selected = if doc.elements.is_empty() { None } else { Some(i.saturating_sub(1)) };
    }
}

// --------------------------------------------------------------------------------------------------------------------
// Small widgets

fn drag(ui: &mut egui::Ui, value: &mut f32, speed: f64) -> egui::Response {
    ui.add(egui::DragValue::new(value).speed(speed).max_decimals(2))
}

fn point_row(ui: &mut egui::Ui, p: &mut [f32; 2]) {
    drag(ui, &mut p[0], 1.0);
    drag(ui, &mut p[1], 1.0);
}

fn rect_rows(ui: &mut egui::Ui, rect: &mut [f32; 4]) {
    ui.label("position");
    ui.horizontal(|ui| {
        drag(ui, &mut rect[0], 1.0);
        drag(ui, &mut rect[1], 1.0);
    });
    ui.end_row();
    ui.label("size");
    ui.horizontal(|ui| {
        drag(ui, &mut rect[2], 1.0);
        drag(ui, &mut rect[3], 1.0);
    });
    ui.end_row();
}

fn rgba_button(ui: &mut egui::Ui, color: &mut Rgba) -> egui::Response {
    ui.color_edit_button_srgba_unmultiplied(&mut color.0)
}

fn rgb_button(ui: &mut egui::Ui, color: &mut Rgba) -> egui::Response {
    let mut rgb = [color.0[0], color.0[1], color.0[2]];
    let resp = ui.color_edit_button_srgb(&mut rgb);
    color.0[..3].copy_from_slice(&rgb);
    resp
}

fn name_combo(ui: &mut egui::Ui, id: &str, value: &mut String, names: &[String], blurb: impl Fn(&str) -> Option<&'static str>) {
    let known = names.contains(value);
    let shown = if known { value.clone() } else { format!("{value} (missing)") };
    egui::ComboBox::from_id_salt(id).selected_text(shown).show_ui(ui, |ui| {
        for name in names {
            let resp = ui.selectable_value(value, name.clone(), name);
            if let Some(text) = blurb(name) {
                resp.on_hover_text(text);
            }
        }
    });
}

// --------------------------------------------------------------------------------------------------------------------
// Element inspector

/// Property editor for one element. doc_dir is where relative image paths resolve from.
pub fn element_inspector(ui: &mut egui::Ui, doc: &mut Document, index: usize, doc_dir: Option<&Path>) {
    let profile_names = library::profile_names(doc);
    let material_names = library::material_names(doc);
    let doc_snapshot = doc.clone();
    let Some(el) = doc.elements.get_mut(index) else {
        ui.label("Nothing selected.");
        return;
    };
    egui::Grid::new("element_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("type");
        ui.label(kind_label(el));
        ui.end_row();
        ui.label("name");
        ui.text_edit_singleline(el.name_mut());
        ui.end_row();
        match el {
            Element::Rail(r) => rail_rows(ui, r),
            Element::Frame(f) => {
                rect_rows(ui, &mut f.rect);
                ui.label("width");
                drag(ui, &mut f.width, 0.5);
                ui.end_row();
            }
            Element::Knob(k) => {
                ui.label("centre");
                ui.horizontal(|ui| point_row(ui, &mut k.center));
                ui.end_row();
                ui.label("radius");
                drag(ui, &mut k.radius, 0.25);
                ui.end_row();
            }
            Element::Panel(p) => panel_rows(ui, p, doc_dir),
        }
    });
    let is_rail = matches!(el, Element::Rail(_));
    if let Element::Rail(r) = el {
        rail_points(ui, r);
    }
    let Some(look) = el.look_mut() else { return };
    ui.separator();
    egui::Grid::new("look_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("profile");
        name_combo(ui, "profile_combo", look.profile, &profile_names, library::profile_blurb);
        ui.end_row();
        ui.label("material");
        name_combo(ui, "material_combo", look.material, &material_names, |_| None);
        ui.end_row();
        ui.label("height").on_hover_text("Relief multiplier: steeper shading and longer shadows above 1");
        ui.add(egui::Slider::new(look.height, 0.0..=3.0));
        ui.end_row();
        if let Some(flip) = look.flip {
            ui.label("flip");
            ui.checkbox(flip, "").on_hover_text("Mirror the profile across the moulding");
            ui.end_row();
        }
    });
    match library::profile_table(&doc_snapshot, look.profile) {
        Ok(table) => {
            let band = look.ornament.as_ref().map(|o| o.band);
            profile_plot(ui, &table, None, band, false);
        }
        Err(e) => {
            ui.colored_label(Color32::LIGHT_RED, e);
        }
    }
    ornament_editor(ui, look.ornament, is_rail);
}

fn rail_rows(ui: &mut egui::Ui, r: &mut Rail) {
    ui.label("width");
    drag(ui, &mut r.width, 0.5);
    ui.end_row();
    ui.label("closed");
    ui.checkbox(&mut r.closed, "").on_hover_text("Join the last point back to the first");
    ui.end_row();
    ui.label("caps");
    ui.add_enabled_ui(!r.closed, |ui| {
        egui::ComboBox::from_id_salt("caps").selected_text(r.caps.to_string()).show_ui(ui, |ui| {
            for caps in Caps::iter() {
                ui.selectable_value(&mut r.caps, caps, caps.to_string());
            }
        });
    });
    ui.end_row();
}

fn rail_points(ui: &mut egui::Ui, r: &mut Rail) {
    egui::CollapsingHeader::new(format!("points ({})", r.points.len())).id_salt("rail_points").show(ui, |ui| {
        let mut remove = None;
        for (i, p) in r.points.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.label(format!("{i}"));
                point_row(ui, p);
                if ui.small_button("x").on_hover_text("Remove this point").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove.filter(|_| r.points.len() > 2) {
            r.points.remove(i);
        }
        if ui.button("+ point").on_hover_text("Extend past the last point").clicked() {
            let n = r.points.len();
            let last = Vec2::from_arr(r.points[n - 1]);
            let prev = if n > 1 { Vec2::from_arr(r.points[n - 2]) } else { last - Vec2::new(50.0, 0.0) };
            r.points.push((last + (last - prev)).arr());
        }
    });
}

fn panel_rows(ui: &mut egui::Ui, p: &mut Panel, doc_dir: Option<&Path>) {
    rect_rows(ui, &mut p.rect);
    ui.label("colour");
    rgba_button(ui, &mut p.color).on_hover_text("Fill colour, or the tint on the image");
    ui.end_row();
    ui.label("image");
    ui.horizontal(|ui| {
        let mut text = p.image.clone().unwrap_or_default();
        if ui.add(egui::TextEdit::singleline(&mut text).desired_width(120.0)).changed() {
            p.image = (!text.is_empty()).then_some(text);
        }
        if ui.button("...").on_hover_text("Pick a PNG").clicked() {
            if let Some(picked) = rfd::FileDialog::new().add_filter("PNG image", &["png"]).pick_file() {
                let rel = doc_dir.and_then(|dir| relative_path(dir, &picked)).unwrap_or(picked);
                p.image = Some(rel.to_string_lossy().into_owned());
            }
        }
        if p.image.is_some() && ui.button("x").on_hover_text("No image").clicked() {
            p.image = None;
        }
    });
    ui.end_row();
    ui.label("image scale");
    ui.add(egui::Slider::new(&mut p.image_scale, 0.1..=4.0).logarithmic(true));
    ui.end_row();
    ui.label("inset");
    drag(ui, &mut p.inset, 0.25).on_hover_text("Darkening around the inside edge, pixels");
    ui.end_row();
}

fn ornament_editor(ui: &mut egui::Ui, ornament: &mut Option<Ornament>, is_rail: bool) {
    let mut on = ornament.is_some();
    if ui.checkbox(&mut on, "ornament").changed() {
        *ornament = on.then(Ornament::default);
    }
    let Some(orn) = ornament else { return };
    egui::Grid::new("ornament_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("pattern");
        egui::ComboBox::from_id_salt("pattern").selected_text(orn.pattern.to_string()).show_ui(ui, |ui| {
            for pattern in Pattern::iter() {
                ui.selectable_value(&mut orn.pattern, pattern, pattern.to_string());
            }
        });
        ui.end_row();
        ui.label("band").on_hover_text("Part of the profile it covers, 0..1 across");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut orn.band[0]).speed(0.005).range(0.0..=1.0));
            ui.add(egui::DragValue::new(&mut orn.band[1]).speed(0.005).range(0.0..=1.0));
        });
        ui.end_row();
        ui.label("period").on_hover_text("Repeat length, pixels");
        ui.add(egui::DragValue::new(&mut orn.period).speed(0.5).range(2.0..=2000.0));
        ui.end_row();
        ui.label("depth").on_hover_text("Relief height as a fraction of the band width; negative engraves");
        ui.add(egui::Slider::new(&mut orn.depth, -0.5..=0.5));
        ui.end_row();
        if matches!(orn.pattern, Pattern::Rope | Pattern::Flutes | Pattern::Knurl) {
            ui.label("count");
            ui.add(egui::DragValue::new(&mut orn.count).range(1..=24));
            ui.end_row();
        }
        if matches!(orn.pattern, Pattern::Scroll | Pattern::Vine | Pattern::Laurel) {
            ui.label("weight").on_hover_text("Stroke thickness, 1 = as drawn");
            ui.add(egui::Slider::new(&mut orn.weight, 0.2..=4.0));
            ui.end_row();
        }
        ui.label("phase").on_hover_text("Shift along the length, in periods");
        ui.add(egui::DragValue::new(&mut orn.phase).speed(0.01));
        ui.end_row();
        if is_rail {
            ui.label("fit");
            ui.checkbox(&mut orn.fit, "").on_hover_text("Stretch so each straight run holds whole repeats");
            ui.end_row();
        }
    });
}

// --------------------------------------------------------------------------------------------------------------------
// Profile plot

/// Draws h(u); with points it also lets them be dragged. Returns true if a point moved.
pub fn profile_plot(
    ui: &mut egui::Ui,
    table: &ProfileTable,
    points: Option<&mut Vec<[f32; 2]>>,
    band: Option<[f32; 2]>,
    tall: bool,
) -> bool {
    let width = ui.available_width().clamp(120.0, 400.0);
    let height = if tall { 140.0 } else { 70.0 };
    let (rect, response) = ui.allocate_exact_size(EVec2::new(width, height), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
    let top = table.max_height.max(0.3) * 1.1;
    let to_screen = |u: f32, h: f32| Pos2::new(rect.left() + u * rect.width(), rect.bottom() - 4.0 - h / top * (rect.height() - 8.0));
    let from_screen = |p: Pos2| {
        [((p.x - rect.left()) / rect.width()).clamp(0.0, 1.0), ((rect.bottom() - 4.0 - p.y) / (rect.height() - 8.0) * top).max(0.0)]
    };
    if let Some([u0, u1]) = band {
        let band_rect = Rect::from_x_y_ranges(to_screen(u0, 0.0).x..=to_screen(u1, 0.0).x, rect.y_range());
        painter.rect_filled(band_rect, 0.0, ACCENT.gamma_multiply(0.15));
    }
    let curve: Vec<Pos2> = (0..=100).map(|i| i as f32 / 100.0).map(|u| to_screen(u, table.height_at(u))).collect();
    painter.add(egui::Shape::line(curve, Stroke::new(1.5, Color32::from_rgb(230, 180, 80))));
    painter.line_segment([to_screen(0.0, 0.0), to_screen(1.0, 0.0)], Stroke::new(1.0, Color32::GRAY));

    let Some(points) = points else { return false };
    let mut moved = false;
    let grab = ui.id().with("profile_grab");
    let mut held: Option<usize> = ui.data(|d| d.get_temp(grab));
    if response.drag_started() {
        held = response.interact_pointer_pos().and_then(|pos| {
            points
                .iter()
                .enumerate()
                .map(|(i, p)| (i, to_screen(p[0], p[1]).distance(pos)))
                .filter(|(_, d)| *d < 10.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        });
    }
    if response.dragged() {
        if let (Some(i), Some(pos)) = (held, response.interact_pointer_pos()) {
            if let Some(p) = points.get_mut(i) {
                *p = from_screen(pos);
                moved = true;
            }
        }
    }
    if response.drag_stopped() {
        held = None;
    }
    ui.data_mut(|d| d.insert_temp(grab, held));
    for (i, p) in points.iter().enumerate() {
        let colour = if held == Some(i) { Color32::WHITE } else { ACCENT };
        painter.circle_filled(to_screen(p[0], p[1]), 4.0, colour);
    }
    moved
}

// --------------------------------------------------------------------------------------------------------------------
// Light, canvas

/// Light controls, led by a dial: angle is the azimuth, distance from the rim is the elevation.
pub fn light_editor(ui: &mut egui::Ui, light: &mut Light) {
    let size = 120.0;
    let (rect, response) = ui.allocate_exact_size(EVec2::splat(size), Sense::click_and_drag());
    let centre = rect.center();
    let radius = size * 0.5 - 6.0;
    let painter = ui.painter_at(rect);
    painter.circle_filled(centre, radius, ui.visuals().extreme_bg_color);
    painter.circle_stroke(centre, radius, Stroke::new(1.0, Color32::GRAY));
    painter.circle_stroke(centre, radius * 0.5, Stroke::new(0.5, Color32::DARK_GRAY));
    if let Some(pos) = response.interact_pointer_pos().filter(|_| response.dragged() || response.clicked()) {
        let d = (pos - centre) / radius;
        light.azimuth_deg = (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0);
        light.elevation_deg = (90.0 * (1.0 - d.length().min(1.0))).max(1.0);
    }
    let (az, el) = (light.azimuth_deg.to_radians(), light.elevation_deg);
    let reach = radius * (1.0 - el / 90.0);
    let dot = centre + EVec2::new(az.cos(), -az.sin()) * reach;
    painter.line_segment([centre, dot], Stroke::new(1.0, Color32::from_rgb(255, 220, 120)));
    painter.circle_filled(dot, 6.0, Color32::from_rgb(255, 220, 120));
    response.on_hover_text("Drag to move the light: round the dial for direction, towards the middle for height");

    egui::Grid::new("light_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("azimuth");
        ui.add(egui::Slider::new(&mut light.azimuth_deg, 0.0..=360.0).suffix(" deg"));
        ui.end_row();
        ui.label("elevation");
        ui.add(egui::Slider::new(&mut light.elevation_deg, 1.0..=90.0).suffix(" deg"));
        ui.end_row();
        ui.label("intensity");
        ui.add(egui::Slider::new(&mut light.intensity, 0.0..=3.0));
        ui.end_row();
        ui.label("environment");
        ui.add(egui::Slider::new(&mut light.environment, 0.0..=2.0));
        ui.end_row();
        ui.label("across").on_hover_text("Turn the light across each rail, so posts and pipes shine alike");
        ui.add(egui::Slider::new(&mut light.across, 0.0..=1.0));
        ui.end_row();
        ui.label("smooth").on_hover_text("Soft studio: gentler gradients round pipes and posts, no hard highlight line");
        ui.add(egui::Slider::new(&mut light.smooth, 0.0..=1.0));
        ui.end_row();
        ui.label("shadow length");
        ui.add(egui::Slider::new(&mut light.shadow_length, 0.0..=4.0));
        ui.end_row();
        ui.label("shadow blur");
        ui.add(egui::Slider::new(&mut light.shadow_softness, 0.0..=3.0));
        ui.end_row();
        ui.label("shadow opacity");
        ui.add(egui::Slider::new(&mut light.shadow_opacity, 0.0..=1.0));
        ui.end_row();
    });
}

pub fn canvas_editor(ui: &mut egui::Ui, doc: &mut Document) {
    let canvas = &mut doc.canvas;
    egui::Grid::new("canvas_grid").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("size");
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut canvas.width).speed(1.0).range(1.0..=16384.0));
            ui.add(egui::DragValue::new(&mut canvas.height).speed(1.0).range(1.0..=16384.0));
        })
        .response
        .on_hover_text("Resizes the canvas only; Fit below also moves the elements");
        ui.end_row();
        ui.label("background");
        rgba_button(ui, &mut canvas.background).on_hover_text("Zero alpha gives a transparent export");
        ui.end_row();
        let (width, height) = (canvas.width, canvas.height);
        let default_x = [width / 3.0, width * 2.0 / 3.0];
        let default_y = [height / 3.0, height * 2.0 / 3.0];
        stretch_row(ui, "stretch x", &mut canvas.stretch_x, default_x, width);
        stretch_row(ui, "stretch y", &mut canvas.stretch_y, default_y, height);
    });

    ui.separator();
    ui.label("Fit: make rails and frames longer or shorter to reach a new size; nothing is scaled.");
    let id = ui.id().with("fit_target");
    let mut target: [f32; 2] = ui.data(|d| d.get_temp(id)).unwrap_or([doc.canvas.width, doc.canvas.height]);
    let [min_w, min_h] = fit::min_size(doc);
    let mut message: Option<String> = ui.data(|d| d.get_temp(id.with("message")));
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut target[0]).speed(1.0).range(1.0..=16384.0));
        ui.add(egui::DragValue::new(&mut target[1]).speed(1.0).range(1.0..=16384.0));
        let hint = format!("Smallest this border fits: {min_w:.0} x {min_h:.0}");
        if ui.button("Fit").on_hover_text(hint).clicked() {
            match fit::fit(doc, target[0], target[1]) {
                Ok(fitted) => {
                    *doc = fitted;
                    message = None;
                }
                Err(e) => {
                    log::warn!("fit: {e:#}");
                    message = Some(format!("{e:#}"));
                }
            }
        }
    });
    if let Some(text) = &message {
        ui.colored_label(Color32::from_rgb(230, 120, 90), text);
    }
    ui.data_mut(|d| {
        d.insert_temp(id, target);
        d.insert_temp(id.with("message"), message);
    });
}

/// One stretch span: the default middle third until ticked, then two editable edges.
fn stretch_row(ui: &mut egui::Ui, label: &str, span: &mut Option<[f32; 2]>, default: [f32; 2], len: f32) {
    ui.label(label).on_hover_text("The part of the canvas that grows or shrinks when the border is fitted");
    ui.horizontal(|ui| {
        let mut custom = span.is_some();
        if ui.checkbox(&mut custom, "").on_hover_text("Off: the middle third").changed() {
            *span = custom.then_some(default);
        }
        match span {
            Some([from, to]) => {
                ui.add(egui::DragValue::new(from).speed(1.0).range(0.0..=len));
                ui.add(egui::DragValue::new(to).speed(1.0).range(0.0..=len));
                if *to < *from {
                    std::mem::swap(from, to);
                }
            }
            None => {
                ui.weak(format!("{:.0} .. {:.0}", default[0], default[1]));
            }
        }
    });
    ui.end_row();
}

// --------------------------------------------------------------------------------------------------------------------
// Materials and profiles

fn unique_name(base: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base}_{i}")).find(|n| !taken(n)).unwrap_or_else(|| base.to_string())
}

pub fn materials_editor(ui: &mut egui::Ui, doc: &mut Document) {
    ui.label("Built-in materials can be copied into the document and edited there.");
    let mut copy: Option<(String, Material)> = None;
    ui.horizontal_wrapped(|ui| {
        for (name, mat) in library::builtin_materials() {
            if ui.button(name).on_hover_text("Copy into this document to edit").clicked() {
                copy = Some((name.to_string(), mat));
            }
        }
    });
    if let Some((name, mat)) = copy {
        let name = unique_name(&name, |n| doc.materials.contains_key(n));
        doc.materials.insert(name, mat);
    }
    ui.separator();
    let mut remove = None;
    for (name, mat) in doc.materials.iter_mut() {
        ui.horizontal(|ui| {
            rgb_button(ui, &mut mat.color);
            ui.label(name);
            if ui.small_button("x").on_hover_text("Delete; elements using it will report it missing").clicked() {
                remove = Some(name.clone());
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::Slider::new(&mut mat.roughness, 0.0..=1.0).text("rough"));
        });
        ui.horizontal(|ui| {
            ui.add(egui::Slider::new(&mut mat.grime, 0.0..=1.0).text("grime"));
        });
    }
    if let Some(name) = remove {
        doc.materials.remove(&name);
    }
}

/// Custom profile editing: copy a built-in into editable points, then drag them on the plot.
pub fn profiles_editor(ui: &mut egui::Ui, doc: &mut Document) {
    ui.label("Copy a built-in to get editable points.");
    let mut copy: Option<String> = None;
    egui::ComboBox::from_id_salt("profile_copy").selected_text("copy built-in...").show_ui(ui, |ui| {
        for (name, blurb, _) in crate::profile::BUILTIN_PROFILES {
            if ui.selectable_label(false, *name).on_hover_text(*blurb).clicked() {
                copy = Some(name.to_string());
            }
        }
    });
    if let Some(name) = copy {
        if let Ok(table) = library::profile_table(doc, &name) {
            let points = (0..=16).map(|i| i as f32 / 16.0).map(|u| [u, table.height_at(u)]).collect();
            let new_name = unique_name(&format!("{name}_custom"), |n| doc.profiles.contains_key(n));
            doc.profiles.insert(new_name, ProfileSpec { points, smooth: true });
        }
    }
    ui.separator();
    let mut remove = None;
    for (name, spec) in doc.profiles.iter_mut() {
        ui.horizontal(|ui| {
            ui.strong(name);
            ui.checkbox(&mut spec.smooth, "smooth");
            if ui.small_button("+").on_hover_text("Add a point in the widest gap").clicked() {
                spec.points.sort_by(|a, b| a[0].total_cmp(&b[0]));
                let gap = spec.points.windows(2).enumerate().max_by(|a, b| (a.1[1][0] - a.1[0][0]).total_cmp(&(b.1[1][0] - b.1[0][0])));
                if let Some((i, w)) = gap {
                    spec.points.insert(i + 1, [(w[0][0] + w[1][0]) * 0.5, (w[0][1] + w[1][1]) * 0.5]);
                }
            }
            if ui.small_button("-").on_hover_text("Remove the last point").clicked() && spec.points.len() > 2 {
                spec.points.pop();
            }
            if ui.small_button("x").on_hover_text("Delete; elements using it will report it missing").clicked() {
                remove = Some(name.clone());
            }
        });
        match crate::profile::table_from_spec(spec) {
            Ok(table) => {
                ui.push_id(name, |ui| profile_plot(ui, &table, Some(&mut spec.points), None, true));
            }
            Err(e) => {
                ui.colored_label(Color32::LIGHT_RED, e);
            }
        }
    }
    if let Some(name) = remove {
        doc.profiles.remove(&name);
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
    fn new_elements_are_valid_and_render() {
        let mut doc = Document::new(800.0, 600.0);
        for kind in ["rail", "frame", "knob", "panel"] {
            doc.elements.push(new_element(kind, Vec2::new(400.0, 300.0)));
        }
        let scene = crate::scene::Scene::build(&doc, &mut crate::images::ImageStore::default());
        assert!(scene.problems.is_empty(), "{:?}", scene.problems);
    }

    #[test]
    fn duplicate_and_delete_keep_selection_sane() {
        let mut doc = Document::new(100.0, 100.0);
        doc.elements.push(new_element("knob", Vec2::new(50.0, 50.0)));
        let mut sel = Some(0);
        duplicate(&mut doc, &mut sel);
        assert_eq!((doc.elements.len(), sel), (2, Some(1)));
        delete(&mut doc, &mut sel);
        delete(&mut doc, &mut sel);
        assert_eq!((doc.elements.len(), sel), (0, None));
    }

    #[test]
    fn unique_names_count_up() {
        let taken = ["gold", "gold_2"];
        assert_eq!(unique_name("gold", |n| taken.contains(&n)), "gold_3");
        assert_eq!(unique_name("iron", |n| taken.contains(&n)), "iron");
    }
}
