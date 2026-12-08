use anyhow::{Context, Result};
use std::path::Path;
use std::sync::mpsc;

/// Headless `winit`-free `wgpu` (`v30`) GPU context shared across 3D, Vello 2D, Critic, and Encode.
pub struct HeadlessGpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter_info: wgpu::AdapterInfo,
}

impl HeadlessGpu {
    pub fn new() -> Result<Self> {
        pollster::block_on(Self::new_async())
    }

    pub async fn new_async() -> Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::METAL | wgpu::Backends::VULKAN | wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .context("No compatible GPU adapter found (Metal/Vulkan/DX12)")?;

        let adapter_info = adapter.get_info();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("director-rs headless device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })
            .await
            .context("Failed to request headless wgpu device")?;

        Ok(Self {
            device,
            queue,
            adapter_info,
        })
    }

    pub fn padded_bytes_per_row(width: u32, bytes_per_pixel: u32) -> u32 {
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded = width * bytes_per_pixel;
        (unpadded + align - 1) & !(align - 1)
    }

    pub fn readback_rgba8(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>> {
        let bpp = 4u32;
        let unpadded_bpr = width * bpp;
        let padded_bpr = Self::padded_bytes_per_row(width, bpp);
        let buffer_size = (padded_bpr * height) as u64;

        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Snapshot Readback Staging"),
            size: buffer_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Snapshot Readback Encoder"),
            });

        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let sub_idx = self.queue.submit(Some(encoder.finish()));
        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
        });

        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(sub_idx),
                timeout: None,
            })
            .context("Device poll failed during snapshot readback")?;

        rx.recv()
            .context("Readback channel closed")?
            .context("Staging buffer map_async failed")?;

        let mut pixels = Vec::with_capacity((unpadded_bpr * height) as usize);
        {
            let view = slice
                .get_mapped_range()
                .context("Failed to map readback staging buffer view")?;
            for row in 0..height as usize {
                let start = row * padded_bpr as usize;
                pixels.extend_from_slice(&view[start..start + unpadded_bpr as usize]);
            }
        }
        staging.unmap();
        Ok(pixels)
    }

    pub fn save_rgba8_png(
        &self,
        texture: &wgpu::Texture,
        width: u32,
        height: u32,
        path: &Path,
    ) -> Result<()> {
        let pixels = self.readback_rgba8(texture, width, height)?;
        let img = image::RgbaImage::from_raw(width, height, pixels)
            .context("Failed to construct RgbaImage from readback bytes")?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        img.save(path)?;
        Ok(())
    }
}
