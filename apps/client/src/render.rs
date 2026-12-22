use anyhow::Context;
use bytemuck::{Pod, Zeroable};
use engine_core::{EntityKind, MapDocument, ModelPart};
use engine_renderer::GraphicsBackend;
use game_runtime::BOT_ID;
use glam::{Mat4, Vec3};
use net_protocol::PlayerState;
use scene_assets::WrappingMode;
use std::{path::Path, sync::Arc};
use wgpu::util::DeviceExt;
use winit::{dpi::PhysicalSize, window::Window};

mod effects;
mod hud;
mod launcher;
pub use launcher::LauncherView;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    color: [f32; 4],
    uv: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_projection: [[f32; 4]; 4],
}

struct Batch {
    vertices: wgpu::Buffer,
    count: u32,
    material: wgpu::BindGroup,
}

pub struct Renderer {
    instance: wgpu::Instance,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    effect_pipeline: wgpu::RenderPipeline,
    hud_pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_bind_group: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    white: wgpu::BindGroup,
    batches: Vec<Batch>,
    launcher_parts: Vec<ModelPart>,
    depth_view: wgpu::TextureView,
    size: PhysicalSize<u32>,
}

impl Renderer {
    pub async fn new(
        window: Arc<Window>,
        map: &MapDocument,
        asset_root: &Path,
        launcher_parts: &[ModelPart],
    ) -> anyhow::Result<Self> {
        let size = window.inner_size();
        let backend = GraphicsBackend::preferred_for_current_platform();
        let mut instance_descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        instance_descriptor.backends = backend.wgpu_backends();
        let instance = wgpu::Instance::new(instance_descriptor);
        let surface = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                ..Default::default()
            })
            .await
            .context("no compatible DX12/Vulkan graphics adapter was found")?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("fps-game-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            })
            .await?;
        let width = size.width.max(1);
        let height = size.height.max(1);
        let config = surface
            .get_default_config(&adapter, width, height)
            .context("the graphics adapter does not support a presentable surface")?;
        surface.configure(&device, &config);

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fps-camera-uniform"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fps-camera-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fps-camera-bind-group"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("base color material"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fps-flat-color-shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fps-pipeline-layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&material_layout)],
            immediate_size: 0,
        });
        const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x2];
        let create_pipeline = |label, entry, depth_stencil| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &ATTRIBUTES,
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipeline = create_pipeline(
            "fps-3d-pipeline",
            "vs_main",
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
        );
        let effect_pipeline = create_pipeline(
            "fps-effects-pipeline",
            "vs_main",
            Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
        );
        let hud_pipeline = create_pipeline("fps-hud-pipeline", "vs_overlay", None);

        let white_texture = upload_texture(&device, &queue, 1, 1, &[255; 4]);
        let clamp = [WrappingMode::ClampToEdge; 2];
        let white = material(&device, &material_layout, &white_texture, clamp);
        let mut blocks = Vec::new();
        for entity in map
            .entities
            .iter()
            .filter(|entity| entity.kind == EntityKind::Static)
        {
            cube(
                &mut blocks,
                Vec3::from_array(entity.position),
                Vec3::from_array(entity.block_size()),
                entity.color.unwrap_or([0.27, 0.33, 0.39]),
            );
        }
        let mut batches = Vec::new();
        if !blocks.is_empty() {
            batches.push(batch(&device, &blocks, white.clone()));
        }
        for model in &map.imported_models {
            let scene = scene_assets::load_model(asset_root.join(&model.source))?;
            let mut textures = Vec::with_capacity(scene.textures.len());
            for texture in &scene.textures {
                let limit = device.limits().max_texture_dimension_2d;
                anyhow::ensure!(
                    texture.width <= limit && texture.height <= limit,
                    "Texture in {} exceeds the graphics adapter limit",
                    model.source
                );
                textures.push(upload_texture(
                    &device,
                    &queue,
                    texture.width,
                    texture.height,
                    &texture.rgba8,
                ));
            }
            for primitive in scene.primitives {
                let vertices: Vec<_> = primitive
                    .vertices
                    .iter()
                    .map(|vertex| Vertex {
                        position: (Vec3::from_array(vertex.position)
                            * Vec3::from_array(model.scale)
                            + Vec3::from_array(model.position))
                        .to_array(),
                        color: [
                            vertex.color[0],
                            vertex.color[1],
                            vertex.color[2],
                            vertex.color[3],
                        ],
                        uv: vertex.uv,
                    })
                    .collect();
                if vertices.is_empty() {
                    continue;
                }
                let binding = primitive.texture.map_or_else(
                    || white.clone(),
                    |index| material(&device, &material_layout, &textures[index], primitive.wrap),
                );
                batches.push(batch(&device, &vertices, binding));
            }
        }
        let launcher_vertices =
            scene_assets::weapon_geometry(launcher_parts, Default::default()).len();
        let dynamic_capacity = launcher_vertices + 36 * 512;
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("actor, projectile, launcher and HUD geometry"),
            size: (dynamic_capacity * std::mem::size_of::<Vertex>()) as u64,
            mapped_at_creation: false,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let depth_view = create_depth(&device, width, height);
        println!(
            "Graphics backend: {:?}, adapter: {}, {} scene batches",
            adapter.get_info().backend,
            adapter.get_info().name,
            batches.len()
        );
        Ok(Self {
            instance,
            window,
            surface,
            device,
            queue,
            config,
            pipeline,
            effect_pipeline,
            hud_pipeline,
            camera_buffer,
            camera_bind_group,
            vertex_buffer,
            white,
            batches,
            launcher_parts: launcher_parts.to_vec(),
            depth_view,
            size,
        })
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        self.size = size;
        if size.width == 0 || size.height == 0 {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = create_depth(&self.device, size.width, size.height);
    }

    pub fn render(
        &mut self,
        camera: Camera,
        actors: &[PlayerState],
        orbs: &[[f32; 3]],
        local_id: Option<u32>,
        launcher_view: LauncherView,
    ) -> anyhow::Result<bool> {
        if self.size.width == 0 || self.size.height == 0 {
            return Ok(false);
        }
        let view = Mat4::look_to_rh(camera.position, camera.direction(), Vec3::Y);
        let projection = Mat4::perspective_rh(
            75_f32.to_radians(),
            self.size.width as f32 / self.size.height as f32,
            0.03,
            150.0,
        );
        let uniform = CameraUniform {
            view_projection: (projection * view).to_cols_array_2d(),
        };
        self.queue
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&uniform));

        let mut vertices = Vec::new();
        for actor in actors
            .iter()
            .filter(|actor| Some(actor.player_id) != local_id && actor.health > 0)
        {
            let feet = Vec3::from_array(actor.position);
            let color = if actor.player_id == BOT_ID {
                [0.78, 0.19, 0.08]
            } else {
                [0.12, 0.42, 0.87]
            };
            cube(
                &mut vertices,
                feet + Vec3::Y * 0.76,
                Vec3::new(0.65, 1.0, 0.50),
                color,
            );
            cube(
                &mut vertices,
                feet + Vec3::Y * 1.55,
                Vec3::new(0.46, 0.42, 0.44),
                [0.75; 3],
            );
        }
        for &orb in orbs {
            cube(
                &mut vertices,
                Vec3::from_array(orb),
                Vec3::splat(0.16),
                [0.12, 1.0, 0.62],
            );
        }
        let world_end = vertices.len() as u32;
        let muzzle = launcher::draw(&mut vertices, camera, launcher_view, &self.launcher_parts);
        let launcher_end = vertices.len() as u32;
        if let Some(muzzle) = muzzle {
            effects::draw(&mut vertices, launcher_view, muzzle);
        }
        let effects_end = vertices.len() as u32;
        hud::draw(&mut vertices, self.size, launcher_view);
        let hud_end = vertices.len() as u32;
        let bytes = bytemuck::cast_slice(&vertices);
        anyhow::ensure!(
            bytes.len() as u64 <= self.vertex_buffer.size(),
            "Too many dynamic vertices"
        );
        self.queue.write_buffer(&self.vertex_buffer, 0, bytes);

        use wgpu::CurrentSurfaceTexture::*;
        let (frame, suboptimal) = match self.surface.get_current_texture() {
            Success(frame) => (frame, false),
            Suboptimal(frame) => (frame, true),
            Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(false);
            }
            Lost => {
                self.surface = self.instance.create_surface(self.window.clone())?;
                self.surface.configure(&self.device, &self.config);
                return Ok(false);
            }
            Timeout | Occluded => return Ok(false),
            Validation => anyhow::bail!("Graphics surface validation failed"),
        };
        let target = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("3D arena render"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.04,
                            g: 0.075,
                            b: 0.13,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            for batch in &self.batches {
                pass.set_bind_group(1, &batch.material, &[]);
                pass.set_vertex_buffer(0, batch.vertices.slice(..));
                pass.draw(0..batch.count, 0..1);
            }
            pass.set_bind_group(1, &self.white, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.draw(0..world_end, 0..1);
        }
        let load_color = || wgpu::RenderPassColorAttachment {
            view: &target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            },
        };
        if world_end != launcher_end {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("First person launcher"),
                color_attachments: &[Some(load_color())],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.white, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.draw(world_end..launcher_end, 0..1);
        }
        if launcher_end != effects_end {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Muzzle flash and smoke"),
                color_attachments: &[Some(load_color())],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.effect_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.white, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.draw(launcher_end..effects_end, 0..1);
        }
        if effects_end != hud_end {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Launcher HUD"),
                color_attachments: &[Some(load_color())],
                ..Default::default()
            });
            pass.set_pipeline(&self.hud_pipeline);
            pass.set_bind_group(0, &self.camera_bind_group, &[]);
            pass.set_bind_group(1, &self.white, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.draw(effects_end..hud_end, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        self.window.pre_present_notify();
        self.queue.present(frame);
        if suboptimal {
            self.surface.configure(&self.device, &self.config);
        }
        Ok(true)
    }
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub position: Vec3,
    pub yaw: f32,
    pub pitch: f32,
}

impl Camera {
    fn direction(self) -> Vec3 {
        Vec3::new(
            self.yaw.cos() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.sin() * self.pitch.cos(),
        )
    }
}

fn batch(device: &wgpu::Device, vertices: &[Vertex], material: wgpu::BindGroup) -> Batch {
    Batch {
        vertices: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("authored scene geometry"),
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX,
        }),
        count: vertices.len() as u32,
        material,
    }
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
    bytes: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("scene base color"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        size,
    );
    texture.create_view(&Default::default())
}

fn material(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    wrap: [WrappingMode; 2],
) -> wgpu::BindGroup {
    fn address(mode: WrappingMode) -> wgpu::AddressMode {
        match mode {
            WrappingMode::Repeat => wgpu::AddressMode::Repeat,
            WrappingMode::MirroredRepeat => wgpu::AddressMode::MirrorRepeat,
            WrappingMode::ClampToEdge => wgpu::AddressMode::ClampToEdge,
        }
    }
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: address(wrap[0]),
        address_mode_v: address(wrap[1]),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("scene texture material"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(&sampler),
            },
        ],
    })
}

fn create_depth(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("fps-depth-buffer"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    texture.create_view(&Default::default())
}

fn cube(out: &mut Vec<Vertex>, center: Vec3, size: Vec3, color: [f32; 3]) {
    let half = size * 0.5;
    let p = [
        center + Vec3::new(-half.x, -half.y, -half.z),
        center + Vec3::new(half.x, -half.y, -half.z),
        center + Vec3::new(half.x, half.y, -half.z),
        center + Vec3::new(-half.x, half.y, -half.z),
        center + Vec3::new(-half.x, -half.y, half.z),
        center + Vec3::new(half.x, -half.y, half.z),
        center + Vec3::new(half.x, half.y, half.z),
        center + Vec3::new(-half.x, half.y, half.z),
    ];
    let faces = [
        ([0, 1, 2, 0, 2, 3], 0.82),
        ([5, 4, 7, 5, 7, 6], 0.58),
        ([4, 0, 3, 4, 3, 7], 0.70),
        ([1, 5, 6, 1, 6, 2], 0.92),
        ([3, 2, 6, 3, 6, 7], 1.0),
        ([4, 5, 1, 4, 1, 0], 0.48),
    ];
    for (indices, shade) in faces {
        let face_color = [color[0] * shade, color[1] * shade, color[2] * shade];
        for index in indices {
            out.push(vertex(p[index], face_color));
        }
    }
}

fn vertex(position: Vec3, color: [f32; 3]) -> Vertex {
    vertex_rgba(position, [color[0], color[1], color[2], 1.0])
}

fn vertex_rgba(position: Vec3, color: [f32; 4]) -> Vertex {
    Vertex {
        position: position.to_array(),
        color,
        uv: [0.0; 2],
    }
}
