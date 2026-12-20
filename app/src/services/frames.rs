//! An opt-in frame timing log: `LENA_FRAME_LOG=<file>` appends one line per drawn frame of the
//! main window, for measuring the frame rate Lena reaches while output streams, scrolls or the
//! window resizes (`scripts/bench/frames.sh` reads it).
//!
//! Each line is `<start_ms> <interval_ms> <cpu_ms> <refresh_hz>`: when the frame started, in
//! milliseconds since the first logged frame; the gap since the previous drawn frame's start
//! (`-` for the first); the CPU wall time the frame took to build and encode (Rune's update plus
//! encode); and the display's refresh rate as the display link reports it (`-` when unknown).
//!
//! A frame the window skipped (covered, minimised, occluded, or the screen locked) is a
//! `# skipped <reason>` line instead, so a run that drew nothing says why.
//!
//! Without the variable the hook is never attached, so frames pay nothing.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::Instant;

use rune::{FrameEncoded, FrameOutcome};

/// The variable that turns the log on: the file to append to.
pub const VAR: &str = "LENA_FRAME_LOG";

/// Lines buffered between writes: about a second of frames at 120 Hz.
const FLUSH_EVERY: usize = 120;

/// The log's open file and timing state.
pub struct Log {
    out: BufWriter<File>,
    origin: Option<Instant>,
    last: Option<Instant>,
    pending: usize,
}

impl Log {
    /// Opens the log when [`VAR`] names a file.
    pub fn open() -> Option<Self> {
        let path = std::env::var_os(VAR).filter(|v| !v.is_empty())?;
        match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            Ok(f) => Some(Self {
                out: BufWriter::new(f),
                origin: None,
                last: None,
                pending: 0,
            }),
            Err(e) => {
                eprintln!("lena: cannot open the frame log {}: {e}", path.to_string_lossy());
                None
            }
        }
    }

    /// Records one frame report of the main window: drawn frames and skipped ones.
    pub fn record(&mut self, f: &FrameEncoded) {
        if f.window().is_some_and(|w| w != "main") {
            return;
        }
        let line = match f.outcome() {
            FrameOutcome::Drawn => {
                let start = f.started().unwrap_or_else(|| f.at());
                let cpu = f.update_ms().unwrap_or(0.0) + f.encode_ms().unwrap_or(0.0);
                self.line(start, cpu, f.refresh_hz())
            }
            FrameOutcome::Skipped => format!(
                "# skipped {}\n",
                f.skipped().map_or_else(|| "-".to_owned(), |r| format!("{r:?}"))
            ),
            _ => return,
        };
        let _ = self.out.write_all(line.as_bytes());
        self.pending += 1;
        if self.pending >= FLUSH_EVERY {
            self.pending = 0;
            let _ = self.out.flush();
        }
    }

    fn line(&mut self, start: Instant, cpu_ms: f64, hz: Option<f64>) -> String {
        let origin = *self.origin.get_or_insert(start);
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
        let at = ms(start.saturating_duration_since(origin));
        let interval = self.last.replace(start).map_or_else(
            || "-".to_owned(),
            |prev| format!("{:.3}", ms(start.saturating_duration_since(prev))),
        );
        let hz = hz.map_or_else(|| "-".to_owned(), |h| format!("{h:.1}"));
        format!("{at:.3} {interval} {cpu_ms:.3} {hz}\n")
    }
}

impl Drop for Log {
    fn drop(&mut self) {
        let _ = self.out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_line_carries_the_gap_since_the_previous_frame() {
        let path = std::env::temp_dir().join(format!("lena-frames-{}", std::process::id()));
        let mut log = Log {
            out: BufWriter::new(File::create(&path).unwrap()),
            origin: None,
            last: None,
            pending: 0,
        };
        let t = Instant::now();
        assert_eq!(log.line(t, 1.25, Some(120.0)), "0.000 - 1.250 120.0\n");
        let next = t + Duration::from_micros(8_333);
        assert_eq!(log.line(next, 0.5, None), "8.333 8.333 0.500 -\n");
        drop(log);
        let _ = std::fs::remove_file(path);
    }
}
