//! Starting a shell on a PTY and the terminal thread that feeds it.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use rune::Waker;

use super::handle::Handle;
use super::thread::{Shared, run};
use super::types::ToVt;
use crate::theme::{cell_h, cell_w};

/// Pixels per point assumed for the PTY's pixel size until the UI reports the display's.
pub const DEFAULT_SCALE: f32 = 2.0;

/// The folder a new shell starts in: `cwd` when given, else the home folder, else the app's own.
/// An app opened from the Finder or the Dock runs in `/`, so its own folder comes last.
pub fn start_dir(cwd: Option<&std::path::Path>, home: Option<std::path::PathBuf>) -> Option<std::path::PathBuf> {
    cwd.map(std::path::Path::to_path_buf)
        .or(home)
        .or_else(|| std::env::current_dir().ok())
}

/// Starts `argv` (the login shell when empty) in `cwd` (see [`start_dir`] when `None`) on a PTY of
/// `cols` × `rows` and the terminal thread that feeds it. `wake` is called whenever a batch is
/// ready. Dropping the handle ends the terminal thread and kills the child.
pub fn spawn(
    argv: &[String],
    cwd: Option<&std::path::Path>,
    cols: u16,
    rows: u16,
    scrollback: usize,
    wake: Waker,
) -> std::io::Result<Handle> {
    let pty = native_pty_system()
        .openpty(pty_size(cols, rows, DEFAULT_SCALE))
        .map_err(std::io::Error::other)?;
    let mut cmd = match argv.split_first() {
        Some((program, args)) => {
            let mut cmd = CommandBuilder::new(program);
            cmd.args(args);
            cmd
        }
        None => {
            let mut cmd = CommandBuilder::new_default_prog();
            crate::shell::integrate(&mut cmd);
            cmd
        }
    };
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    if let Some(dir) = start_dir(cwd, crate::paths::home()) {
        cmd.cwd(dir);
    }
    let mut child = pty.slave.spawn_command(cmd).map_err(std::io::Error::other)?;
    drop(pty.slave);

    let (batch_tx, batches) = channel();
    let (control, control_rx) = channel();
    let ready = Arc::new(AtomicBool::new(true));
    let exited = Arc::new(AtomicBool::new(false));
    let last_output = Arc::new(Mutex::new(None));
    let mouse_tracking = Arc::new(AtomicBool::new(false));
    let scrollable = Arc::new(AtomicBool::new(true));
    let handle = Handle {
        batches,
        control,
        ready: ready.clone(),
        exited: exited.clone(),
        last_output: last_output.clone(),
        mouse_tracking: mouse_tracking.clone(),
        scrollable: scrollable.clone(),
        pid: child.process_id(),
        session: None,
        detached: Arc::new(AtomicBool::new(false)),
    };

    let master = pty.master;
    let mut reader = master.try_clone_reader().map_err(std::io::Error::other)?;
    let output = handle.control.clone();
    std::thread::Builder::new().name("pty-reader".into()).spawn(move || {
        let mut buf = vec![0; 1 << 16];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 || output.send(ToVt::Output(buf[..n].to_vec())).is_err() {
                break;
            }
        }
        let _ = output.send(ToVt::Eof);
    })?;
    std::thread::Builder::new().name("terminal".into()).spawn(move || {
        let shared = Shared {
            batches: batch_tx,
            ready,
            wake: wake.clone(),
            last_output,
            mouse_tracking,
            scrollable,
        };
        if let Err(e) = run(master, (cols, rows, scrollback), &control_rx, &shared) {
            eprintln!("lena: {e}");
        }
        let _ = child.kill();
        exited.store(true, Ordering::Release);
        wake();
    })?;
    Ok(handle)
}

pub(super) fn pty_size(cols: u16, rows: u16, scale: f32) -> PtySize {
    let (cell_w, cell_h) = cell_px(scale);
    PtySize {
        rows,
        cols,
        pixel_width: (u32::from(cols) * cell_w).min(u32::from(u16::MAX)) as u16,
        pixel_height: (u32::from(rows) * cell_h).min(u32::from(u16::MAX)) as u16,
    }
}

/// A cell's width and height in pixels on a display of `scale` pixels per point.
pub(super) fn cell_px(scale: f32) -> (u32, u32) {
    ((cell_w() * scale).round() as u32, (cell_h() * scale).round() as u32)
}
