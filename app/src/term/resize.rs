//! Holds back grid resizes while a window is being dragged, so the shell sees one SIGWINCH
//! for the size the drag ends at instead of one per frame.
//!
//! Every SIGWINCH makes zsh clear and draw its prompt again. A burst of them, each read by
//! the shell after the grid has already moved on, leaves prompts drawn for stale widths and
//! the cursor away from the prompt. Like Ghostty, the thread waits for the size to stay put
//! for [`SETTLE`] and then resizes the screen and the PTY together, and only when the size
//! differs from the one the PTY last got.

use std::time::{Duration, Instant};

/// How long a requested size must hold before the screen and the PTY take it.
pub(super) const SETTLE: Duration = Duration::from_millis(25);

/// A grid size in columns and rows, and the display scale in pixels per point.
pub(super) type Size = (u16, u16, f32);

pub(super) struct Resizes {
    applied: Size,
    pending: Option<(Size, Instant)>,
}

impl Resizes {
    pub(super) fn new(applied: Size) -> Self {
        Self { applied, pending: None }
    }

    /// Records the size last asked for at `now`, restarting the wait.
    pub(super) fn request(&mut self, size: Size, now: Instant) {
        self.pending = Some((size, now));
    }

    /// How long until the pending size is due, if one is waiting.
    pub(super) fn wait(&self, now: Instant) -> Option<Duration> {
        self.pending
            .map(|(_, at)| SETTLE.saturating_sub(now.duration_since(at)))
    }

    /// The size to apply now: the pending one once it has held for [`SETTLE`] and differs
    /// from the one applied last.
    pub(super) fn due(&mut self, now: Instant) -> Option<Size> {
        let (size, at) = self.pending?;
        if now.duration_since(at) < SETTLE {
            return None;
        }
        self.pending = None;
        (size != self.applied).then(|| {
            self.applied = size;
            size
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: f32 = 2.0;

    #[test]
    fn a_drag_resizes_once_to_where_it_ends() {
        let t = Instant::now();
        let mut r = Resizes::new((80, 24, S));
        for i in 0..30u16 {
            let now = t + Duration::from_millis(u64::from(i) * 8);
            r.request((60 + i, 24, S), now);
            assert_eq!(r.due(now), None, "no resize mid-drag");
        }
        let end = t + Duration::from_millis(29 * 8);
        assert_eq!(r.wait(end), Some(SETTLE));
        assert_eq!(r.due(end + SETTLE), Some((89, 24, S)));
        assert_eq!(r.due(end + SETTLE * 2), None, "sent once");
        assert_eq!(r.wait(end + SETTLE * 2), None);
    }

    #[test]
    fn a_drag_back_to_the_same_size_sends_nothing() {
        let t = Instant::now();
        let mut r = Resizes::new((80, 24, S));
        r.request((70, 24, S), t);
        r.request((80, 24, S), t + Duration::from_millis(5));
        assert_eq!(r.due(t + Duration::from_millis(5) + SETTLE), None);
    }

    #[test]
    fn a_new_scale_alone_is_applied() {
        let t = Instant::now();
        let mut r = Resizes::new((80, 24, 1.0));
        r.request((80, 24, 2.0), t);
        assert_eq!(r.due(t + SETTLE), Some((80, 24, 2.0)));
    }
}
