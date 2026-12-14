// --------------------------------------------------------------------------------------------------------------------
// Border Line library. Scaffolding only: module declarations and re-exports.
//
// As a library: Border (load, fit_to) and Renderer (render to RGBA pixels) are the front door. The editor and
// its egui stack sit behind the default "editor" feature; turn default features off to leave them out.

#[cfg(feature = "editor")]
pub mod app;
pub mod app_info;
pub mod border;
pub mod cli;
pub mod color;
pub mod document;
pub mod export;
pub mod fit;
pub mod geom;
pub mod images;
pub mod insets;
pub mod library;
pub mod prelude;
pub mod profile;
pub mod render;
pub mod scene;
#[cfg(feature = "editor")]
pub mod ui_panels;

pub use border::{Border, Gpu, RenderOptions, Renderer};
pub use document::Document;
pub use export::Pixels;
pub use insets::Insets;
// The wgpu this crate was built against, for callers who pass in their own device.
pub use wgpu;
