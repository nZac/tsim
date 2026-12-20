//! wgpu renderer: draws the 3D scene, then alpha-blends the CPU-drawn 2D
//! canvas (menus, HUD) over it.

use crate::debug::{self, CrashKind};
use crate::render::Frame;
use crate::render::layers::{self, LAYERS, Pass};
use crate::render::look::{self, Globals};
use crate::render::math;
use crate::render::mesh::{self, Vertex};
use crate::render::models::{self, MeshBuf};
use crate::ui::gfx::Canvas;
use crate::world::World;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use wgpu::util::DeviceExt;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OVERLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// How often `Gpu::buffer_bytes` is published to the watchdog.
const PUBLISH_EVERY: Duration = Duration::from_secs(1);

/// An uncaptured wgpu error: the first one writes a report, later ones only
/// go into the action log so a broken frame loop doesn't flood the disk.
fn on_gpu_error(
    first: &AtomicBool,
    err: &impl std::fmt::Display,
    report: impl FnOnce(&str),
    note: impl FnOnce(String),
) {
    let message = format!("uncaptured GPU error: {err}");
    if first.swap(false, Ordering::Relaxed) {
        eprintln!("{message}");
        report(&message);
    } else {
        note(message);
    }
}

/// Bytes a single-mip texture occupies.
fn texture_bytes(t: &wgpu::Texture) -> u64 {
    let s = t.size();
    let texel = t.format().block_copy_size(None).unwrap_or(4);
    u64::from(s.width)
        * u64::from(s.height)
        * u64::from(s.depth_or_array_layers)
        * u64::from(t.sample_count())
        * u64::from(texel)
}

/// One terrain chunk on the GPU, plus its optional water quad.
struct Chunk {
    vertex: wgpu::Buffer,
    /// The full-detail surface, then the walls of a border chunk.
    index: wgpu::Buffer,
    index_count: u32,
    water: Option<wgpu::Buffer>,
    min: [f32; 3],
    max: [f32; 3],
}

impl Chunk {
    /// Distance from `eye` to the nearest point of the chunk's box, in tiles.
    fn distance(&self, eye: [f32; 3]) -> f32 {
        let d: f32 = (0..3)
            .map(|k| {
                (self.min[k] - eye[k])
                    .max(eye[k] - self.max[k])
                    .max(0.0)
                    .powi(2)
            })
            .sum();
        d.sqrt()
    }

    /// The level of detail to draw this chunk at, seen from `eye`.
    fn lod(&self, eye: [f32; 3]) -> usize {
        mesh::lod_for(self.distance(eye))
    }
}

/// Draws a terrain chunk's surface and skirts at the detail its distance from
/// `eye` calls for, then its walls (if it is on the world's border).
fn draw_chunk(
    pass: &mut wgpu::RenderPass,
    c: &Chunk,
    lods: &[(wgpu::Buffer, u32, u32)],
    eye: [f32; 3],
) {
    let (index, _, count) = &lods[c.lod(eye)];
    pass.set_vertex_buffer(0, c.vertex.slice(..));
    pass.set_index_buffer(index.slice(..), wgpu::IndexFormat::Uint32);
    pass.draw_indexed(0..*count, 0, 0..1);
    if c.index_count > mesh::SURFACE_INDICES {
        pass.set_index_buffer(c.index.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(mesh::SURFACE_INDICES..c.index_count, 0, 0..1);
    }
}

struct SceneBuffers {
    world_id: u32,
    chunks: Vec<Chunk>,
}

/// Indexed geometry in GPU buffers that grow as needed, for meshes rewritten often.
struct DynMesh {
    label: &'static str,
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    count: u32,
}

impl DynMesh {
    fn new(device: &wgpu::Device, label: &'static str) -> Self {
        let (vertex, index) = Self::buffers(device, label, 1024, 2048);
        Self {
            label,
            vertex,
            index,
            count: 0,
        }
    }

    fn buffers(
        device: &wgpu::Device,
        label: &str,
        vertices: u64,
        indices: u64,
    ) -> (wgpu::Buffer, wgpu::Buffer) {
        let make = |size, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        (
            make(
                vertices * std::mem::size_of::<Vertex>() as u64,
                wgpu::BufferUsages::VERTEX,
            ),
            make(indices * 4, wgpu::BufferUsages::INDEX),
        )
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, m: &MeshBuf) {
        self.count = m.indices.len() as u32;
        if m.indices.is_empty() {
            return;
        }
        let vbytes = (m.vertices.len() * std::mem::size_of::<Vertex>()) as u64;
        let ibytes = (m.indices.len() * 4) as u64;
        if vbytes > self.vertex.size() || ibytes > self.index.size() {
            let (v, i) = Self::buffers(
                device,
                self.label,
                (m.vertices.len() as u64 * 2).next_power_of_two(),
                (m.indices.len() as u64 * 2).next_power_of_two(),
            );
            self.vertex = v;
            self.index = i;
        }
        queue.write_buffer(&self.vertex, 0, bytemuck::cast_slice(&m.vertices));
        queue.write_buffer(&self.index, 0, bytemuck::cast_slice(&m.indices));
    }

    fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        if self.count > 0 {
            pass.set_vertex_buffer(0, self.vertex.slice(..));
            pass.set_index_buffer(self.index.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..self.count, 0, 0..1);
        }
    }
}

/// A layer's GPU buffer and the `(world id, version)` it was built from.
struct LayerMesh {
    mesh: DynMesh,
    pass: Pass,
    built: Option<(u32, u64)>,
}

struct Overlay {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

pub struct Gpu {
    pub window: Arc<Window>,
    instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    /// The sRGB view format the 3D scene renders through.
    target_format: wgpu::TextureFormat,
    /// The plain (non-sRGB) view format the UI overlay renders through.
    ui_format: wgpu::TextureFormat,

    /// The ground: lit per triangle, for a faceted look.
    terrain_pipeline: wgpu::RenderPipeline,
    scene_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    /// Opaque geometry lying on the ground (roads), pulled towards the camera in depth.
    decal_pipeline: wgpu::RenderPipeline,
    /// Translucent previews on the ground, also pulled forward.
    ghost_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    fill_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    /// Hover highlight geometry, rewritten whenever the hovered tile changes.
    hl_fill_vertex: wgpu::Buffer,
    hl_fill_index: wgpu::Buffer,
    hl_line_vertex: wgpu::Buffer,
    hl_line_index: wgpu::Buffer,
    /// Indices for each level of detail of a chunk's surface and skirts
    /// (shared by every chunk), with how many are surface (also used for
    /// water) and how many in all.
    lod_index: Vec<(wgpu::Buffer, u32, u32)>,
    globals: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    /// Renders the shadow map from the sun.
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_view: wgpu::TextureView,
    /// The shadow map and its sampler, for the scene shaders (group 1).
    shadow_bind_group: wgpu::BindGroup,
    depth: wgpu::TextureView,
    /// Samples per pixel for the 3D scene (4 = 4x MSAA, 1 = off).
    samples: u32,
    /// The multisampled colour target the 3D scene draws into, resolved into the
    /// surface at the end of the pass. `None` without MSAA.
    msaa: Option<wgpu::TextureView>,
    scene: Option<SceneBuffers>,
    /// One buffer per entry of `layers::LAYERS`, in the same order.
    layers: Vec<LayerMesh>,
    /// Previews (tile tints, ghost geometry).
    ghost: DynMesh,
    /// Vehicles and other moving things.
    dynamic: DynMesh,

    overlay_pipeline: wgpu::RenderPipeline,
    overlay_layout: wgpu::BindGroupLayout,
    overlay_sampler: wgpu::Sampler,
    overlay: Overlay,
    /// The overlay texture was just (re)created and holds no UI yet.
    overlay_stale: bool,
    /// When the renderer started; animations run on this clock.
    started: std::time::Instant,
    /// When `buffer_bytes` was last published to the watchdog.
    published: Option<Instant>,
    /// The surface can be copied from (needed for screenshots).
    can_capture: bool,
    /// Save the next frame to this PNG file (dev `--screenshot`).
    pub screenshot: Option<std::path::PathBuf>,
}

impl Gpu {
    pub fn new(window: Arc<Window>, display: OwnedDisplayHandle) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(display),
        ));
        let surface = instance
            .create_surface(window.clone())
            .unwrap_or_else(|e| debug::fatal("create surface", e));
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .unwrap_or_else(|e| debug::fatal("request adapter", e));
        let info = adapter.get_info();
        debug::set_gpu(
            format!("{} ({} {})", info.name, info.driver, info.driver_info),
            info.backend.to_string(),
        );
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .unwrap_or_else(|e| debug::fatal("request device", e));
        // wgpu's default handler panics; report the first error and note the rest.
        let first_error = AtomicBool::new(true);
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            on_gpu_error(
                &first_error,
                &e,
                |m| debug::report(CrashKind::GpuError, m),
                debug::note,
            )
        }));

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .unwrap_or_else(|| debug::fatal("configure surface", "surface unsupported by adapter"));
        // The scene is lit in linear RGB and renders through an sRGB view of the
        // surface, so the GPU encodes it for the screen. The UI canvas is already
        // sRGB bytes, so it renders through a plain view that leaves them alone.
        let ui_format = config.format.remove_srgb_suffix();
        let target_format = ui_format.add_srgb_suffix();
        config.view_formats = vec![ui_format, target_format];
        let can_capture = surface
            .get_capabilities(&adapter)
            .usages
            .contains(wgpu::TextureUsages::COPY_SRC);
        if can_capture {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        surface.configure(&device, &config);

        // --- scene pipeline ---
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Globals>() as u64),
                },
                count: None,
            }],
        });
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals.as_entire_binding(),
            }],
        });
        let scene_shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));

        // --- shadow map ---
        // A depth texture the shadow pass renders into from the sun, then the
        // scene reads through a comparison sampler: each lookup answers "is this
        // point farther from the sun than what the map recorded?", already
        // blended across the 2x2 nearest texels.
        let shadow_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("shadow map"),
                size: wgpu::Extent3d {
                    width: look::SHADOW_SIZE,
                    height: look::SHADOW_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let shadow_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                    count: None,
                },
            ],
        });
        let shadow_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow"),
            layout: &shadow_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                },
            ],
        });
        // The shadow pass only needs the globals; it can't also bind the map it
        // is writing.
        let shadow_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("shadow pass layout"),
                bind_group_layouts: &[Some(&globals_layout)],
                immediate_size: 0,
            });
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow pass"),
            layout: Some(&shadow_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &scene_shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                })],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                // Recorded depths are pushed slightly away from the sun, more on
                // surfaces seen edge-on, so a lit surface doesn't shadow itself.
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&shadow_layout)],
            immediate_size: 0,
        });
        // Pulls ground decals towards the camera so they win against the terrain
        // they lie on, at any zoom, without visibly floating.
        let decal_bias = wgpu::DepthBiasState {
            constant: -64,
            slope_scale: -1.5,
            clamp: 0.0,
        };
        let samples = msaa_samples(&adapter, target_format);
        // Every 3D pipeline shares the vertex layout, the globals and the sample count.
        // They differ in fragment shader, blending, depth writes and depth bias.
        let pipeline = |label: &str,
                        entry: &str,
                        blend: bool,
                        depth_write: bool,
                        bias: wgpu::DepthBiasState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&scene_layout),
                vertex: wgpu::VertexState {
                    module: &scene_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &scene_shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias,
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let none = wgpu::DepthBiasState::default();
        // Opaque: write depth, no blending.
        let terrain_pipeline = pipeline("terrain", "fs_terrain", false, true, none);
        let scene_pipeline = pipeline("scene", "fs_main", false, true, none);
        let decal_pipeline = pipeline("decals", "fs_main", false, true, decal_bias);
        // Translucent (water, the hover highlight, previews): test depth but never write it.
        let water_pipeline = pipeline("water", "fs_water", true, false, none);
        let fill_pipeline = pipeline("hover fill", "fs_fill", true, false, none);
        let line_pipeline = pipeline("hover line", "fs_line", true, false, none);
        let ghost_pipeline = pipeline("ghost", "fs_ghost", true, false, decal_bias);
        // The sky: a fullscreen triangle with no vertex buffer, drawn first. It
        // passes every depth test and writes no depth, so everything covers it.
        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &scene_shader,
                entry_point: Some("vs_sky"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene_shader,
                entry_point: Some("fs_sky"),
                compilation_options: Default::default(),
                targets: &[Some(target_format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: none,
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });
        let lod_index = (0..mesh::LOD_STRIDES.len())
            .map(|level| {
                let (indices, surface) = mesh::lod_indices(level);
                let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("terrain lod indices"),
                    contents: bytemuck::cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                (buffer, surface, indices.len() as u32)
            })
            .collect();
        let vertex_size = std::mem::size_of::<Vertex>() as wgpu::BufferAddress;
        let dynamic_vertices = |label, count: u64| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: vertex_size * count,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let hl_fill_vertex = dynamic_vertices("hover fill vertices", 4);
        let hl_line_vertex = dynamic_vertices("hover line vertices", 16);
        // The fill's triangles follow the terrain's own diagonal (a,c,b) (b,c,d).
        let hl_fill_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hover fill indices"),
            contents: bytemuck::cast_slice(&[0u32, 2, 1, 1, 2, 3]),
            usage: wgpu::BufferUsages::INDEX,
        });
        let line_indices: Vec<u32> = (0..4u32)
            .flat_map(|i| {
                let b = i * 4;
                [b, b + 1, b + 2, b + 2, b + 1, b + 3]
            })
            .collect();
        let hl_line_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("hover line indices"),
            contents: bytemuck::cast_slice(&line_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        // --- overlay pipeline ---
        let overlay_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("overlay layout"),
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
        let overlay_shader = device.create_shader_module(wgpu::include_wgsl!("overlay.wgsl"));
        let overlay_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("overlay pipeline layout"),
                bind_group_layouts: &[Some(&overlay_layout)],
                immediate_size: 0,
            });
        let overlay_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("overlay"),
            layout: Some(&overlay_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &overlay_shader,
                entry_point: Some("vs_overlay"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &overlay_shader,
                entry_point: Some("fs_overlay"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: ui_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let overlay_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let overlay = make_overlay(
            &device,
            &overlay_layout,
            &overlay_sampler,
            config.width,
            config.height,
        );
        let depth = make_depth(&device, config.width, config.height, samples);
        let msaa = make_msaa(&device, target_format, config.width, config.height, samples);
        let layers = LAYERS
            .iter()
            .map(|l| LayerMesh {
                mesh: DynMesh::new(&device, l.name),
                pass: l.pass,
                built: None,
            })
            .collect();
        let ghost = DynMesh::new(&device, "ghost");
        let dynamic = DynMesh::new(&device, "dynamic");

        Self {
            window,
            instance,
            surface,
            device,
            queue,
            config,
            target_format,
            ui_format,
            terrain_pipeline,
            scene_pipeline,
            sky_pipeline,
            decal_pipeline,
            ghost_pipeline,
            water_pipeline,
            fill_pipeline,
            line_pipeline,
            hl_fill_vertex,
            hl_fill_index,
            hl_line_vertex,
            hl_line_index,
            lod_index,
            globals,
            globals_bind_group,
            shadow_pipeline,
            shadow_view,
            shadow_bind_group,
            depth,
            samples,
            msaa,
            scene: None,
            layers,
            ghost,
            dynamic,
            overlay_pipeline,
            overlay_layout,
            overlay_sampler,
            overlay,
            overlay_stale: true,
            started: std::time::Instant::now(),
            published: None,
            can_capture,
            screenshot: None,
        }
    }

    /// Bytes of every GPU buffer and texture the renderer holds now (the
    /// surface's own textures and one-off screenshot buffers aside).
    pub fn buffer_bytes(&self) -> u64 {
        let dyn_mesh = |m: &DynMesh| m.vertex.size() + m.index.size();
        let chunks: u64 = self
            .scene
            .iter()
            .flat_map(|s| &s.chunks)
            .map(|c| c.vertex.size() + c.index.size() + c.water.as_ref().map_or(0, |w| w.size()))
            .sum();
        let layers: u64 = self.layers.iter().map(|l| dyn_mesh(&l.mesh)).sum();
        let lods: u64 = self.lod_index.iter().map(|(b, _, _)| b.size()).sum();
        let buffers = chunks
            + layers
            + lods
            + dyn_mesh(&self.ghost)
            + dyn_mesh(&self.dynamic)
            + self.globals.size()
            + self.hl_fill_vertex.size()
            + self.hl_fill_index.size()
            + self.hl_line_vertex.size()
            + self.hl_line_index.size();
        let textures = texture_bytes(self.shadow_view.texture())
            + texture_bytes(self.depth.texture())
            + self.msaa.as_ref().map_or(0, |v| texture_bytes(v.texture()))
            + texture_bytes(&self.overlay.texture);
        buffers + textures
    }

    /// Publishes [`Self::buffer_bytes`] to the watchdog, at most once a second.
    fn publish_bytes(&mut self) {
        let now = Instant::now();
        if self.published.is_none_or(|t| now - t >= PUBLISH_EVERY) {
            self.published = Some(now);
            debug::publish_gpu_buffer_bytes(self.buffer_bytes());
        }
    }

    /// Draws every layer of one pass, in registry order, with the bound pipeline.
    fn draw_layers<'a>(&'a self, pass: Pass, rp: &mut wgpu::RenderPass<'a>) {
        for l in self.layers.iter().filter(|l| l.pass == pass) {
            l.mesh.draw(rp);
        }
    }

    fn reconfigure(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
        let (w, h) = (self.config.width, self.config.height);
        self.depth = make_depth(&self.device, w, h, self.samples);
        self.msaa = make_msaa(&self.device, self.target_format, w, h, self.samples);
        self.overlay = make_overlay(
            &self.device,
            &self.overlay_layout,
            &self.overlay_sampler,
            self.config.width,
            self.config.height,
        );
        self.overlay_stale = true;
    }

    fn upload_scene(&mut self, world: &World) {
        if self.scene.as_ref().is_some_and(|s| s.world_id == world.id) {
            return;
        }
        let n = mesh::chunks_per_side(world);
        let mut chunks = Vec::with_capacity((n * n) as usize);
        for m in mesh::build_chunks(world) {
            let buffer = |label, contents: &[u8], usage| {
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents,
                        usage,
                    })
            };
            chunks.push(Chunk {
                vertex: buffer(
                    "chunk vertices",
                    bytemuck::cast_slice(&m.vertices),
                    wgpu::BufferUsages::VERTEX,
                ),
                index: buffer(
                    "chunk indices",
                    bytemuck::cast_slice(&m.indices),
                    wgpu::BufferUsages::INDEX,
                ),
                index_count: m.indices.len() as u32,
                water: m.water.map(|w| {
                    buffer(
                        "water vertices",
                        bytemuck::cast_slice(&w),
                        wgpu::BufferUsages::VERTEX,
                    )
                }),
                min: m.min,
                max: m.max,
            });
        }
        self.scene = Some(SceneBuffers {
            world_id: world.id,
            chunks,
        });
    }

    /// Draws one frame: the 3D scene (if any) and then the canvas on top.
    /// `ui_changed` says the canvas differs from the last frame; otherwise the
    /// overlay texture is reused as is.
    pub fn render(&mut self, frame: Option<Frame>, canvas: &Canvas, ui_changed: bool) {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        if size.width != self.config.width || size.height != self.config.height {
            self.reconfigure(size.width, size.height);
        }

        let mut frustum = None;
        let mut sun_frustum = None;
        // Where terrain detail is measured from, and how far the fog lets us see.
        let mut eye = [0.0; 3];
        let mut fog_end = f32::INFINITY;
        let mut highlight = false;
        if let Some(f) = &frame {
            let (world, camera) = (f.world, f.camera);
            eye = camera.eye();
            fog_end = look::fog_end(camera);
            self.upload_scene(world);
            for (layer, gpu) in LAYERS.iter().zip(&mut self.layers) {
                let key = (world.id, (layer.version)(f.sim));
                if gpu.built != Some(key) {
                    gpu.built = Some(key);
                    let m = layers::build(layer, world, f.sim);
                    gpu.mesh.upload(&self.device, &self.queue, &m);
                }
            }
            let mut ghost = models::preview::tiles(world, &f.overlay);
            if let Some(g) = &f.ghost {
                ghost.append_ref(g);
            }
            self.ghost.upload(&self.device, &self.queue, &ghost);
            let vehicles = models::vehicles::build(world, f.sim, f.alpha, f.selected_vehicle);
            self.dynamic.upload(&self.device, &self.queue, &vehicles);
            let (hover, outline_width) = (f.hover, f.outline_width);
            let aspect = self.config.width as f32 / self.config.height as f32;
            let time = self.started.elapsed().as_secs_f32();
            // The shadow map covers kilometres in an overview. Fade out its
            // coarse shadows with distance, then skip the shadow draw and sampling.
            let shadow_fade = ((2200.0 - camera.distance_m()) / 1000.0).clamp(0.0, 1.0);
            let shadows = f.shadows * shadow_fade;
            let globals = Globals::new(camera, aspect, world.size as f32, shadows, time);
            if shadows > 0.0 {
                sun_frustum = Some(math::frustum_planes(&globals.light_view_proj));
            }
            let vp = globals.view_proj;
            self.queue
                .write_buffer(&self.globals, 0, bytemuck::bytes_of(&globals));
            frustum = Some(math::frustum_planes(&vp));
            if let Some(tile) = hover {
                let h = mesh::build_highlight(world, tile, camera.distance(), outline_width);
                self.queue
                    .write_buffer(&self.hl_fill_vertex, 0, bytemuck::cast_slice(&h.fill));
                self.queue
                    .write_buffer(&self.hl_line_vertex, 0, bytemuck::cast_slice(&h.line));
                highlight = true;
            }
        }

        if (ui_changed || self.overlay_stale)
            && canvas.width as u32 == self.config.width
            && canvas.height as u32 == self.config.height
        {
            self.overlay_stale = false;
            self.queue.write_texture(
                self.overlay.texture.as_image_copy(),
                bytemuck::cast_slice(&canvas.pixels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.config.width * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: self.config.width,
                    height: self.config.height,
                    depth_or_array_layers: 1,
                },
            );
        }
        self.publish_bytes();

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Occluded | wgpu::CurrentSurfaceTexture::Timeout => return,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                drop(t);
                self.reconfigure(self.config.width, self.config.height);
                return;
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.reconfigure(self.config.width, self.config.height);
                return;
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                if let Ok(s) = self.instance.create_surface(self.window.clone()) {
                    self.surface = s;
                }
                self.reconfigure(self.config.width, self.config.height);
                return;
            }
            wgpu::CurrentSurfaceTexture::Validation => return,
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.target_format),
            ..Default::default()
        });
        let ui_view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.ui_format),
            ..Default::default()
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        {
            // The shadow pass: draw everything that casts a shadow (terrain,
            // buildings, vehicles; not flat roads or water) as seen from the sun,
            // keeping only depth. With shadows off it just clears the map, so
            // every lookup finds the sun unblocked.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadow pass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some(planes), Some(s)) = (sun_frustum, &self.scene) {
                pass.set_pipeline(&self.shadow_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                for c in s
                    .chunks
                    .iter()
                    .filter(|c| math::aabb_in_frustum(&planes, c.min, c.max))
                {
                    draw_chunk(&mut pass, c, &self.lod_index, eye);
                }
                self.draw_layers(Pass::Solid, &mut pass);
                self.dynamic.draw(&mut pass);
            }
        }
        {
            // With MSAA the scene draws into the multisampled target, and the GPU
            // averages each pixel's samples into the surface (the "resolve") at the
            // end of the pass. The samples themselves are then thrown away.
            let (target, resolve_target, store) = match &self.msaa {
                Some(msaa) => (msaa, Some(&view), wgpu::StoreOp::Discard),
                None => (&view, None, wgpu::StoreOp::Store),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: look::CLEAR[0] as f64,
                            g: look::CLEAR[1] as f64,
                            b: look::CLEAR[2] as f64,
                            a: 1.0,
                        }),
                        store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if let (Some(planes), Some(s)) = (frustum, &self.scene) {
                let visible: Vec<&Chunk> = s
                    .chunks
                    .iter()
                    .filter(|c| math::aabb_in_frustum(&planes, c.min, c.max))
                    .filter(|c| c.distance(eye) < fog_end)
                    .collect();
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_bind_group(1, &self.shadow_bind_group, &[]);
                pass.set_pipeline(&self.sky_pipeline);
                pass.draw(0..3, 0..1);
                pass.set_pipeline(&self.terrain_pipeline);
                for c in &visible {
                    draw_chunk(&mut pass, c, &self.lod_index, eye);
                }
                pass.set_pipeline(&self.scene_pipeline);
                self.dynamic.draw(&mut pass);
                self.draw_layers(Pass::Solid, &mut pass);
                pass.set_pipeline(&self.decal_pipeline);
                self.draw_layers(Pass::Decal, &mut pass);
                // Water last: it blends over the opaque terrain.
                pass.set_pipeline(&self.water_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                for c in &visible {
                    if let Some(w) = &c.water {
                        let (index, surface, _) = &self.lod_index[c.lod(eye)];
                        pass.set_index_buffer(index.slice(..), wgpu::IndexFormat::Uint32);
                        pass.set_vertex_buffer(0, w.slice(..));
                        pass.draw_indexed(0..*surface, 0, 0..1);
                    }
                }
                pass.set_pipeline(&self.ghost_pipeline);
                self.ghost.draw(&mut pass);
                if highlight {
                    pass.set_pipeline(&self.fill_pipeline);
                    pass.set_bind_group(0, &self.globals_bind_group, &[]);
                    pass.set_vertex_buffer(0, self.hl_fill_vertex.slice(..));
                    pass.set_index_buffer(self.hl_fill_index.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..6, 0, 0..1);
                    pass.set_pipeline(&self.line_pipeline);
                    pass.set_vertex_buffer(0, self.hl_line_vertex.slice(..));
                    pass.set_index_buffer(self.hl_line_index.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..24, 0, 0..1);
                }
            }
        }
        {
            // The overlay needs no depth, but it must share the pass's attachments layout,
            // so it gets its own pass that loads the colour written above.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &ui_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.overlay_pipeline);
            pass.set_bind_group(0, &self.overlay.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        let capture = self
            .screenshot
            .take()
            .filter(|_| self.can_capture)
            .map(|path| (path, self.copy_frame(&mut encoder, &frame.texture)));
        self.queue.submit([encoder.finish()]);
        if let Some((path, buffer)) = capture {
            match self.save_frame(&buffer, &path) {
                Ok(()) => eprintln!("screenshot: wrote {}", path.display()),
                Err(e) => eprintln!("screenshot: {e}"),
            }
        }
        self.window.pre_present_notify();
        self.queue.present(frame);
    }
}

/// Bytes per row of a frame copied into a buffer (rows are padded to 256).
fn padded_row(width: u32) -> u32 {
    (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT
}

impl Gpu {
    /// Queues a copy of the finished frame into a readable buffer.
    fn copy_frame(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> wgpu::Buffer {
        let (w, h) = (self.config.width, self.config.height);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot"),
            size: (padded_row(w) * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row(w)),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        buffer
    }

    /// Waits for a copied frame and writes it as an RGB PNG.
    fn save_frame(&self, buffer: &wgpu::Buffer, path: &std::path::Path) -> Result<(), String> {
        let (w, h) = (self.config.width, self.config.height);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        let data = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| format!("{e:?}"))?;
        let bgr = matches!(
            self.config.format.remove_srgb_suffix(),
            wgpu::TextureFormat::Bgra8Unorm
        );
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for row in data.chunks(padded_row(w) as usize).take(h as usize) {
            for px in row[..(w * 4) as usize].chunks(4) {
                if bgr {
                    rgb.extend([px[2], px[1], px[0]]);
                } else {
                    rgb.extend([px[0], px[1], px[2]]);
                }
            }
        }
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgb).map_err(|e| e.to_string())
    }
}

/// 4x MSAA if the GPU can multisample the surface format, otherwise none.
fn msaa_samples(adapter: &wgpu::Adapter, format: wgpu::TextureFormat) -> u32 {
    let flags = adapter.get_texture_format_features(format).flags;
    if flags.sample_count_supported(4) {
        4
    } else {
        1
    }
}

fn make_msaa(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    samples: u32,
) -> Option<wgpu::TextureView> {
    (samples > 1).then(|| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("msaa colour"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&wgpu::TextureViewDescriptor::default())
    })
}

fn make_depth(device: &wgpu::Device, width: u32, height: u32, samples: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&wgpu::TextureViewDescriptor::default())
}

fn make_overlay(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
) -> Overlay {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("overlay"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OVERLAY_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("overlay"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    Overlay {
        texture,
        bind_group,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_gpu_error_writes_a_report() {
        let first = AtomicBool::new(true);
        let mut reports = Vec::new();
        let mut notes = Vec::new();
        for e in ["lost", "again", "and again"] {
            on_gpu_error(
                &first,
                &e,
                |m| reports.push(m.to_string()),
                |m| notes.push(m),
            );
        }
        assert_eq!(reports, ["uncaptured GPU error: lost"]);
        assert_eq!(
            notes,
            [
                "uncaptured GPU error: again",
                "uncaptured GPU error: and again"
            ]
        );
    }
}
