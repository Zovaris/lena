//! Repository tasks. `cargo xtask snapshot [--update]` renders every scene headless and
//! compares it with the reference PNG in `snapshots/`. `cargo xtask compare [app...]`
//! renders the app's scene for each reference screenshot in `references/` and reports how
//! far it is from the reference terminal. `cargo xtask snapshot --apps` records the
//! full-screen apps (vim, btop, lazygit, Zellij) into `snapshots/apps/`; they need those tools
//! installed and their output changes from run to run, so they are recorded, not compared.
//! `cargo xtask bench` prints frame cost for a screen of dense emoji and CJK.
//! `cargo xtask bundle` builds the macOS app into `target/release/`, and `cargo xtask install`
//! also copies it to `~/Applications`; see `docs/packaging.md`.

mod bundle;

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// A scene the app registers and the wall-clock second it is captured at.
struct Scene {
    name: &'static str,
    at: f32,
}

/// Scenes compared with a reference PNG in `snapshots/`. They are drawn as the app draws them,
/// without the macOS window buttons; the app's tests check that nothing comes near those.
const SCENES: &[Scene] = &[
    Scene {
        name: "basics",
        at: 2.5,
    },
    Scene {
        name: "keyboard",
        at: 3.0,
    },
    Scene {
        name: "selection",
        at: 2.5,
    },
    Scene { name: "links", at: 2.5 },
    Scene {
        name: "attributes",
        at: 2.5,
    },
    Scene {
        name: "chrome",
        at: 2.5,
    },
    Scene {
        name: "sidebar-hidden",
        at: 2.5,
    },
    Scene {
        name: "tabs-overflow",
        at: 2.5,
    },
    Scene { name: "ssh", at: 2.5 },
    Scene {
        name: "groups",
        at: 2.5,
    },
    Scene { name: "hover", at: 2.5 },
    Scene {
        name: "terminal-only",
        at: 2.5,
    },
    Scene {
        name: "terminal-only-hover",
        at: 2.5,
    },
    Scene {
        name: "groups-home",
        at: 2.5,
    },
    Scene {
        name: "status-settings",
        at: 2.5,
    },
    Scene {
        name: "status-default",
        at: 2.5,
    },
    Scene {
        name: "status-minimal",
        at: 2.5,
    },
    Scene {
        name: "status-all",
        at: 2.5,
    },
    Scene {
        name: "settings",
        at: 2.5,
    },
    Scene { name: "light", at: 2.5 },
    Scene { name: "full", at: 2.5 },
    Scene {
        name: "context",
        at: 2.5,
    },
    Scene {
        name: "pull-request",
        at: 2.5,
    },
    Scene {
        name: "translucent",
        at: 2.5,
    },
    Scene {
        name: "scrollback",
        at: 3.5,
    },
    Scene { name: "split", at: 2.5 },
    Scene {
        name: "system-a",
        at: 2.5,
    },
    Scene {
        name: "system-b",
        at: 2.5,
    },
    Scene { name: "ports", at: 2.5 },
    Scene { name: "help", at: 2.5 },
    Scene { name: "git-a", at: 2.5 },
    Scene {
        name: "git-a-split",
        at: 2.5,
    },
    Scene { name: "git-b", at: 2.5 },
    Scene {
        name: "git-prs",
        at: 2.5,
    },
    Scene {
        name: "git-clean",
        at: 2.5,
    },
    Scene {
        name: "git-norepo",
        at: 2.5,
    },
    Scene {
        name: "git-nogit",
        at: 2.5,
    },
    Scene {
        name: "git-nogh",
        at: 2.5,
    },
    Scene {
        name: "docker",
        at: 2.5,
    },
    Scene {
        name: "docker-missing",
        at: 2.5,
    },
    Scene {
        name: "docker-stopped",
        at: 2.5,
    },
    Scene {
        name: "docker-empty",
        at: 2.5,
    },
    Scene {
        name: "palette",
        at: 2.5,
    },
    Scene {
        name: "quick-select",
        at: 2.5,
    },
    Scene {
        name: "blocks",
        at: 4.0,
    },
    Scene { name: "hosts", at: 2.5 },
    Scene {
        name: "hosts-settings",
        at: 2.5,
    },
    Scene {
        name: "passwords",
        at: 2.5,
    },
    Scene {
        name: "password-prompt",
        at: 2.5,
    },
];

/// Full-screen apps, recorded into `snapshots/apps/` and compared with `references/`.
const APPS: &[Scene] = &[
    Scene { name: "vim", at: 4.0 },
    Scene { name: "btop", at: 4.0 },
    Scene {
        name: "lazygit",
        at: 4.0,
    },
    Scene {
        name: "zellij",
        at: 6.0,
    },
];

/// Window size in points for app scenes: 100×30 cells, as the reference screenshots, plus the
/// tab bar, the status bar and the padding around the grid.
const APP_SIZE: &str = "812x554";
/// The git view's scenes are drawn wide enough for its file column beside a side-by-side diff.
const GIT_SIZE: &str = "1600x900";

/// A channel may differ by this much before the pixel counts as changed.
const CHANNEL_TOLERANCE: u8 = 8;

/// Share of pixels allowed to change before a snapshot fails.
const MAX_CHANGED: f64 = 0.001;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("snapshot") if args.iter().any(|a| a == "--apps") => apps(),
        Some("snapshot") => snapshot(args.iter().any(|a| a == "--update")),
        Some("compare") => compare_references(&args[1..]),
        Some("bench") => bench(),
        Some("bundle") => bundle::report("bundle", bundle::bundle(&root())),
        Some("install") => bundle::report("install", bundle::install(&root())),
        _ => {
            eprintln!(
                "usage: cargo xtask snapshot [--update | --apps]\n       cargo xtask compare [app...] [--image <png>]\n       cargo xtask bench\n       cargo xtask bundle | install"
            );
            ExitCode::FAILURE
        }
    }
}

/// Measures frame cost for a screen of dense emoji and CJK in a release build; see
/// `app/src/bench.rs`.
fn bench() -> ExitCode {
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .current_dir(root())
        .args(["run", "--release", "--quiet", "--", "--bench"])
        .status()
        .expect("run cargo");
    if status.success() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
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
    for Scene { name: scene, at } in SCENES {
        let out = out_dir.join(format!("{scene}.png"));
        let size = scene.starts_with("git-").then_some(GIT_SIZE);
        if !render(&root, scene, *at, Clock::Settled, size, &root.join("snapshots"), &out) {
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

fn apps() -> ExitCode {
    let root = root();
    let dir = root.join("snapshots/apps");
    let mut failed = false;
    for Scene { name, at } in APPS {
        let out = dir.join(format!("{name}.png"));
        if render(&root, name, *at, Clock::Wall, Some(APP_SIZE), &dir, &out) {
            println!("{name}: written to {}", out.display());
        } else {
            eprintln!("{name}: render failed");
            failed = true;
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// How a scene is captured. The terminal reads a real PTY, so every capture waits for its
/// output to settle.
#[derive(Clone, Copy)]
enum Clock {
    /// Settled frames four times a second in virtual time, keeping the last: replayed keys wait
    /// for the screen before them, so the result is the same on every machine.
    Settled,
    /// Frames paced to the wall clock, for apps that never go quiet.
    Wall,
}

/// Renders `scene` headless into `out` at `at` seconds, replaying `<scripts>/<scene>.json` if it
/// exists; false when the app fails or has no such scene.
fn render(root: &Path, scene: &str, at: f32, clock: Clock, size: Option<&str>, scripts: &Path, out: &Path) -> bool {
    let _ = std::fs::remove_file(out);
    let frames = out.with_extension("frames");
    let _ = std::fs::remove_dir_all(&frames);
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    cmd.current_dir(root)
        .args(["run", "--quiet", "--features", "tooling", "--"])
        .args(["--scene", scene, "--settle"]);
    match clock {
        Clock::Settled => cmd
            .arg("--out")
            .arg(&frames)
            .args(["--fps", "4", "--duration", &at.to_string()]),
        Clock::Wall => cmd.arg("--snap").arg(out).args(["--realtime", "--at", &at.to_string()]),
    };
    if let Some(size) = size {
        cmd.args(["--size", size]);
    }
    let script = scripts.join(format!("{scene}.json"));
    if script.exists() {
        cmd.arg("--script").arg(script);
    }
    let output = cmd.stderr(Stdio::piped()).output().expect("run cargo");
    let log = String::from_utf8_lossy(&output.stderr);
    eprint!("{log}");
    if !output.status.success() {
        return false;
    }
    if let Clock::Settled = clock {
        let last = std::fs::read_dir(&frames)
            .into_iter()
            .flatten()
            .filter_map(|e| Some(e.ok()?.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "png"))
            .max();
        let copied = last.is_some_and(|last| std::fs::copy(last, out).is_ok());
        let _ = std::fs::remove_dir_all(&frames);
        return copied;
    }
    out.exists()
}

/// Compares the app against the reference screenshots in `references/`. Each reference
/// `<app>.png` is matched with the app scene of the same name, or with `--image <png>`
/// when one app is named. Reports only: the exit code is non-zero when nothing could be
/// compared, never because the images differ.
fn compare_references(args: &[String]) -> ExitCode {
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

struct Report {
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
fn diff_images(reference: &Path, candidate: &Path, diff: &Path) -> Result<Report, String> {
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

fn write_rgba(path: &Path, width: u32, height: u32, data: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(data).map_err(|e| e.to_string())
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
