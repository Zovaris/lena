//! `cargo xtask snapshot`: renders each scene headless and compares it with its reference.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use crate::root;
use crate::scenes::{APP_SIZE, APPS, CHANNEL_TOLERANCE, GIT_SIZE, MAX_CHANGED, SCENES, Scene};

/// Where the reference images live: `$LENA_SNAPSHOTS`, else `../terminal-lab/snapshots/` next to
/// this checkout. They are kept out of this repository.
fn references(root: &Path) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LENA_SNAPSHOTS").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let lab = root.parent()?.join("terminal-lab/snapshots");
    lab.is_dir().then_some(lab)
}

pub(crate) fn snapshot(update: bool) -> ExitCode {
    let root = root();
    let out_dir = root.join("snapshots/out");
    std::fs::create_dir_all(&out_dir).unwrap();
    let refs = references(&root);
    match &refs {
        Some(dir) if update => std::fs::create_dir_all(dir).unwrap(),
        Some(dir) if !dir.is_dir() => {
            eprintln!("LENA_SNAPSHOTS={} is not a directory", dir.display());
            return ExitCode::FAILURE;
        }
        Some(_) => {}
        None => println!(
            "no reference images found (set LENA_SNAPSHOTS or clone terminal-lab next to this repo); rendering only"
        ),
    }
    let scripts = root.join("xtask/scenes");
    let mut failed = false;
    for Scene { name: scene, at } in SCENES {
        let out = out_dir.join(format!("{scene}.png"));
        let size = scene.starts_with("git-").then_some(GIT_SIZE);
        if !render(&root, scene, *at, Clock::Settled, size, &scripts, &out) {
            eprintln!("{scene}: render failed");
            failed = true;
            continue;
        }
        let Some(refs) = &refs else {
            println!("{scene}: rendered to {}", out.display());
            continue;
        };
        let reference = refs.join(format!("{scene}.png"));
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

pub(crate) fn apps() -> ExitCode {
    let root = root();
    let dir = root.join("snapshots/out/apps");
    std::fs::create_dir_all(&dir).unwrap();
    let scripts = root.join("xtask/scenes/apps");
    let mut failed = false;
    for Scene { name, at } in APPS {
        let out = dir.join(format!("{name}.png"));
        if render(&root, name, *at, Clock::Wall, Some(APP_SIZE), &scripts, &out) {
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
pub(crate) enum Clock {
    /// Settled frames four times a second in virtual time, keeping the last: replayed keys wait
    /// for the screen before them, so the result is the same on every machine.
    Settled,
    /// Frames paced to the wall clock, for apps that never go quiet.
    Wall,
}

/// Renders `scene` headless into `out` at `at` seconds, replaying `<scripts>/<scene>.json` if it
/// exists; false when the app fails or has no such scene.
pub(crate) fn render(
    root: &Path,
    scene: &str,
    at: f32,
    clock: Clock,
    size: Option<&str>,
    scripts: &Path,
    out: &Path,
) -> bool {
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
