//! Composite inline terminal images after the text cache has been copied.
//! Moving or deleting an image never invalidates cached text pixels.
use crate::{CellSize, Rect};
use alacritty_terminal::term::graphics::{Placement, Raster};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};
use wgpu::{util::DeviceExt, *};

struct CachedImage {
    image: Weak<Raster>,
    texture: Texture,
    group: BindGroup,
}

struct Visible {
    image: Arc<Raster>,
    source: [u32; 4],
    rect: [f32; 4],
}

impl Visible {
    // Placed quads normally cover a viewport. For clipped images keep the
    // original vertex transform so filtering at the edges stays identical.
    fn viewport(&self, bounds: Rect) -> Option<[f32; 4]> {
        let [x, y, w, h] = self.rect;
        (x >= 0.
            && y >= 0.
            && w > 0.
            && h > 0.
            && x + w <= bounds.width as f32
            && y + h <= bounds.height as f32)
            .then_some([bounds.x as f32 + x, bounds.y as f32 + y, w, h])
    }
}

pub(crate) struct Images {
    queue: Queue,
    pipeline: Option<(RenderPipeline, Sampler)>,
    textures: HashMap<usize, CachedImage>,
    rects: Vec<[f32; 8]>,
    vertices: Option<Buffer>,
    visible: Vec<Visible>,
}

impl Images {
    pub fn new(queue: &Queue) -> Self {
        Self {
            queue: queue.clone(),
            pipeline: None,
            textures: Default::default(),
            rects: Vec::new(),
            vertices: None,
            visible: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.visible.clear();
        self.textures.clear();
        self.vertices = None;
        self.rects.clear();
    }

    pub fn capture(&mut self, placements: &[Placement], scroll: i32, height: i32, cell: CellSize) {
        self.visible.clear();
        for p in placements {
            let ([dx, dy], [w, h]) = p.dimensions([cell.width(), cell.height()]);
            let y = p.line as f32 * cell.height() as f32
                + if p.fixed { 0. } else { scroll as f32 }
                + dy;
            if y < height as f32 && y + h > 0. {
                self.visible.push(Visible {
                    image: p.image.clone(),
                    source: p.source,
                    rect: [p.column as f32 * cell.width() as f32 + dx, y, w, h],
                });
            }
        }
    }

    // Only a complete, pixel-aligned image can be copied from a prior frame.
    pub fn frame(&self, bounds: Rect) -> Option<Option<crate::screen::patch::Sprite>> {
        let p = match &self.visible[..] {
            [] => return Some(None),
            [p] => p,
            _ => return None,
        };
        p.viewport(bounds)?;
        let [x, y, w, h] = p.rect;
        if p.rect.iter().any(|n| n.fract() != 0.) {
            return None;
        }
        Some(Some(crate::screen::patch::Sprite {
            image: Arc::downgrade(&p.image),
            rect: Rect {
                x: x as u32,
                y: y as u32,
                width: w as u32,
                height: h as u32,
            },
            source: p.source,
        }))
    }

    pub fn draw(
        &mut self,
        device: &Device,
        encoder: &mut CommandEncoder,
        target: &Texture,
        bounds: Rect,
    ) {
        // The previous frame has been submitted. A replacement of the same
        // size can reuse its texture and bindings in queue order. Never evict
        // a live image, including one that is currently off screen.
        let mut spare = None;
        self.textures.retain(|_, cached| {
            if cached.image.strong_count() != 0 {
                return true;
            }
            if spare.is_none() {
                spare = Some((cached.texture.clone(), cached.group.clone()));
            }
            false
        });
        if self.visible.is_empty() || bounds.width == 0 || bounds.height == 0 {
            return;
        }
        let (pipeline, sampler) = self.pipeline.get_or_insert_with(|| {
            let sampler = device.create_sampler(&SamplerDescriptor {
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            });
            (pipeline(device, target.format()), sampler)
        });
        let width = target.width() as f32;
        let height = target.height() as f32;
        let mut changed = self.rects.len() != self.visible.len();
        self.rects.resize(self.visible.len(), [0.; 8]);
        for (p, rect) in self.visible.iter().zip(&mut self.rects) {
            let key = Arc::as_ptr(&p.image) as usize;
            self.textures.entry(key).or_insert_with(|| {
                let image = &p.image;
                if let Some((texture, group)) = spare.take_if(|(texture, _)| {
                    texture.width() == image.width && texture.height() == image.height
                }) {
                    self.queue.write_texture(
                        texture.as_image_copy(),
                        &image.rgba,
                        TexelCopyBufferLayout {
                            bytes_per_row: Some(image.width * 4),
                            ..Default::default()
                        },
                        texture.size(),
                    );
                    return CachedImage {
                        image: Arc::downgrade(image),
                        texture,
                        group,
                    };
                }
                let texture = device.create_texture_with_data(
                    &self.queue,
                    &TextureDescriptor {
                        label: Some("terminal image"),
                        size: Extent3d {
                            width: image.width,
                            height: image.height,
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: TextureDimension::D2,
                        format: if target.format().is_srgb() {
                            TextureFormat::Rgba8UnormSrgb
                        } else {
                            TextureFormat::Rgba8Unorm
                        },
                        usage: TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    },
                    Default::default(),
                    &image.rgba,
                );
                let view = texture.create_view(&Default::default());
                let group = device.create_bind_group(&BindGroupDescriptor {
                    label: None,
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(&view),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::Sampler(sampler),
                        },
                    ],
                });
                CachedImage {
                    image: Arc::downgrade(image),
                    texture,
                    group,
                }
            });
            let [u, v, w, h] = p.source.map(|n| n as f32);
            // Translating or resizing an unclipped placement only changes
            // the viewport. Its instance data can stay resident indefinitely.
            let next = if p.viewport(bounds).is_some() {
                [-1., 1., 2., -2., u, v, w, h]
            } else {
                let [x, y, dw, dh] = p.rect;
                [
                    2. * (bounds.x as f32 + x) / width - 1.,
                    1. - 2. * (bounds.y as f32 + y) / height,
                    2. * dw / width,
                    -2. * dh / height,
                    u,
                    v,
                    w,
                    h,
                ]
            };
            changed |= *rect != next;
            *rect = next;
        }
        if changed {
            self.vertices = Some(device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some("image placements"),
                contents: bytemuck::cast_slice(&self.rects),
                usage: BufferUsages::VERTEX,
            }));
        }
        let vertices = self.vertices.as_ref().unwrap();
        let view = target.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_scissor_rect(bounds.x, bounds.y, bounds.width, bounds.height);
        pass.set_vertex_buffer(0, vertices.slice(..));
        for (i, p) in self.visible.iter().enumerate() {
            let key = Arc::as_ptr(&p.image) as usize;
            let [x, y, w, h] = p.viewport(bounds).unwrap_or([0., 0., width, height]);
            pass.set_viewport(x, y, w, h, 0., 1.);
            pass.set_bind_group(0, &self.textures[&key].group, &[]);
            pass.draw(0..4, i as u32..i as u32 + 1);
        }
    }
}

fn pipeline(device: &Device, format: TextureFormat) -> RenderPipeline {
    let module = device.create_shader_module(include_wgsl!("images.wgsl"));
    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("terminal images"),
        layout: None,
        vertex: VertexState {
            module: &module,
            entry_point: None,
            compilation_options: Default::default(),
            buffers: &[VertexBufferLayout {
                array_stride: 32,
                step_mode: VertexStepMode::Instance,
                attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x4],
            }],
        },
        fragment: Some(FragmentState {
            module: &module,
            entry_point: None,
            compilation_options: Default::default(),
            targets: &[Some(ColorTargetState {
                format,
                blend: Some(BlendState::ALPHA_BLENDING),
                write_mask: ColorWrites::ALL,
            })],
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    })
}
