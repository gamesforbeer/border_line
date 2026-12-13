// --------------------------------------------------------------------------------------------------------------------
// The editor: an eframe app with the wgpu-rendered border in the middle and egui panels around it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::anyhow;
use eframe::egui::{self, Color32, Key, KeyboardShortcut, Modifiers, PointerButton, Pos2, Rect, Sense, Stroke};
use eframe::egui_wgpu;

use crate::document::{Document, Element, Frame, Panel};
use crate::export;
use crate::geom::Vec2;
use crate::images::ImageStore;
use crate::render::{BorderRenderer, View};
use crate::scene::{self, Scene};
use crate::ui_panels;

/// Where the bundled sample documents live, relative to the working directory.
const SAMPLES_DIR: &str = "data/borders";
const HANDLE_RADIUS: f32 = 5.0;
const MAX_UNDO: usize = 200;
const DISK_POLL_SECS: f64 = 1.0;

/// Opens the editor window and runs until it is closed.
pub fn run(doc_path: Option<PathBuf>) -> anyhow::Result<()> {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default().with_title("Border Line").with_inner_size([1500.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Border Line",
        options,
        Box::new(move |cc| BorderApp::new(cc, doc_path).map(|app| Box::new(app) as Box<dyn eframe::App>).map_err(Into::into)),
    )
    .map_err(|e| anyhow!("editor failed: {e}"))
}

/// What a viewport drag is doing.
#[derive(Clone, Debug)]
enum Drag {
    /// Moving the whole element; original is how it was when the drag began.
    Move { index: usize, start: Vec2, original: Box<Element> },
    Handle { index: usize, handle: usize },
}

/// Something that would throw away unsaved edits, waiting for the user to confirm.
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    New,
    Open(PathBuf),
    Quit,
}

pub struct BorderApp {
    doc: Document,
    path: Option<PathBuf>,
    /// The document as last loaded or saved, for the dirty check.
    saved: Document,
    /// Modification time of the file when last loaded or saved.
    file_stamp: Option<SystemTime>,
    images: ImageStore,
    scene: Arc<Scene>,
    scene_doc: Option<Document>,
    selected: Option<usize>,
    centre: Vec2,
    zoom: f32,
    fit_pending: bool,
    drag: Option<Drag>,
    undo: Vec<Document>,
    redo: Vec<Document>,
    committed: Document,
    status: String,
    last_disk_check: f64,
    disk_warned: bool,
    pending: Option<Pending>,
    export_request: Option<PathBuf>,
    export_scale: f32,
    export_transparent: bool,
    cursor_doc: Option<Vec2>,
    title: String,
    allow_close: bool,
}

impl std::fmt::Debug for BorderApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BorderApp({:?}, {} elements)", self.path, self.doc.elements.len())
    }
}

/// A frame with a knob on each corner, so a fresh document shows what the tool does.
fn starter_document() -> Document {
    let mut doc = Document::new(800.0, 500.0);
    let frame = ui_panels::new_element("frame", Vec2::new(400.0, 250.0));
    let Element::Frame(Frame { rect, .. }) = &frame else { return doc };
    let rect = *rect;
    doc.elements.push(frame);
    let inward = |v: f32, mid: f32| if v < mid { 20.0 } else { -20.0 };
    for (x, y) in [(rect[0], rect[1]), (rect[0] + rect[2], rect[1]), (rect[0], rect[1] + rect[3]), (rect[0] + rect[2], rect[1] + rect[3])] {
        let mut knob = ui_panels::new_element("knob", Vec2::new(x + inward(x, 400.0), y + inward(y, 250.0)));
        if let Element::Knob(k) = &mut knob {
            k.profile = "flared".into();
            k.radius = 26.0;
        }
        doc.elements.push(knob);
    }
    doc
}

fn file_stamp(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl BorderApp {
    fn new(cc: &eframe::CreationContext<'_>, doc_path: Option<PathBuf>) -> anyhow::Result<Self> {
        let rs = cc.wgpu_render_state.as_ref().ok_or_else(|| anyhow!("eframe did not start a wgpu renderer"))?;
        let renderer = BorderRenderer::new(&rs.device, &rs.queue, rs.target_format);
        log::info!("viewport target format {:?}", rs.target_format);
        rs.renderer.write().callback_resources.insert(renderer);

        let doc = match &doc_path {
            Some(path) => Document::load(path)?,
            None => starter_document(),
        };
        let mut images = ImageStore::default();
        images.set_base_dir(doc_path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf));
        let scene = Arc::new(Scene::build(&doc, &mut images));
        let status = match &doc_path {
            Some(p) => format!("opened {}", p.display()),
            None => "new document; File > Samples has worked examples".into(),
        };
        Ok(Self {
            saved: doc.clone(),
            committed: doc.clone(),
            file_stamp: doc_path.as_deref().and_then(file_stamp),
            scene_doc: Some(doc.clone()),
            doc,
            path: doc_path,
            images,
            scene,
            selected: None,
            centre: Vec2::ZERO,
            zoom: 1.0,
            fit_pending: true,
            drag: None,
            undo: Vec::new(),
            redo: Vec::new(),
            status,
            last_disk_check: 0.0,
            disk_warned: false,
            pending: None,
            export_request: None,
            export_scale: 1.0,
            export_transparent: false,
            cursor_doc: None,
            title: String::new(),
            allow_close: false,
        })
    }

    fn dirty(&self) -> bool {
        self.doc != self.saved
    }

    fn doc_dir(&self) -> Option<PathBuf> {
        self.path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf)
    }

    // ----------------------------------------------------------------------------------------------------------------
    // Files

    fn replace_document(&mut self, doc: Document, path: Option<PathBuf>) {
        self.file_stamp = path.as_deref().and_then(file_stamp);
        self.images.set_base_dir(path.as_ref().and_then(|p| p.parent()).map(Path::to_path_buf));
        self.saved = doc.clone();
        self.committed = doc.clone();
        self.doc = doc;
        self.path = path;
        self.undo.clear();
        self.redo.clear();
        self.selected = None;
        self.drag = None;
        self.scene_doc = None;
        self.fit_pending = true;
        self.disk_warned = false;
    }

    fn open(&mut self, path: PathBuf) {
        match Document::load(&path) {
            Ok(doc) => {
                self.status = format!("opened {}", path.display());
                log::info!("{}", self.status);
                self.replace_document(doc, Some(path));
            }
            Err(e) => {
                self.status = format!("could not open: {e:#}");
                log::error!("{}", self.status);
            }
        }
    }

    fn save_to(&mut self, path: PathBuf) {
        match self.doc.save(&path) {
            Ok(()) => {
                if self.path.as_ref() != Some(&path) {
                    self.images.set_base_dir(path.parent().map(Path::to_path_buf));
                    self.scene_doc = None;
                }
                self.file_stamp = file_stamp(&path);
                self.saved = self.doc.clone();
                self.status = format!("saved {}", path.display());
                log::info!("{}", self.status);
                self.path = Some(path);
                self.disk_warned = false;
            }
            Err(e) => {
                self.status = format!("could not save: {e:#}");
                log::error!("{}", self.status);
            }
        }
    }

    fn save(&mut self) {
        match self.path.clone() {
            Some(path) => self.save_to(path),
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) {
        let mut dlg = rfd::FileDialog::new().add_filter("Border document", &["json"]).set_file_name("border.json");
        if let Some(dir) = self.doc_dir() {
            dlg = dlg.set_directory(dir);
        }
        if let Some(path) = dlg.save_file() {
            self.save_to(path);
        }
    }

    fn pick_export_path(&mut self) {
        let stem = self.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned());
        let mut dlg = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_file_name(format!("{}.png", stem.unwrap_or_else(|| "border".into())));
        if let Some(dir) = self.doc_dir() {
            dlg = dlg.set_directory(dir);
        }
        self.export_request = dlg.save_file();
    }

    fn run_export(&mut self, frame: &eframe::Frame, path: PathBuf) {
        let Some(rs) = frame.wgpu_render_state() else {
            self.status = "export needs the wgpu renderer, which is not running".into();
            log::error!("{}", self.status);
            return;
        };
        let scene = export::export_scene(&self.doc, &mut self.images, self.export_transparent);
        let mut guard = rs.renderer.write();
        let Some(renderer) = guard.callback_resources.get_mut::<BorderRenderer>() else {
            self.status = "export: the border renderer is missing".into();
            log::error!("{}", self.status);
            return;
        };
        let result = export::render_pixels(&rs.device, &rs.queue, renderer, &scene, self.export_scale)
            .and_then(|pixels| export::write_png(&path, &pixels).map(|()| pixels));
        // The viewport scene must go back up next frame, since the export replaced it on the GPU.
        self.scene_doc = None;
        self.status = match result {
            Ok(px) => format!("exported {} ({}x{})", path.display(), px.width, px.height),
            Err(e) => format!("export failed: {e:#}"),
        };
        log::info!("{}", self.status);
    }

    /// Runs an action that would lose unsaved edits, asking first if there are any.
    fn guarded(&mut self, action: Pending) {
        if self.dirty() {
            self.pending = Some(action);
        } else {
            self.perform(action);
        }
    }

    fn perform(&mut self, action: Pending) {
        match action {
            Pending::New => {
                self.replace_document(starter_document(), None);
                self.status = "new document".into();
            }
            Pending::Open(path) => self.open(path),
            Pending::Quit => self.allow_close = true,
        }
    }

    fn check_disk(&mut self, now: f64) {
        if now - self.last_disk_check < DISK_POLL_SECS {
            return;
        }
        self.last_disk_check = now;
        if self.images.any_stale() {
            self.scene_doc = None;
        }
        let Some(path) = self.path.clone() else { return };
        let stamp = file_stamp(&path);
        if stamp.is_none() || stamp == self.file_stamp {
            return;
        }
        if self.dirty() {
            if !self.disk_warned {
                self.status = format!("{} changed on disk; you have unsaved edits here, so it was not reloaded", path.display());
                log::warn!("{}", self.status);
                self.disk_warned = true;
            }
            return;
        }
        match Document::load(&path) {
            Ok(doc) => {
                let keep = self.selected.filter(|&i| i < doc.elements.len());
                self.undo.push(self.doc.clone());
                self.saved = doc.clone();
                self.committed = doc.clone();
                self.doc = doc;
                self.selected = keep;
                self.file_stamp = stamp;
                self.status = format!("reloaded {} (changed on disk)", path.display());
                log::info!("{}", self.status);
            }
            Err(e) => {
                // Keep showing the last good version while the file is mid-edit.
                self.file_stamp = stamp;
                self.status = format!("{} changed on disk but does not parse: {e:#}", path.display());
                log::warn!("{}", self.status);
            }
        }
    }

    // ----------------------------------------------------------------------------------------------------------------
    // Undo

    fn commit_undo(&mut self, pointer_down: bool) {
        if pointer_down || self.doc == self.committed {
            return;
        }
        let previous = std::mem::replace(&mut self.committed, self.doc.clone());
        self.undo.push(previous);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn undo(&mut self) {
        if let Some(doc) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.doc, doc));
            self.committed = self.doc.clone();
            self.selected = self.selected.filter(|&i| i < self.doc.elements.len());
        }
    }

    fn redo(&mut self) {
        if let Some(doc) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.doc, doc));
            self.committed = self.doc.clone();
            self.selected = self.selected.filter(|&i| i < self.doc.elements.len());
        }
    }

    // ----------------------------------------------------------------------------------------------------------------
    // Panels

    fn menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("menu").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("File", |ui| {
                    if ui.button("New").clicked() {
                        ui.close_menu();
                        self.guarded(Pending::New);
                    }
                    if ui.button("Open...").clicked() {
                        ui.close_menu();
                        if let Some(path) = rfd::FileDialog::new().add_filter("Border document", &["json"]).pick_file() {
                            self.guarded(Pending::Open(path));
                        }
                    }
                    ui.menu_button("Samples", |ui| self.samples_menu(ui));
                    ui.separator();
                    if ui.button("Save    Ctrl+S").clicked() {
                        ui.close_menu();
                        self.save();
                    }
                    if ui.button("Save as...").clicked() {
                        ui.close_menu();
                        self.save_as();
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label("export scale");
                        for scale in [1.0, 2.0, 4.0] {
                            ui.selectable_value(&mut self.export_scale, scale, format!("{scale}x"));
                        }
                    });
                    ui.checkbox(&mut self.export_transparent, "transparent background");
                    if ui.button("Export PNG...").clicked() {
                        ui.close_menu();
                        self.pick_export_path();
                    }
                    ui.separator();
                    if ui.button("Quit").clicked() {
                        ui.close_menu();
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
                ui.menu_button("Edit", |ui| {
                    if ui.add_enabled(!self.undo.is_empty(), egui::Button::new("Undo    Ctrl+Z")).clicked() {
                        ui.close_menu();
                        self.undo();
                    }
                    if ui.add_enabled(!self.redo.is_empty(), egui::Button::new("Redo    Ctrl+Shift+Z")).clicked() {
                        ui.close_menu();
                        self.redo();
                    }
                    ui.separator();
                    if ui.button("Duplicate    Ctrl+D").clicked() {
                        ui.close_menu();
                        ui_panels::duplicate(&mut self.doc, &mut self.selected);
                    }
                    if ui.button("Delete    Del").clicked() {
                        ui.close_menu();
                        ui_panels::delete(&mut self.doc, &mut self.selected);
                    }
                });
                ui.menu_button("View", |ui| {
                    if ui.button("Fit canvas    F").clicked() {
                        ui.close_menu();
                        self.fit_pending = true;
                    }
                    if ui.button("Actual size    1").clicked() {
                        ui.close_menu();
                        self.zoom = 1.0;
                    }
                });
            });
        });
    }

    fn samples_menu(&mut self, ui: &mut egui::Ui) {
        let mut samples: Vec<PathBuf> = std::fs::read_dir(SAMPLES_DIR)
            .map(|dir| dir.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
            .unwrap_or_default();
        samples.sort();
        if samples.is_empty() {
            ui.label(format!("No samples in {SAMPLES_DIR}/ (run from the repo root)"));
        }
        for path in samples {
            let label = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if ui.button(label).clicked() {
                ui.close_menu();
                self.guarded(Pending::Open(path));
            }
        }
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("{:.0}%", self.zoom * 100.0));
                    if let Some(p) = self.cursor_doc {
                        ui.label(format!("{:.0}, {:.0}", p.x, p.y));
                    }
                    let problems = &self.scene.problems;
                    if !problems.is_empty() {
                        ui.colored_label(Color32::from_rgb(255, 170, 80), format!("{} problem(s)", problems.len()))
                            .on_hover_text(problems.join("\n"));
                    }
                });
            });
        });
    }

    fn side_panels(&mut self, ctx: &egui::Context) {
        let drop_point = self.centre;
        egui::SidePanel::left("elements").resizable(true).default_width(230.0).show(ctx, |ui| {
            ui.heading("Elements");
            ui_panels::element_list(ui, &mut self.doc, &mut self.selected, drop_point);
        });
        let doc_dir = self.doc_dir();
        egui::SidePanel::right("inspector").resizable(true).default_width(330.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::CollapsingHeader::new("Selected").default_open(true).show(ui, |ui| match self.selected {
                    Some(i) => ui_panels::element_inspector(ui, &mut self.doc, i, doc_dir.as_deref()),
                    None => {
                        ui.label("Click an element in the view or the list.");
                    }
                });
                egui::CollapsingHeader::new("Light").default_open(true).show(ui, |ui| {
                    ui_panels::light_editor(ui, &mut self.doc.light);
                });
                egui::CollapsingHeader::new("Canvas").show(ui, |ui| ui_panels::canvas_editor(ui, &mut self.doc));
                egui::CollapsingHeader::new("Materials").show(ui, |ui| ui_panels::materials_editor(ui, &mut self.doc));
                egui::CollapsingHeader::new("Profiles").show(ui, |ui| ui_panels::profiles_editor(ui, &mut self.doc));
            });
        });
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(action) = self.pending.clone() else { return };
        let mut choice: Option<bool> = None;
        egui::Window::new("Unsaved changes").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(
            ctx,
            |ui| {
                ui.label("This document has unsaved changes.");
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        self.save();
                        choice = Some(!self.dirty());
                    }
                    if ui.button("Discard").clicked() {
                        choice = Some(true);
                    }
                    if ui.button("Cancel").clicked() {
                        choice = Some(false);
                    }
                });
            },
        );
        match choice {
            Some(true) => {
                self.pending = None;
                let quitting = action == Pending::Quit;
                self.perform(action);
                if quitting {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Some(false) => self.pending = None,
            None => {}
        }
    }

    // ----------------------------------------------------------------------------------------------------------------
    // Viewport

    fn to_screen(&self, rect: Rect, p: Vec2) -> Pos2 {
        let d = (p - self.centre) * self.zoom;
        rect.center() + egui::vec2(d.x, d.y)
    }

    fn to_doc(&self, rect: Rect, p: Pos2) -> Vec2 {
        let d = (p - rect.center()) / self.zoom;
        self.centre + Vec2::new(d.x, d.y)
    }

    fn viewport(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::from_gray(24))).show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
            if self.fit_pending && rect.width() > 10.0 {
                let canvas = self.scene.canvas;
                let size = canvas.max - canvas.min;
                self.zoom = ((rect.width() - 40.0) / size.x).min((rect.height() - 40.0) / size.y).clamp(0.02, 64.0);
                self.centre = (canvas.min + canvas.max) * 0.5;
                self.fit_pending = false;
            }
            self.viewport_input(ui, rect, &response);
            // Built after input so this frame draws this frame's edits, panel edits included.
            self.rebuild_scene_if_needed();

            let ppp = ctx.pixels_per_point();
            let view = View {
                origin: self.to_doc(rect, rect.min),
                doc_per_px: 1.0 / (self.zoom * ppp),
                size_px: [rect.width() * ppp, rect.height() * ppp],
            };
            ui.painter().add(egui_wgpu::Callback::new_paint_callback(rect, ViewportCallback { scene: self.scene.clone(), view }));
            self.overlay(ui, rect);
        });
    }

    fn viewport_input(&mut self, ui: &egui::Ui, rect: Rect, response: &egui::Response) {
        self.cursor_doc = response.hover_pos().map(|p| self.to_doc(rect, p));
        if let Some(hover) = response.hover_pos() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y) + (ui.input(|i| i.zoom_delta()) - 1.0) * 200.0;
            if scroll != 0.0 {
                let anchor = self.to_doc(rect, hover);
                self.zoom = (self.zoom * (scroll * 0.0015).exp()).clamp(0.02, 64.0);
                let after = self.to_doc(rect, hover);
                self.centre = self.centre + (anchor - after);
            }
        }
        if response.dragged_by(PointerButton::Middle) || response.dragged_by(PointerButton::Secondary) {
            let d = response.drag_delta() / self.zoom;
            self.centre = self.centre - Vec2::new(d.x, d.y);
        }
        let pointer = response.interact_pointer_pos();
        if response.drag_started_by(PointerButton::Primary) {
            // Where the button went down, not where the drag threshold was crossed, so small handles can be grabbed.
            if let Some(pos) = ui.input(|i| i.pointer.press_origin()).or(pointer) {
                self.drag = self.begin_drag(rect, pos);
            }
        }
        if response.dragged_by(PointerButton::Primary) {
            if let (Some(drag), Some(pos)) = (self.drag.clone(), pointer) {
                let at = self.to_doc(rect, pos);
                match drag {
                    Drag::Move { index, start, original } => {
                        let delta = at - start;
                        let mut moved = (*original).clone();
                        moved.translate(Vec2::new(delta.x.round(), delta.y.round()));
                        if let Some(el) = self.doc.elements.get_mut(index) {
                            *el = moved;
                        }
                    }
                    Drag::Handle { index, handle } => {
                        if let Some(el) = self.doc.elements.get_mut(index) {
                            el.set_handle(handle, Vec2::new(at.x.round(), at.y.round()));
                        }
                    }
                }
            }
        }
        if response.drag_stopped() {
            self.drag = None;
        }
        if response.clicked_by(PointerButton::Primary) {
            if let Some(pos) = pointer {
                let tolerance = 3.0 / self.zoom;
                self.selected = scene::pick(&self.doc, self.to_doc(rect, pos), tolerance);
            }
        }
    }

    /// A handle of the selected element under the pointer wins, then the topmost element.
    fn begin_drag(&mut self, rect: Rect, pos: Pos2) -> Option<Drag> {
        if let Some(index) = self.selected.filter(|&i| i < self.doc.elements.len()) {
            let handles = self.doc.elements[index].handles();
            let hit = handles.iter().position(|h| self.to_screen(rect, *h).distance(pos) <= HANDLE_RADIUS + 3.0);
            if let Some(handle) = hit {
                return Some(Drag::Handle { index, handle });
            }
        }
        let at = self.to_doc(rect, pos);
        let index = scene::pick(&self.doc, at, 3.0 / self.zoom)?;
        self.selected = Some(index);
        Some(Drag::Move { index, start: at, original: Box::new(self.doc.elements[index].clone()) })
    }

    fn overlay(&self, ui: &egui::Ui, rect: Rect) {
        let painter = ui.painter_at(rect);
        let canvas = self.scene.canvas;
        let canvas_rect = Rect::from_min_max(self.to_screen(rect, canvas.min), self.to_screen(rect, canvas.max));
        painter.rect_stroke(canvas_rect, 0.0, Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Outside);
        // The stretch spans, as bars just outside the top and left edges.
        let span = Stroke::new(3.0, Color32::from_rgba_unmultiplied(230, 150, 60, 140));
        let [x0, x1] = self.doc.canvas.stretch_zone_x();
        let [y0, y1] = self.doc.canvas.stretch_zone_y();
        let top = canvas_rect.top() - 5.0;
        let left = canvas_rect.left() - 5.0;
        let sx = |x: f32| self.to_screen(rect, Vec2::new(x, 0.0)).x;
        let sy = |y: f32| self.to_screen(rect, Vec2::new(0.0, y)).y;
        painter.line_segment([Pos2::new(sx(x0), top), Pos2::new(sx(x1), top)], span);
        painter.line_segment([Pos2::new(left, sy(y0)), Pos2::new(left, sy(y1))], span);
        let Some(el) = self.selected.and_then(|i| self.doc.elements.get(i)) else { return };
        let line = Stroke::new(1.0, Color32::from_rgb(90, 170, 255));
        match el {
            Element::Rail(r) => {
                let mut pts: Vec<Pos2> = r.points.iter().map(|p| self.to_screen(rect, Vec2::from_arr(*p))).collect();
                if r.closed && !pts.is_empty() {
                    pts.push(pts[0]);
                }
                painter.add(egui::Shape::line(pts, line));
            }
            Element::Frame(Frame { rect: r, .. }) | Element::Panel(Panel { rect: r, .. }) => {
                let a = self.to_screen(rect, Vec2::new(r[0], r[1]));
                let b = self.to_screen(rect, Vec2::new(r[0] + r[2], r[1] + r[3]));
                painter.rect_stroke(Rect::from_two_pos(a, b), 0.0, line, egui::StrokeKind::Middle);
            }
            Element::Knob(k) => {
                painter.circle_stroke(self.to_screen(rect, Vec2::from_arr(k.center)), k.radius * self.zoom, line);
            }
        }
        for h in el.handles() {
            let p = self.to_screen(rect, h);
            painter.circle_filled(p, HANDLE_RADIUS, Color32::from_rgb(90, 170, 255));
            painter.circle_stroke(p, HANDLE_RADIUS, Stroke::new(1.0, Color32::WHITE));
        }
    }

    // ----------------------------------------------------------------------------------------------------------------
    // Keys and per-frame upkeep

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input();
        let cmd = |key| KeyboardShortcut::new(Modifiers::COMMAND, key);
        if ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z))) {
            self.redo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Z))) {
            self.undo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::Y))) {
            self.redo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::S))) {
            self.save();
        }
        if typing {
            return;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&cmd(Key::D))) {
            ui_panels::duplicate(&mut self.doc, &mut self.selected);
        }
        if ctx.input(|i| i.key_pressed(Key::Delete)) {
            ui_panels::delete(&mut self.doc, &mut self.selected);
        }
        if ctx.input(|i| i.key_pressed(Key::F)) {
            self.fit_pending = true;
        }
        if ctx.input(|i| i.key_pressed(Key::Num1)) {
            self.zoom = 1.0;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.selected = None;
        }
        let step = if ctx.input(|i| i.modifiers.shift) { 10.0 } else { 1.0 };
        let nudge = ctx.input(|i| {
            let mut d = Vec2::ZERO;
            for (key, dir) in [(Key::ArrowLeft, (-1.0, 0.0)), (Key::ArrowRight, (1.0, 0.0)), (Key::ArrowUp, (0.0, -1.0)), (Key::ArrowDown, (0.0, 1.0))] {
                if i.key_pressed(key) {
                    d = d + Vec2::new(dir.0, dir.1) * step;
                }
            }
            d
        });
        if nudge != Vec2::ZERO {
            if let Some(el) = self.selected.and_then(|i| self.doc.elements.get_mut(i)) {
                el.translate(nudge);
            }
        }
    }

    fn rebuild_scene_if_needed(&mut self) {
        if self.scene_doc.as_ref() == Some(&self.doc) {
            return;
        }
        self.scene = Arc::new(Scene::build(&self.doc, &mut self.images));
        self.scene_doc = Some(self.doc.clone());
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let title = format!("Border Line - {}{}", name.unwrap_or_else(|| "untitled".into()), if self.dirty() { " *" } else { "" });
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

impl eframe::App for BorderApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        }
        let now = ctx.input(|i| i.time);
        self.check_disk(now);
        self.shortcuts(ctx);
        self.menu_bar(ctx);
        self.status_bar(ctx);
        self.side_panels(ctx);
        self.viewport(ctx);
        self.confirm_window(ctx);
        self.rebuild_scene_if_needed();

        if let Some(path) = self.export_request.take() {
            self.run_export(frame, path);
        }
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        self.commit_undo(pointer_down);
        self.update_title(ctx);
        ctx.request_repaint_after(Duration::from_secs_f64(DISK_POLL_SECS));
    }
}

// --------------------------------------------------------------------------------------------------------------------
// egui viewport hook: the editor's own; the library itself knows nothing of egui.

/// One frame's draw of the scene inside an egui panel.
pub struct ViewportCallback {
    pub scene: Arc<Scene>,
    pub view: View,
}

impl egui_wgpu::CallbackTrait for ViewportCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = resources.get_mut::<BorderRenderer>() {
            renderer.upload(device, queue, &self.scene);
            renderer.set_view(queue, &self.view, &self.scene.light);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(renderer) = resources.get::<BorderRenderer>() {
            renderer.draw(pass);
        }
    }
}
