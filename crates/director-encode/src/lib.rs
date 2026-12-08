use anyhow::{Context, Result, bail};
use bytemuck::{Pod, Zeroable};
use director_layout::ResolvedScene;
use director_render::DirectorRenderer;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodec {
    Auto,
    H264VideoToolbox,
    HevcVideoToolbox,
    Libx264,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct EncodeDims {
    width: u32,
    height: u32,
}

pub struct EncodeStats {
    pub frames: u32,
    pub elapsed_sec: f64,
    pub effective_fps: f64,
    pub encoder_name: &'static str,
}

pub struct Nv12Converter {
    pipeline: wgpu::ComputePipeline,
    bgl: wgpu::BindGroupLayout,
    dims_buf: wgpu::Buffer,
    nv12_gpu_buf: wgpu::Buffer,
    nv12_byte_size: u64,
}

impl Nv12Converter {
    pub fn new(device: &wgpu::Device, width: u32, height: u32) -> Result<Self> {
        if width % 4 != 0 || height % 2 != 0 {
            bail!("NV12 packing requires width % 4 == 0 and height % 2 == 0, got {width}x{height}");
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("RGBA to NV12 WGSL"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/rgba_to_nv12.wgsl").into()),
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("NV12 BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("NV12 Layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("NV12 Compute Pipeline"),
            layout: Some(&layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        let dims_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("NV12 Dims Uniform"),
            size: std::mem::size_of::<EncodeDims>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let nv12_byte_size = (width as u64 * height as u64 * 3) / 2;
        let nv12_gpu_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("NV12 Packed GPU Buffer"),
            size: nv12_byte_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        Ok(Self {
            pipeline,
            bgl,
            dims_buf,
            nv12_gpu_buf,
            nv12_byte_size,
        })
    }

    pub fn encode_nv12_copy(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rgba_view: &wgpu::TextureView,
        staging_dst: &wgpu::Buffer,
        width: u32,
        height: u32,
    ) -> wgpu::SubmissionIndex {
        queue.write_buffer(
            &self.dims_buf,
            0,
            bytemuck::bytes_of(&EncodeDims { width, height }),
        );
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("NV12 BG"),
            layout: &self.bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(rgba_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.nv12_gpu_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.dims_buf.as_entire_binding(),
                },
            ],
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("NV12 Compute + Readback"),
        });
        {
            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("NV12 Pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.pipeline);
            cpass.set_bind_group(0, &bg, &[]);
            cpass.dispatch_workgroups((width / 4).div_ceil(8), (height / 2).div_ceil(8), 1);
        }
        encoder.copy_buffer_to_buffer(&self.nv12_gpu_buf, 0, staging_dst, 0, self.nv12_byte_size);
        queue.submit(Some(encoder.finish()))
    }
}

pub fn render_scene_to_mp4(
    renderer: &mut DirectorRenderer,
    scene: &ResolvedScene,
    out_path: &Path,
    codec: VideoCodec,
) -> Result<EncodeStats> {
    let width = scene.width;
    let height = scene.height;
    let fps = scene.fps;
    let nv12 = Nv12Converter::new(&renderer.gpu.device, width, height)?;

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let (encoder_name, encoder_args) = resolve_encoder_args(codec, fps);
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-y",
        "-f",
        "rawvideo",
        "-pixel_format",
        "nv12",
        "-video_size",
        &format!("{width}x{height}"),
        "-framerate",
        &fps.to_string(),
        "-color_range",
        "tv",
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-i",
        "pipe:0",
    ])
    .args(&encoder_args)
    .args([
        "-pix_fmt",
        "nv12",
        "-color_range",
        "tv",
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-video_track_timescale",
        "60000",
        "-movflags",
        "+faststart",
    ])
    .arg(out_path)
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());

    let mut child = cmd
        .spawn()
        .with_context(|| format!("Failed to spawn ffmpeg with encoder '{encoder_name}'"))?;
    let stdin = child.stdin.take().context("Failed to capture ffmpeg stdin")?;
    let mut writer = BufWriter::with_capacity(4 * 1024 * 1024, stdin);

    const RING_SLOTS: usize = 3;
    let mut staging_ring = Vec::with_capacity(RING_SLOTS);
    for i in 0..RING_SLOTS {
        staging_ring.push(renderer.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("NV12 Staging {i}")),
            size: nv12.nv12_byte_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }));
    }

    let mut in_flight: Vec<Option<(wgpu::SubmissionIndex, mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>)>> =
        vec![None, None, None];

    let t0 = Instant::now();
    let mut total_frames = 0u32;

    for shot in &scene.shots {
        let cache = renderer.prepare_shot(shot);
        let dur_ms = shot.end_ms.saturating_sub(shot.start_ms);
        let shot_frames = ((dur_ms as f64 / 1000.0) * fps as f64).round().max(1.0) as u32;

        for f_idx in 0..shot_frames {
            let slot = (total_frames as usize) % RING_SLOTS;

            // Drain slot if occupied from 3 frames ago
            if let Some((sub_idx, rx)) = in_flight[slot].take() {
                drain_and_write_slot(
                    &renderer.gpu.device,
                    &staging_ring[slot],
                    sub_idx,
                    rx,
                    &mut writer,
                )?;
            }

            let time_ms = shot.start_ms + ((f_idx as u64 * 1000) / fps as u64);
            renderer.render_frame(shot, &cache, time_ms)?;

            let sub_idx = nv12.encode_nv12_copy(
                &renderer.gpu.device,
                &renderer.gpu.queue,
                &renderer.targets.final_rgba_view,
                &staging_ring[slot],
                width,
                height,
            );
            let slice = staging_ring[slot].slice(..);
            let (tx, rx) = mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
            in_flight[slot] = Some((sub_idx, rx));
            total_frames += 1;
        }
    }

    // Flush remaining ring slots in strict frame order
    let start_drain = total_frames as usize;
    for offset in 0..RING_SLOTS {
        let slot = (start_drain + offset) % RING_SLOTS;
        if let Some((sub_idx, rx)) = in_flight[slot].take() {
            drain_and_write_slot(
                &renderer.gpu.device,
                &staging_ring[slot],
                sub_idx,
                rx,
                &mut writer,
            )?;
        }
    }

    writer.flush()?;
    drop(writer);

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let err_msg = String::from_utf8_lossy(&output.stderr);
        bail!("ffmpeg ({encoder_name}) failed: {err_msg}");
    }

    let elapsed_sec = t0.elapsed().as_secs_f64();
    Ok(EncodeStats {
        frames: total_frames,
        elapsed_sec,
        effective_fps: if elapsed_sec > 0.0 {
            total_frames as f64 / elapsed_sec
        } else {
            0.0
        },
        encoder_name,
    })
}

fn drain_and_write_slot<W: Write>(
    device: &wgpu::Device,
    staging: &wgpu::Buffer,
    sub_idx: wgpu::SubmissionIndex,
    rx: mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
    writer: &mut W,
) -> Result<()> {
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(sub_idx),
            timeout: None,
        })
        .context("NV12 staging poll failed")?;
    rx.recv()
        .context("NV12 staging map channel closed")?
        .context("NV12 staging map_async failed")?;
    {
        let view = staging
            .slice(..)
            .get_mapped_range()
            .context("Failed to map NV12 staging slice")?;
        writer.write_all(&view)?;
    }
    staging.unmap();
    Ok(())
}

fn resolve_encoder_args(codec: VideoCodec, fps: u32) -> (&'static str, Vec<String>) {
    let gop = (fps * 2).to_string();
    let effective = match codec {
        VideoCodec::Auto => {
            if cfg!(target_os = "macos") {
                VideoCodec::HevcVideoToolbox
            } else {
                VideoCodec::Libx264
            }
        }
        other => other,
    };

    match effective {
        VideoCodec::HevcVideoToolbox | VideoCodec::Auto => (
            "hevc_videotoolbox",
            vec![
                "-c:v".into(),
                "hevc_videotoolbox".into(),
                "-q:v".into(),
                "72".into(),
                "-allow_sw".into(),
                "0".into(),
                "-realtime".into(),
                "0".into(),
                "-tag:v".into(),
                "hvc1".into(),
                "-g".into(),
                gop,
            ],
        ),
        VideoCodec::H264VideoToolbox => (
            "h264_videotoolbox",
            vec![
                "-c:v".into(),
                "h264_videotoolbox".into(),
                "-q:v".into(),
                "72".into(),
                "-allow_sw".into(),
                "0".into(),
                "-realtime".into(),
                "0".into(),
                "-profile:v".into(),
                "high".into(),
                "-g".into(),
                gop,
            ],
        ),
        VideoCodec::Libx264 => (
            "libx264",
            vec![
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "medium".into(),
                "-crf".into(),
                "18".into(),
                "-g".into(),
                gop,
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use director_render::HeadlessGpu;

    #[test]
    fn nv12_shader_produces_exact_bt709_size_and_values() {
        let gpu = HeadlessGpu::new().expect("Headless GPU required");
        let w = 16u32;
        let h = 16u32;
        let conv = Nv12Converter::new(&gpu.device, w, h).unwrap();
        assert_eq!(conv.nv12_byte_size, (16 * 16 * 3) / 2);

        let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Solid White Test"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let white_pixels = vec![255u8; (w * h * 4) as usize];
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &white_pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("NV12 Test Staging"),
            size: conv.nv12_byte_size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view = tex.create_view(&Default::default());
        let sub_idx = conv.encode_nv12_copy(&gpu.device, &gpu.queue, &view, &staging, w, h);
        let slice = staging.slice(..);
        let (tx, rx) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        gpu.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(sub_idx),
                timeout: None,
            })
            .unwrap();
        rx.recv().unwrap().unwrap();
        let bytes = slice.get_mapped_range().unwrap();
        let y_len = (w * h) as usize;
        assert!(bytes[..y_len].iter().all(|&y| (234..=236).contains(&y)));
        assert!(bytes[y_len..].iter().all(|&uv| (127..=129).contains(&uv)));
        drop(bytes);
        staging.unmap();
    }
}
