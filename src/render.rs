// --------------------------------------------------------------------------------------------------------------------
// GPU side: pipelines, buffers and textures for drawing a Scene, shared by the egui viewport and the PNG export.

use std::collections::HashMap;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use eframe::egui_wgpu::{self, wgpu};
use wgpu::util::DeviceExt;

use crate::document::Light;
use crate::geom::Vec2;
use crate::images::RgbaImage;
use crate::scene::{GpuPrim, Scene};

const SHADER: &str = include_str!("shaders/border.wgsl");

/// What part of the document lands on the render target, and how big that target is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Document point at the target's top left corner.
    pub origin: Vec2,
    /// Document units per target pixel.
    pub doc_per_px: f32,
    /// Target size in pixels.
    pub size_px: [f32; 2],
}

/// Mirrors Globals in border.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct Globals {
    view: [f32; 4],
    viewport: [f32; 4],
    light: [f32; 4],
    light2: [f32; 4],
}

/// Unit vector towards the light: x right, y down, z out of the page at the viewer.
pub fn light_vector(light: &Light) -> [f32; 3] {
    let (az, el) = (light.azimuth_deg.to_radians(), light.elevation_deg.clamp(1.0, 90.0).to_radians());
    [el.cos() * az.cos(), -el.cos() * az.sin(), el.sin()]
}

/// Owns everything on the GPU needed to draw scenes into targets of one texture format.
pub struct BorderRenderer {
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    scene_layout: wgpu::BindGroupLayout,
    image_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    globals: wgpu::Buffer,
    prim_buf: wgpu::Buffer,
    profile_buf: wgpu::Buffer,
    scene_group: wgpu::BindGroup,
    plain_image: wgpu::BindGroup,
    images: HashMap<u64, wgpu::BindGroup>,
    /// Per prim: image id to bind, and whether it casts a shadow.
    draws: Vec<(Option<u64>, bool)>,
    uploaded: u64,
}

impl std::fmt::Debug for BorderRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BorderRenderer({:?}, {} prims, {} images)", self.format, self.draws.len(), self.images.len())
    }
}

impl BorderRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("border shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let storage = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("border scene layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(1),
                storage(2),
            ],
        });
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("border image layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("border pipeline layout"),
            bind_group_layouts: &[&scene_layout, &image_layout],
            push_constant_ranges: &[],
        });
        let make_pipeline = |vs: &str, fs: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fs),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let pipeline = make_pipeline("vs_main", "fs_main");
        let shadow_pipeline = make_pipeline("vs_shadow", "fs_shadow");

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("border panel sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("border globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let prim_buf = storage_buffer(device, "border prims", bytemuck::bytes_of(&GpuPrim::default()));
        let profile_buf = storage_buffer(device, "border profiles", bytemuck::cast_slice(&[[0.0f32; 2]; 2]));
        let scene_group = make_scene_group(device, &scene_layout, &globals, &prim_buf, &profile_buf);
        let white = RgbaImage { id: 0, width: 1, height: 1, pixels: vec![255; 4] };
        let plain_image = make_image_group(device, queue, &image_layout, &sampler, &white);
        Self {
            format,
            pipeline,
            shadow_pipeline,
            scene_layout,
            image_layout,
            sampler,
            globals,
            prim_buf,
            profile_buf,
            scene_group,
            plain_image,
            images: HashMap::new(),
            draws: Vec::new(),
            uploaded: 0,
        }
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Sends the scene to the GPU, unless this generation is already there.
    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, scene: &Scene) {
        if scene.generation == self.uploaded {
            return;
        }
        self.prim_buf = storage_buffer(device, "border prims", bytemuck::cast_slice(&scene.prims));
        self.profile_buf = storage_buffer(device, "border profiles", bytemuck::cast_slice(&scene.profiles));
        self.scene_group = make_scene_group(device, &self.scene_layout, &self.globals, &self.prim_buf, &self.profile_buf);

        let mut wanted: HashMap<u64, &Arc<RgbaImage>> = HashMap::new();
        for img in scene.items.iter().filter_map(|it| it.image.as_ref()) {
            wanted.insert(img.id, img);
        }
        self.images.retain(|id, _| wanted.contains_key(id));
        for (id, img) in wanted {
            if !self.images.contains_key(&id) {
                let group = make_image_group(device, queue, &self.image_layout, &self.sampler, img);
                self.images.insert(id, group);
            }
        }
        self.draws = scene.items.iter().map(|it| (it.image.as_ref().map(|i| i.id), it.shadow)).collect();
        self.uploaded = scene.generation;
    }

    pub fn set_view(&self, queue: &wgpu::Queue, view: &View, light: &Light) {
        let l = light_vector(light);
        let globals = Globals {
            view: [view.origin.x, view.origin.y, view.doc_per_px.max(1e-6), 0.0],
            viewport: [view.size_px[0].max(1.0), view.size_px[1].max(1.0), if self.format.is_srgb() { 0.0 } else { 1.0 }, 0.0],
            light: [l[0], l[1], l[2], light.intensity.max(0.0)],
            light2: [
                light.environment.max(0.0),
                light.shadow_length.max(0.0),
                light.shadow_softness.max(0.0),
                light.shadow_opacity.clamp(0.0, 1.0),
            ],
        };
        queue.write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
    }

    /// Records the draws: for each prim in order, its shadow and then the prim itself.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_bind_group(0, &self.scene_group, &[]);
        let mut bound: Option<Option<u64>> = None;
        for (i, (image, shadow)) in self.draws.iter().enumerate() {
            let i = i as u32;
            if bound != Some(*image) {
                let group = image.and_then(|id| self.images.get(&id)).unwrap_or(&self.plain_image);
                pass.set_bind_group(1, group, &[]);
                bound = Some(*image);
            }
            if *shadow {
                pass.set_pipeline(&self.shadow_pipeline);
                pass.draw(0..6, i..i + 1);
            }
            pass.set_pipeline(&self.pipeline);
            pass.draw(0..6, i..i + 1);
        }
    }
}

fn storage_buffer(device: &wgpu::Device, label: &str, bytes: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    })
}

fn make_scene_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    globals: &wgpu::Buffer,
    prims: &wgpu::Buffer,
    profiles: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("border scene group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: prims.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: profiles.as_entire_binding() },
        ],
    })
}

fn make_image_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    image: &RgbaImage,
) -> wgpu::BindGroup {
    let size = wgpu::Extent3d { width: image.width.max(1), height: image.height.max(1), depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("border panel image"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &image.pixels,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * size.width), rows_per_image: Some(size.height) },
        size,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("border image group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
        ],
    })
}

// --------------------------------------------------------------------------------------------------------------------
// egui viewport hook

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

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globals_match_the_shader_layout() {
        assert_eq!(std::mem::size_of::<Globals>(), 64);
    }

    #[test]
    fn light_from_top_left_points_up_and_left() {
        let light = Light { azimuth_deg: 135.0, elevation_deg: 45.0, ..Light::default() };
        let [x, y, z] = light_vector(&light);
        assert!(x < 0.0 && y < 0.0 && z > 0.0);
        assert!(((x * x + y * y + z * z) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn shader_parses_and_validates() {
        use wgpu::naga;
        let module = naga::front::wgsl::parse_str(SHADER).unwrap();
        let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
        validator.validate(&module).unwrap();
    }
}
