//! `cargo xtask compare`: how far the app's render is from the reference terminal's screenshots,
//! and the pixel comparison the snapshots use.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::root;
use crate::scenes::{APP_SIZE, APPS, CHANNEL_TOLERANCE};
use crate::snapshot::{Clock, render};

/// Compares the app against the reference screenshots in `references/`. Each reference
/// `<app>.png` is matched with the app scene of the same name, or with `--image <png>`
/// when one app is named. Reports only: the exit code is non-zero when nothing could be
/// compared, never because the images differ.
pub(crate) fn compare_references(args: &[String]) -> ExitCode {
    let root = root();
    let mut image = None;
    let mut apps = Vec::new();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--image" => image = rest.next().map(PathBuf::from),
            app => apps.push(app.to_string()),
        }
    }
    if apps.is_empty() {
        let mut found: Vec<String> = std::fs::read_dir(root.join("references"))
            .map(|dir| {
                dir.filter_map(|e| e.ok()?.path().file_stem()?.to_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        found.sort();
        apps = found;
    }
    if image.is_some() && apps.len() != 1 {
        eprintln!("--image needs exactly one app");
        return ExitCode::FAILURE;
    }
    let out_dir = root.join("snapshots/out/compare");
    std::fs::create_dir_all(&out_dir).unwrap();
    println!(
        "{:<10} {:>11} {:>11} {:>9} {:>9}",
        "app", "reference", "app", "changed", "mean"
    );
    let mut compared = 0;
    for app in &apps {
        let reference = root.join(format!("references/{app}.png"));
        let candidate = match &image {
            Some(path) => path.clone(),
            None => {
                let out = out_dir.join(format!("{app}.png"));
                let at = APPS.iter().find(|s| s.name == app).map_or(4.0, |s| s.at);
                if !render(
                    &root,
                    app,
                    at,
                    Clock::Wall,
                    Some(APP_SIZE),
                    &root.join("references"),
                    &out,
                ) {
                    println!("{app:<10} no app scene yet");
                    continue;
                }
                out
            }
        };
        let diff = out_dir.join(format!("{app}-diff.png"));
        match diff_images(&reference, &candidate, &diff) {
            Ok(report) => {
                compared += 1;
                println!(
                    "{app:<10} {:>11} {:>11} {:>8.2}% {:>9.2}",
                    format!("{}x{}", report.reference.0, report.reference.1),
                    format!("{}x{}", report.candidate.0, report.candidate.1),
                    report.changed * 100.0,
                    report.mean
                );
            }
            Err(e) => println!("{app:<10} {e}"),
        }
    }
    if compared > 0 {
        println!("diff images: {}", out_dir.display());
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub(crate) struct Report {
    reference: (u32, u32),
    candidate: (u32, u32),
    /// Share of the compared pixels whose channels differ by more than [`CHANNEL_TOLERANCE`].
    changed: f64,
    /// Mean absolute difference per channel, 0 to 255.
    mean: f64,
}

/// Compares the top-left region both images share and writes a diff image of the
/// reference's size: changed pixels in red over a dimmed reference, and pixels outside
/// the shared region in blue.
pub(crate) fn diff_images(reference: &Path, candidate: &Path, diff: &Path) -> Result<Report, String> {
    let (wr, hr, pr) = read_rgba(reference)?;
    let (wc, hc, pc) = read_rgba(candidate)?;
    let (w, h) = (wr.min(wc), hr.min(hc));
    let mut out = vec![0u8; pr.len()];
    let (mut changed, mut total_delta) = (0u64, 0u64);
    for y in 0..hr {
        for x in 0..wr {
            let i = ((y * wr + x) * 4) as usize;
            let r = &pr[i..i + 4];
            let pixel = if x < w && y < h {
                let j = ((y * wc + x) * 4) as usize;
                let c = &pc[j..j + 4];
                let deltas: Vec<u8> = r[..3].iter().zip(&c[..3]).map(|(p, q)| p.abs_diff(*q)).collect();
                total_delta += deltas.iter().map(|d| u64::from(*d)).sum::<u64>();
                if deltas.iter().any(|d| *d > CHANNEL_TOLERANCE) {
                    changed += 1;
                    [255, 0, 0, 255]
                } else {
                    let grey = ((u32::from(r[0]) + u32::from(r[1]) + u32::from(r[2])) / 12) as u8;
                    [grey, grey, grey, 255]
                }
            } else {
                [0, 0, 160, 255]
            };
            out[i..i + 4].copy_from_slice(&pixel);
        }
    }
    write_rgba(diff, wr, hr, &out)?;
    let pixels = f64::from(w) * f64::from(h);
    if pixels == 0.0 {
        return Err("empty image".into());
    }
    Ok(Report {
        reference: (wr, hr),
        candidate: (wc, hc),
        changed: changed as f64 / pixels,
        mean: total_delta as f64 / (pixels * 3.0),
    })
}

pub(crate) fn write_rgba(path: &Path, width: u32, height: u32, data: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(data).map_err(|e| e.to_string())
}

/// Returns the share of pixels whose channels differ by more than [`CHANNEL_TOLERANCE`].
pub(crate) fn compare(a: &Path, b: &Path) -> Result<f64, String> {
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

pub(crate) fn read_rgba(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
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
