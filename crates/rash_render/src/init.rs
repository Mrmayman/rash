use std::collections::HashMap;

use rash_core::{
    CostumeStore, RunState, ShaderState, SpriteData, SpriteId, SpriteLoadData, wrap_direction,
};
use wgpu::util::DeviceExt;

use crate::WindowSize;
use crate::texture::load::load_textures;

use super::texture::Texture;

use super::{Renderer, buffers::GlobalBuffer};

impl Renderer {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window_size: WindowSize,
        project_resolution: WindowSize,
        surface: &wgpu::Surface<'_>,
        adapter: &wgpu::Adapter,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        // These two map to the fields of `rash_vm::Runtime`
        sprite_load_info: &HashMap<SpriteId, SpriteLoadData>,
        costumes: &mut CostumeStore,
    ) -> Self {
        let WindowSize { width, height } = window_size;

        let config = create_surface_config(surface, adapter, width, height);

        Self::new_with_format(
            window_size,
            project_resolution,
            Some(config),
            false,
            device,
            queue,
            sprite_load_info,
            costumes,
        )
    }

    pub fn new_offscreen(
        size: WindowSize,
        project_resolution: WindowSize,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sprite_load_info: &HashMap<SpriteId, SpriteLoadData>,
        costumes: &mut CostumeStore,
    ) -> Self {
        Self::new_with_format(
            size,
            project_resolution,
            None,
            true,
            device,
            queue,
            sprite_load_info,
            costumes,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn new_with_format(
        window_size: WindowSize,
        project_resolution: WindowSize,
        config: Option<wgpu::SurfaceConfiguration>,
        encode_srgb_for_texture: bool,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sprite_load_info: &HashMap<SpriteId, SpriteLoadData>,
        costumes: &mut CostumeStore,
    ) -> Self {
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Render Bind Group Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<GlobalBuffer>() as wgpu::BufferAddress,
                        ),
                    },
                    count: None,
                },
            ],
        });

        let costume_layout = Texture::get_bind_group_layout(device);

        let render_pipeline = create_render_pipeline(
            device,
            config
                .as_ref()
                .map(|n| n.format)
                .unwrap_or(wgpu::TextureFormat::Rgba8Unorm),
            encode_srgb_for_texture,
            &bind_group_layout,
            &costume_layout,
        );

        let sprites_state = vec![ShaderState::default(); sprite_load_info.len()];

        let sprites_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sprite State Buffer"),
            contents: bytemuck::cast_slice(&sprites_state),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let global_state = GlobalBuffer {
            global_resolution: project_resolution.global_resolution(window_size),
        };
        let global_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Global Buffer"),
            contents: bytemuck::bytes_of(&global_state),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Render Bind Group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: sprites_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: global_buffer.as_entire_binding(),
                },
            ],
        });

        let textures = load_textures(device, queue, costumes, &costume_layout);

        let mut sprite_load_info: Vec<_> = sprite_load_info.iter().collect();
        sprite_load_info.sort_by_key(|(id, _)| id.0);
        assert!(
            sprite_load_info
                .iter()
                .enumerate()
                .all(|(index, (id, _))| id.0 as usize == index),
            "Sprite IDs must be contiguous and map directly to their Vec indices"
        );

        let sprites: Vec<SpriteData> = sprite_load_info
            .iter()
            .map(|(_, sprite_info)| {
                let costume = textures.get(sprite_info.costume.0 as usize).unwrap();
                let graphics = graphics(sprite_info, costume);
                SpriteData { graphics }
            })
            .collect();

        Self {
            render_pipeline,
            config,
            window_size,
            project_resolution,
            bind_group,
            sprites_buffer,
            global_state,
            global_buffer,
            textures,
            state: RunState::with_sprites(sprites),
        }
    }
}

fn create_surface_config(
    surface: &wgpu::Surface<'_>,
    adapter: &wgpu::Adapter,
    width: u32,
    height: u32,
) -> wgpu::SurfaceConfiguration {
    let surface_caps = surface.get_capabilities(adapter);
    // Shader code here assumes an sRGB surface texture. Using a different
    // one will result in all the colors coming out darker. If you want to support non
    // sRGB surfaces, you'll need to account for that when drawing to the frame.
    let surface_format = surface_caps
        .formats
        .iter()
        .find(|f| f.is_srgb())
        .copied()
        .unwrap_or(surface_caps.formats[0]);

    wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: surface_format,
        width,
        height,
        present_mode: if surface_caps
            .present_modes
            .contains(&wgpu::PresentMode::Fifo)
        {
            wgpu::PresentMode::Fifo
        } else {
            surface_caps.present_modes[0]
        },
        alpha_mode: surface_caps.alpha_modes[0],
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
        color_space: wgpu::SurfaceColorSpace::Auto,
    }
}

fn create_render_pipeline(
    device: &wgpu::Device,
    output_format: wgpu::TextureFormat,
    encode_srgb_for_texture: bool,
    bind_group_layout: &wgpu::BindGroupLayout,
    costume_layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = include_str!("shader.wgsl").replace(
            "    return color; // replace_with(gamma)",
            if encode_srgb_for_texture {
                "    let encoded = select(1.055 * pow(color.rgb, vec3<f32>(1.0 / 2.4)) - vec3<f32>(0.055), color.rgb * 12.92, color.rgb <= vec3<f32>(0.0031308));\n    return vec4<f32>(encoded, color.a);"
            } else {
                "    return color;"
            },
        );

    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("Shader"),
        source: wgpu::ShaderSource::Wgsl(shader.into()),
    });

    let render_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("Render Pipeline Layout"),
        bind_group_layouts: &[Some(bind_group_layout), Some(costume_layout)],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Render Pipeline"),
        layout: Some(&render_pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: output_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: None,
            // Setting this to anything other than Fill requires Features::NON_FILL_POLYGON_MODE
            polygon_mode: wgpu::PolygonMode::Fill,
            // Requires Features::DEPTH_CLIP_CONTROL
            unclipped_depth: false,
            // Requires Features::CONSERVATIVE_RASTERIZATION
            conservative: false,
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn graphics(sprite_info: &SpriteLoadData, costume_info: &Texture) -> ShaderState {
    ShaderState {
        x: sprite_info.x as f32,
        y: sprite_info.y as f32,
        texture_width: costume_info.width as f32,
        texture_height: costume_info.height as f32,
        size: sprite_info.size as f32,
        current_costume: sprite_info.costume,
        center_x: costume_info.rotation_center_x as f32,
        center_y: costume_info.rotation_center_y as f32,
        shown: i32::from(sprite_info.shown),
        direction: if sprite_info.direction.is_finite() {
            wrap_direction(sprite_info.direction as f32)
        } else {
            90.0
        },
        rotation_style: sprite_info.rotation_style as i32,
        padding: [0; _],
    }
}
