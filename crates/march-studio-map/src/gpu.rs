//! The wgpu side: one render pipeline shared by every map view, the
//! province raster and game-look textures per loaded map, and per view a
//! uniform buffer and the two lookup textures. Everything lives in egui's
//! `callback_resources`; [`MapPaint`] is the paint callback.

use crate::look::{Image8, LookImages};
use crate::scene::Tables;
use egui_wgpu::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use march_map::Map;
use std::collections::HashMap;
use std::sync::Arc;

/// Uniforms of `map.wgsl` (see the struct there for the meaning of each
/// field).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub center_zoom: [f32; 4],
    pub view_map: [f32; 4],
    pub params: [u32; 4],
    pub look: [f32; 4],
    pub bg: [f32; 4],
    pub sea: [f32; 4],
    pub land: [f32; 4],
    pub border_province: [f32; 4],
    pub border_state: [f32; 4],
    pub border_group: [f32; 4],
    pub border_country: [f32; 4],
    pub border_coast: [f32; 4],
    pub selection: [f32; 4],
    pub widths: [f32; 4],
    pub shading: [f32; 4],
    pub extra: [f32; 4],
    /// Smoothing zoom (see `map.wgsl`).
    pub smoothing: [f32; 4],
}

pub const FLAG_WRAPS: u32 = 1;
pub const FLAG_LOOK: u32 = 2;
pub const FLAG_HAS_RIVERS: u32 = 4;
/// A filter-preview highlight is shown: matches are tinted and outlined,
/// other land is dimmed. Its colour is in `Uniforms::extra[1..4]`.
pub const FLAG_HIGHLIGHT_ON: u32 = 8;

/// Set once [`init`] ran in this process.
static READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Renderers [`init`] set up, so a dropped view can free its GPU
/// resources in each.
static RENDERERS: std::sync::Mutex<Vec<std::sync::Weak<egui::mutex::RwLock<egui_wgpu::Renderer>>>> =
    std::sync::Mutex::new(Vec::new());

/// Frees what view `view_id` holds on the GPU (its uniform buffer and
/// lookup textures, and the province raster and look textures once no view
/// shows them) in every renderer set up with [`init`]. Called when a
/// [`crate::MapView`] is dropped; never from inside a paint callback.
pub fn release_view(view_id: u64) {
    let mut renderers = RENDERERS.lock().unwrap_or_else(|e| e.into_inner());
    renderers.retain(|r| r.strong_count() > 0);
    for r in renderers.iter().filter_map(|r| r.upgrade()) {
        let mut r = r.write();
        if let Some(gpu) = r.callback_resources.get_mut::<GpuMaps>() {
            gpu.release(view_id);
        }
    }
}

/// How many views have GPU resources in `render_state` (and how many maps
/// and looks are uploaded), for tests.
pub fn resident(render_state: &RenderState) -> (usize, usize, usize) {
    render_state
        .renderer
        .read()
        .callback_resources
        .get::<GpuMaps>()
        .map_or((0, 0, 0), |g| (g.views.len(), g.maps.len(), g.looks.len()))
}

/// Whether [`init`] ran in this process (views show a notice otherwise).
pub fn renderer_ready() -> bool {
    READY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether [`init`] ran for this render state.
pub fn is_initialised(render_state: &RenderState) -> bool {
    render_state
        .renderer
        .read()
        .callback_resources
        .get::<GpuMaps>()
        .is_some()
}

/// Sets up the map renderer for an egui wgpu render state; call once when
/// the app starts (`cc.wgpu_render_state`). Assumes egui renders without
/// multisampling or a depth buffer (eframe's defaults); see [`init_with`].
pub fn init(render_state: &RenderState) {
    init_with(render_state, 1, None);
}

/// [`init`] for a renderer with `msaa_samples` and a depth buffer.
pub fn init_with(
    render_state: &RenderState,
    msaa_samples: u32,
    depth_format: Option<wgpu::TextureFormat>,
) {
    if is_initialised(render_state) {
        READY.store(true, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    let maps = GpuMaps::new(
        &render_state.device,
        render_state.target_format,
        msaa_samples.max(1),
        depth_format,
    );
    render_state
        .renderer
        .write()
        .callback_resources
        .insert(maps);
    RENDERERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(Arc::downgrade(&render_state.renderer));
    READY.store(true, std::sync::atomic::Ordering::Relaxed);
}

struct MapGpu {
    map: Arc<Map>,
    raster: wgpu::TextureView,
}

struct LookGpu {
    images: Arc<LookImages>,
    colormap: wgpu::TextureView,
    water: wgpu::TextureView,
    heightmap: wgpu::TextureView,
    rivers: wgpu::TextureView,
}

struct ViewGpu {
    uniforms: wgpu::Buffer,
    tables_dims: (u32, u32),
    tables_version: u64,
    colors: wgpu::Texture,
    info: wgpu::Texture,
    /// What the bind group was made for: map, look (pointers).
    bound: (usize, usize),
    bind_group: wgpu::BindGroup,
}

pub struct GpuMaps {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    maps: Vec<MapGpu>,
    looks: Vec<LookGpu>,
    /// 1×1 stand-ins when a map has no look images.
    blank_rgba: wgpu::TextureView,
    blank_gray: wgpu::TextureView,
    views: HashMap<u64, ViewGpu>,
}

fn tex_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn texture(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn write(
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    bytes: &[u8],
    width: u32,
    height: u32,
    bpp: u32,
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * bpp),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

fn upload_image(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    img: &Image8,
) -> wgpu::TextureView {
    let format = if img.channels == 4 {
        wgpu::TextureFormat::Rgba8Unorm
    } else {
        wgpu::TextureFormat::R8Unorm
    };
    let tex = texture(device, label, img.width, img.height, format);
    write(queue, &tex, &img.data, img.width, img.height, img.channels);
    tex.create_view(&Default::default())
}

impl GpuMaps {
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        msaa: u32,
        depth_format: Option<wgpu::TextureFormat>,
    ) -> GpuMaps {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("march map shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("map.wgsl").into()),
        });
        use wgpu::TextureSampleType as T;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("march map bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1, T::Uint),
                tex_entry(2, T::Float { filterable: false }),
                tex_entry(3, T::Uint),
                tex_entry(4, T::Float { filterable: true }),
                tex_entry(5, T::Float { filterable: true }),
                tex_entry(6, T::Float { filterable: true }),
                tex_entry(7, T::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("march map pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("march map pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: depth_format.map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: msaa,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("march map sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let blank =
            |label, format| texture(device, label, 1, 1, format).create_view(&Default::default());
        GpuMaps {
            pipeline,
            layout,
            sampler,
            maps: Vec::new(),
            looks: Vec::new(),
            blank_rgba: blank("march map blank rgba", wgpu::TextureFormat::Rgba8Unorm),
            blank_gray: blank("march map blank gray", wgpu::TextureFormat::R8Unorm),
            views: HashMap::new(),
        }
    }

    fn ensure_map(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, map: &Arc<Map>) -> usize {
        if let Some(i) = self.maps.iter().position(|m| Arc::ptr_eq(&m.map, map)) {
            return i;
        }
        let r = map.raster();
        let tex = texture(
            device,
            "march map provinces",
            r.width,
            r.height,
            wgpu::TextureFormat::R32Uint,
        );
        write(
            queue,
            &tex,
            bytemuck::cast_slice(&r.ids),
            r.width,
            r.height,
            4,
        );
        self.maps.push(MapGpu {
            map: map.clone(),
            raster: tex.create_view(&Default::default()),
        });
        self.maps.len() - 1
    }

    fn ensure_look(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        look: &Arc<LookImages>,
    ) -> usize {
        if let Some(i) = self.looks.iter().position(|l| Arc::ptr_eq(&l.images, look)) {
            return i;
        }
        let rivers = match &look.rivers {
            Some(img) => upload_image(device, queue, "march map rivers", img),
            None => self.blank_gray.clone(),
        };
        self.looks.push(LookGpu {
            images: look.clone(),
            colormap: upload_image(device, queue, "march map colormap", &look.colormap),
            water: upload_image(device, queue, "march map water", &look.water),
            heightmap: upload_image(device, queue, "march map heightmap", &look.heightmap),
            rivers,
        });
        self.looks.len() - 1
    }

    fn bind_group(
        &self,
        device: &wgpu::Device,
        uniforms: &wgpu::Buffer,
        map: usize,
        look: Option<usize>,
        colors: &wgpu::Texture,
        info: &wgpu::Texture,
    ) -> wgpu::BindGroup {
        let colors = colors.create_view(&Default::default());
        let info = info.create_view(&Default::default());
        let look = look.map(|i| &self.looks[i]);
        let (cm, wm, hm, rv) = match look {
            Some(l) => (&l.colormap, &l.water, &l.heightmap, &l.rivers),
            None => (
                &self.blank_rgba,
                &self.blank_rgba,
                &self.blank_gray,
                &self.blank_gray,
            ),
        };
        let tv = wgpu::BindingResource::TextureView;
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("march map bind group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniforms.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: tv(&self.maps[map].raster),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: tv(&colors),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: tv(&info),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: tv(cm),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: tv(wm),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: tv(hm),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: tv(rv),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Forgets view `id` and whatever only it showed.
    fn release(&mut self, id: u64) {
        if self.views.remove(&id).is_some() {
            self.collect();
        }
    }

    /// Drops maps and looks no view shows any more.
    fn collect(&mut self) {
        let used_maps: Vec<usize> = self.views.values().map(|v| v.bound.0).collect();
        let used_looks: Vec<usize> = self.views.values().map(|v| v.bound.1).collect();
        self.maps
            .retain(|m| used_maps.contains(&(Arc::as_ptr(&m.map) as usize)));
        self.looks
            .retain(|l| used_looks.contains(&(Arc::as_ptr(&l.images) as usize)));
    }
}

/// The paint callback of one map view.
pub struct MapPaint {
    /// Identifies the view (its lookup textures and uniforms).
    pub view_id: u64,
    pub map: Arc<Map>,
    pub tables: Arc<Tables>,
    /// Bumped whenever `tables` changes.
    pub tables_version: u64,
    pub look: Option<Arc<LookImages>>,
    pub uniforms: Uniforms,
}

impl CallbackTrait for MapPaint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<GpuMaps>() else {
            return Vec::new();
        };
        let map_i = gpu.ensure_map(device, queue, &self.map);
        let look_i = self
            .look
            .as_ref()
            .map(|l| gpu.ensure_look(device, queue, l));
        let bound = (
            Arc::as_ptr(&self.map) as usize,
            self.look.as_ref().map_or(0, |l| Arc::as_ptr(l) as usize),
        );
        let dims = (self.tables.width, self.tables.rows);
        let fresh = match gpu.views.get(&self.view_id) {
            Some(v) => v.tables_dims != dims,
            None => true,
        };
        if fresh {
            let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("march map uniforms"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let colors = texture(
                device,
                "march map colours",
                dims.0,
                dims.1,
                wgpu::TextureFormat::Rgba8Unorm,
            );
            let info = texture(
                device,
                "march map info",
                dims.0,
                dims.1,
                wgpu::TextureFormat::Rgba32Uint,
            );
            let bind_group = gpu.bind_group(device, &uniforms, map_i, look_i, &colors, &info);
            gpu.views.insert(
                self.view_id,
                ViewGpu {
                    uniforms,
                    tables_dims: dims,
                    tables_version: u64::MAX,
                    colors,
                    info,
                    bound,
                    bind_group,
                },
            );
        } else if gpu.views[&self.view_id].bound != bound {
            let v = &gpu.views[&self.view_id];
            let bind_group = gpu.bind_group(device, &v.uniforms, map_i, look_i, &v.colors, &v.info);
            let v = gpu.views.get_mut(&self.view_id).expect("view");
            v.bind_group = bind_group;
            v.bound = bound;
        }
        let v = gpu.views.get_mut(&self.view_id).expect("view");
        if v.tables_version != self.tables_version {
            let t = &self.tables;
            write(
                queue,
                &v.colors,
                bytemuck::cast_slice(&t.colors),
                t.width,
                t.rows,
                4,
            );
            write(
                queue,
                &v.info,
                bytemuck::cast_slice(&t.info),
                t.width,
                t.rows,
                16,
            );
            v.tables_version = self.tables_version;
        }
        queue.write_buffer(&v.uniforms, 0, bytemuck::bytes_of(&self.uniforms));
        if fresh || gpu.maps.len() > 1 || gpu.looks.len() > 1 {
            gpu.collect();
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(gpu) = resources.get::<GpuMaps>() else {
            return;
        };
        let Some(v) = gpu.views.get(&self.view_id) else {
            return;
        };
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, &v.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}
