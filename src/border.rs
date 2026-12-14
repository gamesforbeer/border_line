// --------------------------------------------------------------------------------------------------------------------
// The library's front door: load a border, optionally fit it to a size, render it to RGBA pixels. What the caller
// does with the pixels (an egui texture, a wgpu texture, a PNG) is up to them.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{anyhow, Result};

use crate::document::Document;
use crate::export::{self, Pixels};
use crate::fit;
use crate::images::ImageStore;
use crate::insets::{self, Insets};
use crate::render::BorderRenderer;
use crate::scene::Scene;

/// A border document plus the images its panels use, at its natural size or fitted to another.
pub struct Border {
    /// The document as loaded; fitting always starts from here, so repeated fits never drift.
    source: Document,
    /// The document as it will render.
    doc: Document,
    /// Behind a lock so rendering can take a shared reference while images load lazily.
    images: Mutex<ImageStore>,
}

impl std::fmt::Debug for Border {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [w, h] = self.size();
        write!(f, "Border({w}x{h}, {} elements)", self.doc.elements.len())
    }
}

impl Border {
    /// Loads a document from disk; its images resolve relative to the file's folder.
    pub fn load(path: &Path) -> Result<Self> {
        let mut border = Self::from_document(Document::load(path)?);
        border.set_image_dir(path.parent().map(Path::to_path_buf));
        Ok(border)
    }

    /// Parses a document, e.g. one pulled in with include_str!. Supply its images with with_image.
    pub fn from_json(text: &str) -> Result<Self> {
        Ok(Self::from_document(Document::from_json(text)?))
    }

    pub fn from_document(doc: Document) -> Self {
        Self { source: doc.clone(), doc, images: Mutex::new(ImageStore::default()) }
    }

    /// Supplies a PNG under the name the document's `image` field uses, e.g. "../background.png".
    pub fn with_image(mut self, name: &str, png_bytes: &[u8]) -> Result<Self> {
        self.add_image(name, png_bytes)?;
        Ok(self)
    }

    /// As with_image, for a border you already hold.
    pub fn add_image(&mut self, name: &str, png_bytes: &[u8]) -> Result<()> {
        self.store()?.insert_png(name, png_bytes).map_err(|e| anyhow!(e))
    }

    /// The folder image paths not supplied in memory resolve against; None means the working directory.
    pub fn set_image_dir(&mut self, dir: Option<PathBuf>) {
        if let Ok(store) = self.images.get_mut() {
            store.set_base_dir(dir);
        }
    }

    /// The document as it will render, fitted if fit_to was called.
    pub fn document(&self) -> &Document {
        &self.doc
    }

    /// Current canvas size in document pixels.
    pub fn size(&self) -> [f32; 2] {
        [self.doc.canvas.width, self.doc.canvas.height]
    }

    /// The size the document was authored at.
    pub fn natural_size(&self) -> [f32; 2] {
        [self.source.canvas.width, self.source.canvas.height]
    }

    /// The smallest size fit_to accepts.
    pub fn min_size(&self) -> [f32; 2] {
        fit::min_size(&self.source)
    }

    /// Refits to a new canvas size by making rails and frames longer or shorter; nothing is scaled.
    pub fn fit_to(&mut self, width: f32, height: f32) -> Result<()> {
        self.doc = fit::fit(&self.source, width, height)?;
        Ok(())
    }

    /// Back to the authored size.
    pub fn reset_size(&mut self) {
        self.doc = self.source.clone();
    }

    /// Margins from the canvas edges to the content area inside the border, at its current size, for laying out
    /// controls or a viewport. Only rails and frame sides along the edges count; see insets.rs for the rule.
    pub fn insets(&self) -> Result<Insets> {
        insets::insets(&self.doc)
    }

    /// Anything that will be left out of the render: unknown profiles or materials, missing images.
    pub fn problems(&self) -> Result<Vec<String>> {
        Ok(self.scene(false)?.problems)
    }

    fn store(&self) -> Result<std::sync::MutexGuard<'_, ImageStore>> {
        self.images.lock().map_err(|_| anyhow!("border image store lock was poisoned"))
    }

    fn scene(&self, transparent: bool) -> Result<Scene> {
        Ok(export::export_scene(&self.doc, &mut *self.store()?, transparent))
    }
}

/// How to render a border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderOptions {
    /// Output pixels per document pixel.
    pub scale: f32,
    /// Leave the canvas background out, so only the elements have alpha.
    pub transparent: bool,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self { scale: 1.0, transparent: false }
    }
}

/// Which GPU a renderer asks for when it opens a device of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gpu {
    /// The integrated GPU on a machine with two; plenty for a border, and it leaves the big one asleep.
    LowPower,
    /// The discrete GPU on a machine with two; what the editor's render command uses.
    HighPerformance,
}

impl Gpu {
    pub(crate) fn power_preference(self) -> wgpu::PowerPreference {
        match self {
            Gpu::LowPower => wgpu::PowerPreference::LowPower,
            Gpu::HighPerformance => wgpu::PowerPreference::HighPerformance,
        }
    }
}

/// A GPU device and the border pipelines on it. Make one and reuse it: creating it is the slow part.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    inner: BorderRenderer,
}

impl std::fmt::Debug for Renderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Renderer({:?})", self.inner)
    }
}

impl Renderer {
    /// Opens a windowless GPU device of its own; drop the renderer when done to give its memory back.
    pub fn new(gpu: Gpu) -> Result<Self> {
        let (device, queue) = export::headless_device(gpu)?;
        Ok(Self::with_device(device, queue))
    }

    /// Shares a device the caller already has, so there is no second one (border_line::wgpu is the matching version).
    pub fn with_device(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        let inner = BorderRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        Self { device, queue, inner }
    }

    /// Renders the whole canvas to straight-alpha sRGB RGBA8. Problems are logged as warnings and skipped.
    pub fn render(&mut self, border: &Border, options: &RenderOptions) -> Result<Pixels> {
        let scene = border.scene(options.transparent)?;
        for problem in &scene.problems {
            log::warn!("{problem}");
        }
        export::render_pixels(&self.device, &self.queue, &mut self.inner, &scene, options.scale)
    }
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE_FRAME: &str = include_str!("../data/borders/picture_frame.json");
    const BACKGROUND: &[u8] = include_bytes!("../data/background.png");

    #[test]
    fn an_embedded_border_finds_its_image_in_memory() {
        let border = Border::from_json(PICTURE_FRAME).unwrap().with_image("../background.png", BACKGROUND).unwrap();
        assert_eq!(border.problems().unwrap(), Vec::<String>::new());
    }

    #[test]
    fn a_missing_image_is_reported_not_hidden() {
        let border = Border::from_json(PICTURE_FRAME).unwrap();
        let problems = border.problems().unwrap();
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("background.png"));
    }

    #[test]
    fn fitting_starts_from_the_source_every_time() {
        let mut border = Border::from_json(PICTURE_FRAME).unwrap();
        assert_eq!(border.min_size(), [180.0, 180.0]);
        border.fit_to(900.0, 500.0).unwrap();
        assert_eq!(border.size(), [900.0, 500.0]);
        border.fit_to(500.0, 420.0).unwrap();
        let direct = fit::fit(&Document::from_json(PICTURE_FRAME).unwrap(), 500.0, 420.0).unwrap();
        assert_eq!(border.document(), &direct);
        border.reset_size();
        assert_eq!(border.size(), border.natural_size());
    }

    #[test]
    fn a_bad_fit_leaves_the_border_as_it_was() {
        let mut border = Border::from_json(PICTURE_FRAME).unwrap();
        border.fit_to(800.0, 460.0).unwrap();
        assert!(border.fit_to(10.0, 10.0).is_err());
        assert_eq!(border.size(), [800.0, 460.0]);
    }
}
