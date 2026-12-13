// --------------------------------------------------------------------------------------------------------------------
// PNG images for panel fills: decoded to RGBA8 and cached, reloaded when the file on disk changes,
// or handed over from memory by a program that embeds its borders.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Decoded RGBA8 pixels. The id changes whenever the pixels do, so the GPU side can cache by it.
pub struct RgbaImage {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RgbaImage(#{} {}x{})", self.id, self.width, self.height)
    }
}

/// Decodes a PNG of any colour type into RGBA8.
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(bytes);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("bad PNG header: {e}"))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("bad PNG data: {e}"))?;
    let raw = &buf[..info.buffer_size()];
    let pixels: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => raw.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => raw.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => raw.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("indexed PNG was not expanded".into()),
    };
    Ok((info.width, info.height, pixels))
}

/// Loads images relative to the document's folder and keeps them until their file changes.
#[derive(Default)]
pub struct ImageStore {
    base_dir: Option<PathBuf>,
    cache: HashMap<PathBuf, (Option<SystemTime>, Arc<RgbaImage>)>,
    /// Images supplied in memory, keyed by the name a document's `image` field uses; these win over files.
    memory: HashMap<String, Arc<RgbaImage>>,
    next_id: u64,
}

impl std::fmt::Debug for ImageStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ImageStore({} cached, {} in memory, base {:?})", self.cache.len(), self.memory.len(), self.base_dir)
    }
}

impl ImageStore {
    /// Relative image paths resolve against this folder; None means the working directory.
    pub fn set_base_dir(&mut self, dir: Option<PathBuf>) {
        if dir != self.base_dir {
            self.base_dir = dir;
            self.cache.clear();
        }
    }

    pub fn resolve(&self, rel: &str) -> PathBuf {
        match &self.base_dir {
            Some(dir) if Path::new(rel).is_relative() => dir.join(rel),
            _ => PathBuf::from(rel),
        }
    }

    /// Supplies an image from memory under the name documents refer to it by, e.g. "../background.png".
    pub fn insert_png(&mut self, name: &str, png_bytes: &[u8]) -> Result<(), String> {
        let (width, height, pixels) = decode_png(png_bytes).map_err(|e| format!("image {name}: {e}"))?;
        self.insert_rgba(name, width, height, pixels)
    }

    /// Supplies straight-alpha RGBA8 pixels from memory under the name documents refer to them by.
    pub fn insert_rgba(&mut self, name: &str, width: u32, height: u32, pixels: Vec<u8>) -> Result<(), String> {
        if width == 0 || height == 0 || pixels.len() != width as usize * height as usize * 4 {
            return Err(format!("image {name}: {} bytes is not {width}x{height} RGBA", pixels.len()));
        }
        self.next_id += 1;
        self.memory.insert(name.to_string(), Arc::new(RgbaImage { id: self.next_id, width, height, pixels }));
        Ok(())
    }

    pub fn get(&mut self, rel: &str) -> Result<Arc<RgbaImage>, String> {
        if let Some(image) = self.memory.get(rel) {
            return Ok(image.clone());
        }
        let path = self.resolve(rel);
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if let Some((stamp, image)) = self.cache.get(&path) {
            if *stamp == modified {
                return Ok(image.clone());
            }
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("image {}: {e}", path.display()))?;
        let (width, height, pixels) = decode_png(&bytes).map_err(|e| format!("image {}: {e}", path.display()))?;
        self.next_id += 1;
        let image = Arc::new(RgbaImage { id: self.next_id, width, height, pixels });
        log::info!("loaded image {} ({width}x{height})", path.display());
        self.cache.insert(path, (modified, image.clone()));
        Ok(image)
    }

    /// True if any cached image's file has changed since it was loaded.
    pub fn any_stale(&self) -> bool {
        self.cache.iter().any(|(path, (stamp, _))| std::fs::metadata(path).and_then(|m| m.modified()).ok() != *stamp)
    }
}

/// Path to target written relative to from_dir (using .. where needed), or None if they share no root.
pub fn relative_path(from_dir: &Path, target: &Path) -> Option<PathBuf> {
    let from: Vec<_> = from_dir.components().collect();
    let to: Vec<_> = target.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if common == 0 {
        return None;
    }
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    for part in &to[common..] {
        out.push(part.as_os_str());
    }
    Some(out)
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(color);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(data).unwrap();
        out
    }

    #[test]
    fn rgb_gains_opaque_alpha() {
        let bytes = encode(2, 1, png::ColorType::Rgb, &[1, 2, 3, 4, 5, 6]);
        let (w, h, px) = decode_png(&bytes).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(px, vec![1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn grey_expands_to_rgba() {
        let bytes = encode(1, 1, png::ColorType::GrayscaleAlpha, &[9, 7]);
        assert_eq!(decode_png(&bytes).unwrap().2, vec![9, 9, 9, 7]);
    }

    #[test]
    fn relative_paths_climb_with_dot_dot() {
        let rel = relative_path(Path::new("/a/b/docs"), Path::new("/a/b/img/x.png")).unwrap();
        assert_eq!(rel, PathBuf::from("../img/x.png"));
        let rel = relative_path(Path::new("/a/b"), Path::new("/a/b/x.png")).unwrap();
        assert_eq!(rel, PathBuf::from("x.png"));
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(decode_png(b"not a png").is_err());
    }

    #[test]
    fn the_shipped_background_loads() {
        let mut store = ImageStore::default();
        let image = store.get(concat!(env!("CARGO_MANIFEST_DIR"), "/data/background.png")).unwrap();
        assert_eq!((image.width, image.height), (307, 122));
        assert_eq!(image.pixels.len(), 307 * 122 * 4);
    }
}
