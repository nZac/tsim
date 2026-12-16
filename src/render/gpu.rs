//! wgpu renderer: draws the 3D scene, then alpha-blends the CPU-drawn 2D
//! canvas (menus, HUD) over it.

use crate::render::Frame;
use crate::render::math;
use crate::render::mesh::{self, Vertex};
use crate::render::structures::{self, MeshBuf};
use crate::ui::gfx::Canvas;
use crate::world::World;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::event_loop::OwnedDisplayHandle;
use winit::window::Window;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const OVERLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;
const SKY: wgpu::Color = wgpu::Color {
    r: 0.043,
    g: 0.059,
    b: 0.102,
    a: 1.0,
};

/// One terrain chunk on the GPU, plus its optional water quad.
struct Chunk {
    vertex: wgpu::Buffer,
    index: wgpu::Buffer,
    index_count: u32,
    water: Option<wgpu::Buffer>,
    min: [f32; 3],
    max: [f32; 3],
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
    target_format: wgpu::TextureFormat,

    scene_pipeline: wgpu::RenderPipeline,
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
    /// Indices for a water quad (shared by every chunk).
    water_index: wgpu::Buffer,
    globals: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    depth: wgpu::TextureView,
    scene: Option<SceneBuffers>,
    /// Roads and other ground decals, rebuilt when the sim's structures change.
    decals: DynMesh,
    /// Buildings and other standing structures, rebuilt with the decals.
    solids: DynMesh,
    /// The sim version `decals` was built from.
    structures_version: u64,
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
            .expect("failed to create surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .expect("no suitable GPU adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("failed to open GPU device");

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .expect("surface unsupported");
        // Colours are authored as plain sRGB bytes, so render through a non-sRGB view of the
        // surface; an sRGB view would encode them a second time and wash everything out.
        let target_format = config.format.remove_srgb_suffix();
        config.view_formats = vec![target_format];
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
            size: 64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(64),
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
        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene layout"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });
        let scene_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("scene"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &scene_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(target_format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // Translucent pipelines share the scene's vertices and layout: water and the hover
        // highlight (faint fill, brighter outline). They test depth but never write it.
        // Pulls ground decals towards the camera so they win against the terrain
        // they lie on, at any zoom, without visibly floating.
        let decal_bias = wgpu::DepthBiasState {
            constant: -64,
            slope_scale: -1.5,
            clamp: 0.0,
        };
        let translucent = |label: &str, entry: &str, bias: wgpu::DepthBiasState| {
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
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &scene_shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: target_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias,
                }),
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let none = wgpu::DepthBiasState::default();
        let water_pipeline = translucent("water", "fs_water", none);
        let fill_pipeline = translucent("hover fill", "fs_fill", none);
        let line_pipeline = translucent("hover line", "fs_line", none);
        let ghost_pipeline = translucent("ghost", "fs_ghost", decal_bias);
        let decal_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("decals"),
            layout: Some(&scene_layout),
            vertex: wgpu::VertexState {
                module: &scene_shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3],
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &scene_shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(target_format.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: wgpu::StencilState::default(),
                bias: decal_bias,
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let water_index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water indices"),
            contents: bytemuck::cast_slice(&[0u32, 1, 2, 0, 2, 3]),
            usage: wgpu::BufferUsages::INDEX,
        });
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
                    format: target_format,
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
        let depth = make_depth(&device, config.width, config.height);
        let decals = DynMesh::new(&device, "decals");
        let solids = DynMesh::new(&device, "solids");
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
            scene_pipeline,
            decal_pipeline,
            ghost_pipeline,
            water_pipeline,
            fill_pipeline,
            line_pipeline,
            hl_fill_vertex,
            hl_fill_index,
            hl_line_vertex,
            hl_line_index,
            water_index,
            globals,
            globals_bind_group,
            depth,
            scene: None,
            decals,
            solids,
            structures_version: 0,
            ghost,
            dynamic,
            overlay_pipeline,
            overlay_layout,
            overlay_sampler,
            overlay,
            overlay_stale: true,
            can_capture,
            screenshot: None,
        }
    }

    fn reconfigure(&mut self, width: u32, height: u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
        self.depth = make_depth(&self.device, self.config.width, self.config.height);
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
        for cz in 0..n {
            for cx in 0..n {
                let m = mesh::build_chunk(world, cx, cz);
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
        let mut highlight = false;
        if let Some(f) = &frame {
            let (world, camera) = (f.world, f.camera);
            self.upload_scene(world);
            if self.structures_version != f.sim.version {
                self.structures_version = f.sim.version;
                let decals = structures::build_decals(world, f.sim);
                self.decals.upload(&self.device, &self.queue, &decals);
                let solids = structures::build_solids(world, f.sim);
                self.solids.upload(&self.device, &self.queue, &solids);
            }
            let mut ghost = structures::build_overlay(world, &f.overlay);
            if let Some(g) = &f.ghost {
                ghost.append_ref(g);
            }
            self.ghost.upload(&self.device, &self.queue, &ghost);
            match &f.dynamic {
                Some(d) => self.dynamic.upload(&self.device, &self.queue, d),
                None => self.dynamic.count = 0,
            }
            let (hover, outline_width) = (f.hover, f.outline_width);
            let aspect = self.config.width as f32 / self.config.height as f32;
            let vp = camera.view_proj(aspect);
            self.queue
                .write_buffer(&self.globals, 0, bytemuck::cast_slice(&vp));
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

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(SKY),
                        store: wgpu::StoreOp::Store,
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
                    .collect();
                pass.set_pipeline(&self.scene_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                for c in &visible {
                    pass.set_vertex_buffer(0, c.vertex.slice(..));
                    pass.set_index_buffer(c.index.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..c.index_count, 0, 0..1);
                }
                self.dynamic.draw(&mut pass);
                self.solids.draw(&mut pass);
                pass.set_pipeline(&self.decal_pipeline);
                self.decals.draw(&mut pass);
                // Water last: it blends over the opaque terrain.
                pass.set_pipeline(&self.water_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_index_buffer(self.water_index.slice(..), wgpu::IndexFormat::Uint32);
                for c in &visible {
                    if let Some(w) = &c.water {
                        pass.set_vertex_buffer(0, w.slice(..));
                        pass.draw_indexed(0..6, 0, 0..1);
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
                    view: &view,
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

fn make_depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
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
