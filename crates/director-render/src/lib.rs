pub mod context;
pub mod diorama3d;
pub mod mesh;
pub mod overlay2d;

pub use context::HeadlessGpu;

use anyhow::Result;
use director_layout::ResolvedShot;
use diorama3d::{DioramaPipelines, ShotGpuCache, encode_diorama_passes};
use overlay2d::Overlay2dPipeline;
use std::path::Path;

pub struct FrameTargets {
    pub width: u32,
    pub height: u32,
    pub shadow_tex: wgpu::Texture,
    pub shadow_view: wgpu::TextureView,
    pub hdr_color_tex: wgpu::Texture,
    pub hdr_color_view: wgpu::TextureView,
    pub beauty_underlay_tex: wgpu::Texture,
    pub beauty_underlay_view: wgpu::TextureView,
    pub overlay_2d_tex: wgpu::Texture,
    pub overlay_2d_view: wgpu::TextureView,
    pub final_rgba_tex: wgpu::Texture,
    pub final_rgba_view: wgpu::TextureView,
    pub id_3d_tex: wgpu::Texture,
    pub id_3d_view: wgpu::TextureView,
    pub id_2d_tex: wgpu::Texture,
    pub id_2d_view: wgpu::TextureView,
    pub depth_3d_tex: wgpu::Texture,
    pub depth_3d_view: wgpu::TextureView,
    post_bg: wgpu::BindGroup,
    composite_bg: wgpu::BindGroup,
}

impl FrameTargets {
    pub fn new(
        device: &wgpu::Device,
        diorama: &DioramaPipelines,
        overlay: &Overlay2dPipeline,
        width: u32,
        height: u32,
    ) -> Self {
        let shadow_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Shadow Map"),
            size: wgpu::Extent3d {
                width: 2048,
                height: 2048,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shadow_view = shadow_tex.create_view(&Default::default());

        let hdr_color_tex = make_tex(
            device,
            "HDR Color",
            width,
            height,
            wgpu::TextureFormat::Rgba16Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let hdr_color_view = hdr_color_tex.create_view(&Default::default());

        let beauty_underlay_tex = make_tex(
            device,
            "Beauty Underlay",
            width,
            height,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let beauty_underlay_view = beauty_underlay_tex.create_view(&Default::default());

        let overlay_2d_tex = make_tex(
            device,
            "Overlay 2D Vello",
            width,
            height,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let overlay_2d_view = overlay_2d_tex.create_view(&Default::default());

        let final_rgba_tex = make_tex(
            device,
            "Final RGBA",
            width,
            height,
            wgpu::TextureFormat::Rgba8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let final_rgba_view = final_rgba_tex.create_view(&Default::default());

        let id_3d_tex = make_tex(
            device,
            "3D Object ID",
            width,
            height,
            wgpu::TextureFormat::R32Uint,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let id_3d_view = id_3d_tex.create_view(&Default::default());

        let id_2d_tex = make_tex(
            device,
            "2D Overlay ID",
            width,
            height,
            wgpu::TextureFormat::R32Uint,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let id_2d_view = id_2d_tex.create_view(&Default::default());

        let depth_3d_tex = make_tex(
            device,
            "3D Depth",
            width,
            height,
            wgpu::TextureFormat::Depth32Float,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        );
        let depth_3d_view = depth_3d_tex.create_view(&Default::default());

        // Use DioramaPipelines helper layout via post_bgl? Let's construct via dedicated method on DioramaPipelines.
        let post_bg = diorama.create_post_bind_group(device, &hdr_color_view);
        let composite_bg =
            overlay.create_composite_bind_group(device, &beauty_underlay_view, &overlay_2d_view);

        Self {
            width,
            height,
            shadow_tex,
            shadow_view,
            hdr_color_tex,
            hdr_color_view,
            beauty_underlay_tex,
            beauty_underlay_view,
            overlay_2d_tex,
            overlay_2d_view,
            final_rgba_tex,
            final_rgba_view,
            id_3d_tex,
            id_3d_view,
            id_2d_tex,
            id_2d_view,
            depth_3d_tex,
            depth_3d_view,
            post_bg,
            composite_bg,
        }
    }
}

fn make_tex(
    device: &wgpu::Device,
    label: &str,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

pub struct DirectorRenderer {
    pub gpu: HeadlessGpu,
    diorama: DioramaPipelines,
    overlay: Overlay2dPipeline,
    pub targets: FrameTargets,
}

impl DirectorRenderer {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        let gpu = HeadlessGpu::new()?;
        let diorama = DioramaPipelines::new(&gpu.device);
        let overlay = Overlay2dPipeline::new(&gpu.device)?;
        let targets = FrameTargets::new(&gpu.device, &diorama, &overlay, width, height);
        Ok(Self {
            gpu,
            diorama,
            overlay,
            targets,
        })
    }

    pub fn prepare_shot(&self, shot: &ResolvedShot) -> ShotGpuCache {
        ShotGpuCache::build(
            &self.gpu.device,
            &self.diorama,
            shot,
            &self.targets.shadow_view,
        )
    }

    pub fn render_frame(
        &mut self,
        shot: &ResolvedShot,
        cache: &ShotGpuCache,
        time_ms: u64,
    ) -> Result<()> {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Frame Encoder"),
            });

        encode_diorama_passes(
            &self.gpu.queue,
            &mut encoder,
            &self.diorama,
            cache,
            &self.targets.post_bg,
            &self.targets.shadow_view,
            &self.targets.hdr_color_view,
            &self.targets.id_3d_view,
            &self.targets.depth_3d_view,
            &self.targets.beauty_underlay_view,
            shot,
            self.targets.width,
            self.targets.height,
            time_ms,
        )?;
        self.gpu.queue.submit(Some(encoder.finish()));

        self.overlay.render_2d_and_composite(
            &self.gpu.device,
            &self.gpu.queue,
            &self.targets.overlay_2d_view,
            &self.targets.id_2d_view,
            &self.targets.final_rgba_view,
            &self.targets.composite_bg,
            shot,
            self.targets.width,
            self.targets.height,
            time_ms,
        )?;

        Ok(())
    }

    pub fn save_snapshot_png(&self, path: &Path) -> Result<()> {
        self.gpu.save_rgba8_png(
            &self.targets.final_rgba_tex,
            self.targets.width,
            self.targets.height,
            path,
        )
    }
}
