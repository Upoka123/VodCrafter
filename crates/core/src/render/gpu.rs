use crate::error::{Error, Result};
use std::collections::HashMap;

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const UNIFORM_STRIDE: u64 = 256;

/// Mirrors `struct U` in `prelude.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub res: [f32; 2],
    pub time: f32,
    pub progress: f32,
    pub pass_i: f32,
    pub duration: f32,
    pub seed: f32,
    pub opacity: f32,
    pub m0: [f32; 4],
    pub m1: [f32; 4],
    pub crop: [f32; 4],
    pub layer: [f32; 4],
    pub p: [f32; 32],
}

impl Default for Uniforms {
    fn default() -> Self {
        let mut u: Uniforms = bytemuck::Zeroable::zeroed();
        u.opacity = 1.0;
        u
    }
}

pub struct Tex {
    pub tex: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub w: u32,
    pub h: u32,
}

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub name: String,
    layout: wgpu::BindGroupLayout,
    pipe_layout: wgpu::PipelineLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    capacity: u64,
    pending: Vec<u8>,
    pipelines: HashMap<String, wgpu::RenderPipeline>,
}

fn fail(e: impl std::fmt::Display) -> Error {
    Error::Render(e.to_string())
}

impl Gpu {
    pub fn new() -> Result<Gpu> {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
            let mut adapter = None;
            // Without a usable GPU the operating system's software adapter still renders correctly.
            for force_fallback_adapter in [false, true] {
                let o = wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, force_fallback_adapter, ..Default::default() };
                adapter = instance.request_adapter(&o).await.ok();
                if adapter.is_some() {
                    break;
                }
            }
            let adapter = adapter.ok_or_else(|| Error::Render("no graphics adapter is available".into()))?;
            let limits = wgpu::Limits { max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d, max_buffer_size: adapter.limits().max_buffer_size, ..Default::default() };
            let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor { label: Some("vodcrafter"), required_limits: limits, ..Default::default() }).await.map_err(fail)?;
            let texture = |binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                count: None,
            };
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: None },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
                    texture(2),
                    texture(3),
                ],
            });
            let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
            let capacity = 256;
            let uniforms = Self::uniform_buffer(&device, capacity);
            Ok(Gpu { name: adapter.get_info().name, device, queue, layout, pipe_layout, sampler, uniforms, capacity, pending: vec![], pipelines: HashMap::new() })
        })
    }

    fn uniform_buffer(device: &wgpu::Device, capacity: u64) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor { label: None, size: capacity * UNIFORM_STRIDE, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
    }

    pub fn texture(&self, w: u32, h: u32, format: wgpu::TextureFormat, target: bool) -> Tex {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | if target { wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC } else { wgpu::TextureUsages::empty() };
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&Default::default());
        Tex { tex, view, w, h }
    }

    pub fn upload(&self, t: &Tex, data: &[u8], bytes_per_pixel: u32) {
        self.queue.write_texture(
            t.tex.as_image_copy(),
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(t.w * bytes_per_pixel), rows_per_image: Some(t.h) },
            wgpu::Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 },
        );
    }

    /// Compiles a pipeline once per key.
    pub fn prepare(&mut self, key: &str, wgsl: &str, format: wgpu::TextureFormat, over: bool) -> Result<()> {
        if self.pipelines.contains_key(key) {
            return Ok(());
        }
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(key), source: wgpu::ShaderSource::Wgsl(wgsl.into()) });
        let p = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(key),
            layout: Some(&self.pipe_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: over.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        if let Some(e) = pollster::block_on(scope.pop()) {
            return Err(Error::Render(format!("shader {key}: {e}")));
        }
        self.pipelines.insert(key.into(), p);
        Ok(())
    }

    /// Records a full-screen pass. `clear` of `None` keeps the target's content.
    #[allow(clippy::too_many_arguments)]
    pub fn pass(&mut self, enc: &mut wgpu::CommandEncoder, key: &str, u: &Uniforms, t0: &wgpu::TextureView, t1: &wgpu::TextureView, target: &wgpu::TextureView, clear: Option<wgpu::Color>) {
        let offset = self.pending.len() as u32;
        self.pending.extend_from_slice(bytemuck::bytes_of(u));
        self.pending.resize(offset as usize + UNIFORM_STRIDE as usize, 0);
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.uniforms, offset: 0, size: std::num::NonZeroU64::new(std::mem::size_of::<Uniforms>() as u64) }),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(t0) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(t1) },
            ],
        });
        let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        p.set_pipeline(&self.pipelines[key]);
        p.set_bind_group(0, &bind, &[offset]);
        p.draw(0..3, 0..1);
    }

    /// Makes room for `passes` more passes. Must be called before recording a frame.
    pub fn begin(&mut self, passes: u64) {
        self.pending.clear();
        if passes > self.capacity {
            self.capacity = passes.next_power_of_two();
            self.uniforms = Self::uniform_buffer(&self.device, self.capacity);
        }
    }

    pub fn submit(&mut self, enc: wgpu::CommandEncoder) {
        self.queue.write_buffer(&self.uniforms, 0, &self.pending);
        self.queue.submit([enc.finish()]);
    }

    pub fn wait(&self) -> Result<()> {
        self.device.poll(wgpu::PollType::wait_indefinitely()).map(|_| ()).map_err(fail)
    }
}

/// Texture-to-memory transfer that removes the GPU's row padding.
pub struct Readback {
    buf: wgpu::Buffer,
    planes: Vec<(u64, u32, u32)>,
    ready: std::sync::mpsc::Receiver<bool>,
    tx: std::sync::mpsc::SyncSender<bool>,
}

const ALIGN: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;

impl Readback {
    /// `planes`: (row bytes, rows) of each texture to read.
    pub fn new(gpu: &Gpu, planes: &[(u32, u32)]) -> Readback {
        let mut at = 0u64;
        let planes: Vec<_> = planes
            .iter()
            .map(|(row, rows)| {
                let p = (at, *row, *rows);
                at += row.next_multiple_of(ALIGN) as u64 * *rows as u64;
                p
            })
            .collect();
        let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: at, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
        let (tx, ready) = std::sync::mpsc::sync_channel(1);
        Readback { buf, planes, ready, tx }
    }

    pub fn copy(&self, enc: &mut wgpu::CommandEncoder, plane: usize, t: &Tex) {
        let (offset, row, rows) = self.planes[plane];
        enc.copy_texture_to_buffer(
            t.tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &self.buf, layout: wgpu::TexelCopyBufferLayout { offset, bytes_per_row: Some(row.next_multiple_of(ALIGN)), rows_per_image: Some(rows) } },
            wgpu::Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 },
        );
    }

    pub fn map(&self) {
        let tx = self.tx.clone();
        self.buf.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r.is_ok());
        });
    }

    pub fn read(&self, gpu: &Gpu, out: &mut Vec<u8>) -> Result<()> {
        gpu.wait()?;
        if !self.ready.recv().unwrap_or(false) {
            return Err(Error::Render("could not read the frame back from the GPU".into()));
        }
        out.clear();
        {
            let data = self.buf.get_mapped_range(..).map_err(|e| Error::Render(format!("{e:?}")))?;
            for (offset, row, rows) in &self.planes {
                let stride = row.next_multiple_of(ALIGN) as usize;
                for y in 0..*rows as usize {
                    let a = *offset as usize + y * stride;
                    out.extend_from_slice(&data[a..a + *row as usize]);
                }
            }
        }
        self.buf.unmap();
        Ok(())
    }
}
