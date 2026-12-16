//! Repository tasks. `cargo xtask snapshot [--update]` renders every scene headless and
//! compares it with the reference PNG in `snapshots/`.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Scenes the app registers, one reference PNG each.
const SCENES: &[&str] = &["empty"];

/// A channel may differ by this much before the pixel counts as changed.
const CHANNEL_TOLERANCE: u8 = 8;

/// Share of pixels allowed to change before a snapshot fails.
const MAX_CHANGED: f64 = 0.001;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("snapshot") => snapshot(args.iter().any(|a| a == "--update")),
        _ => {
            eprintln!("usage: cargo xtask snapshot [--update]");
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn snapshot(update: bool) -> ExitCode {
    let root = root();
    let out_dir = root.join("snapshots/out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut failed = false;
    for scene in SCENES {
        let out = out_dir.join(format!("{scene}.png"));
        let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
            .current_dir(&root)
            .args(["run", "--quiet", "--features", "tooling", "--", "--snap"])
            .arg(&out)
            .args(["--scene", scene])
            .status()
            .expect("run cargo");
        if !status.success() {
            eprintln!("{scene}: render failed");
            failed = true;
            continue;
        }
        let reference = root.join(format!("snapshots/{scene}.png"));
        if update || !reference.exists() {
            std::fs::copy(&out, &reference).unwrap();
            println!("{scene}: reference written to {}", reference.display());
            continue;
        }
        match compare(&reference, &out) {
            Ok(changed) if changed <= MAX_CHANGED => println!("{scene}: ok ({:.4}% changed)", changed * 100.0),
            Ok(changed) => {
                eprintln!(
                    "{scene}: {:.4}% of pixels changed (limit {:.4}%), see {}",
                    changed * 100.0,
                    MAX_CHANGED * 100.0,
                    out.display()
                );
                failed = true;
            }
            Err(e) => {
                eprintln!("{scene}: {e}");
                failed = true;
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Returns the share of pixels whose channels differ by more than [`CHANNEL_TOLERANCE`].
fn compare(a: &Path, b: &Path) -> Result<f64, String> {
    let (wa, ha, pa) = read_rgba(a)?;
    let (wb, hb, pb) = read_rgba(b)?;
    if (wa, ha) != (wb, hb) {
        return Err(format!("size changed: {wa}x{ha} -> {wb}x{hb}"));
    }
    let changed = pa
        .as_chunks::<4>()
        .0
        .iter()
        .zip(pb.as_chunks::<4>().0)
        .filter(|(x, y)| x.iter().zip(y.iter()).any(|(p, q)| p.abs_diff(*q) > CHANNEL_TOLERANCE))
        .count();
    Ok(changed as f64 / (wa as f64 * ha as f64))
}

fn read_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("image too large")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(info.buffer_size());
    if info.color_type != png::ColorType::Rgba {
        return Err(format!("{}: expected RGBA, got {:?}", path.display(), info.color_type));
    }
    Ok((info.width, info.height, buf))
}
