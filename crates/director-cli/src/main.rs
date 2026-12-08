use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use director_critic::{DiagnosticReport, GpuCritic, diagnose_shot};
use director_encode::{VideoCodec, render_scene_to_mp4};
use director_ir::{export_json_schema, parse_and_validate};
use director_layout::solve_scene;
use director_render::DirectorRenderer;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "director",
    version,
    about = "AI-native GPU video & cinematography engine in Rust (wgpu)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Print the Draft 2020-12 JSON Schema for SceneIR
    Schema,
    /// Validate a SceneIR JSON file against Draft 2020-12 schema and enum contracts
    Validate { scene: PathBuf },
    /// Resolve 3D diorama placement, camera framing, and 2D Taffy layout without rendering
    Solve { scene: PathBuf },
    /// Run engine-native GPU Object-ID, Depth, WCAG contrast, and pacing diagnostics
    Diagnose {
        scene: PathBuf,
        #[arg(long)]
        strict: bool,
    },
    /// Render a single deterministic frame to PNG
    Snapshot {
        scene: PathBuf,
        #[arg(long, default_value_t = 0)]
        time_ms: u64,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Render full timeline to hardware-encoded BT.709 MP4 via GPU NV12 compute + FFmpeg
    Render {
        scene: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value_t = CodecArg::Auto)]
        codec: CodecArg,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum CodecArg {
    Auto,
    H264,
    Hevc,
    X264,
}

impl From<CodecArg> for VideoCodec {
    fn from(value: CodecArg) -> Self {
        match value {
            CodecArg::Auto => VideoCodec::Auto,
            CodecArg::H264 => VideoCodec::H264VideoToolbox,
            CodecArg::Hevc => VideoCodec::HevcVideoToolbox,
            CodecArg::X264 => VideoCodec::Libx264,
        }
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Schema => {
            let schema = export_json_schema();
            println!("{}", serde_json::to_string_pretty(&schema)?);
        }
        Commands::Validate { scene } => {
            let raw = std::fs::read_to_string(&scene)
                .with_context(|| format!("Failed to read {}", scene.display()))?;
            match parse_and_validate(&raw) {
                Ok(ir) => {
                    let (w, h) = ir.canvas.dimensions();
                    println!(
                        "OK: valid SceneIR ({}x{} @ {} fps, {} shots)",
                        w,
                        h,
                        ir.canvas.fps_u32(),
                        ir.shots.len()
                    );
                }
                Err(issues) => {
                    println!("{}", serde_json::to_string_pretty(&issues)?);
                    bail!("SceneIR validation failed with {} error(s)", issues.len());
                }
            }
        }
        Commands::Solve { scene } => {
            let ir = load_valid_ir(&scene)?;
            let resolved = solve_scene(&ir)?;
            println!("{}", serde_json::to_string_pretty(&resolved)?);
        }
        Commands::Diagnose { scene, strict } => {
            let ir = load_valid_ir(&scene)?;
            let resolved = solve_scene(&ir)?;
            let mut renderer = DirectorRenderer::new(resolved.width, resolved.height)?;
            let critic = GpuCritic::new(&renderer.gpu.device);

            let mut reports: Vec<DiagnosticReport> = Vec::with_capacity(resolved.shots.len());
            for shot in &resolved.shots {
                reports.push(diagnose_shot(&mut renderer, &critic, shot)?);
            }
            println!("{}", serde_json::to_string_pretty(&reports)?);

            if strict && reports.iter().any(|r| r.status != "ok") {
                bail!("Strict diagnostic check failed with revision errors");
            }
        }
        Commands::Snapshot {
            scene,
            time_ms,
            output,
        } => {
            let ir = load_valid_ir(&scene)?;
            let resolved = solve_scene(&ir)?;
            let shot = resolved
                .shots
                .iter()
                .find(|s| time_ms >= s.start_ms && time_ms <= s.end_ms)
                .or_else(|| resolved.shots.first())
                .context("Scene contains no shots")?;

            let mut renderer = DirectorRenderer::new(resolved.width, resolved.height)?;
            let cache = renderer.prepare_shot(shot);
            renderer.render_frame(shot, &cache, time_ms)?;
            renderer.save_snapshot_png(&output)?;
            println!(
                "Snapshot written to {} ({}x{} @ {} ms)",
                output.display(),
                resolved.width,
                resolved.height,
                time_ms
            );
        }
        Commands::Render {
            scene,
            output,
            codec,
        } => {
            let ir = load_valid_ir(&scene)?;
            let resolved = solve_scene(&ir)?;
            let mut renderer = DirectorRenderer::new(resolved.width, resolved.height)?;
            let stats = render_scene_to_mp4(&mut renderer, &resolved, &output, codec.into())?;
            println!(
                "Rendered {} frames to {} in {:.2}s ({:.1} fps, encoder={})",
                stats.frames,
                output.display(),
                stats.elapsed_sec,
                stats.effective_fps,
                stats.encoder_name
            );
        }
    }

    Ok(())
}

fn load_valid_ir(path: &PathBuf) -> Result<director_ir::SceneIr> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))?;
    parse_and_validate(&raw).map_err(|issues| {
        let msg = serde_json::to_string_pretty(&issues).unwrap_or_default();
        anyhow::anyhow!("SceneIR validation failed:\n{msg}")
    })
}
