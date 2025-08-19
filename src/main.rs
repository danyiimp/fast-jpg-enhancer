use anyhow::{Context, Result};
use clap::Parser;
use fast_enhancer::{open_image_any, process_image, PROFILES};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Parser, Debug)]
#[command(
    author,
    version,
    about = "Ultra fast JPEG enhance tool with Lightroom-like profiles"
)]
struct Args {
    /// Input JPEG path
    input: PathBuf,
    /// Output directory (default: ./out)
    #[arg(short, long)]
    out_dir: Option<PathBuf>,
}

fn next_run_dir(base: &PathBuf) -> Result<PathBuf> {
    let mut max_idx = 0u32;
    if base.is_dir() {
        for entry in fs::read_dir(base)? {
            if let Ok(e) = entry {
                if let Some(name) = e.file_name().to_str() {
                    if let Some(rest) = name.strip_prefix("run_") {
                        if let Ok(n) = rest.parse::<u32>() {
                            max_idx = max_idx.max(n);
                        }
                    }
                }
            }
        }
    }
    Ok(base.join(format!("run_{:04}", max_idx + 1)))
}

fn main() -> Result<()> {
    let args = Args::parse();
    let base_out = args.out_dir.unwrap_or_else(|| PathBuf::from("out"));
    fs::create_dir_all(&base_out)?;
    let run_dir = next_run_dir(&base_out)?;
    fs::create_dir_all(&run_dir)?;
    let img = open_image_any(&args.input)
        .with_context(|| format!("Failed to open input image: {:?}", args.input))?;
    let mut summary: Vec<(String, f64)> = Vec::new();
    for cfg in PROFILES {
        let start = Instant::now();
        let out = process_image(&img, *cfg);
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let out_path = run_dir.join(format!("{}.jpg", cfg.name));
        out.save(&out_path)
            .with_context(|| format!("Saving {:?}", out_path))?;
        println!("{}: {:.2} ms", cfg.name, ms);
        summary.push((cfg.name.to_string(), ms));
    }
    let mut f = File::create(run_dir.join("summary.txt"))?;
    writeln!(f, "Profile | ms")?;
    writeln!(f, "--------|----")?;
    for (name, ms) in &summary {
        writeln!(f, "{name} | {:.2}", ms)?;
    }
    Ok(())
}
