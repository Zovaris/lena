//! Short sounds for in-app notifications, from the macOS system sounds: Glass when something
//! finished, Basso when it failed, Ping when an agent waits for you and Purr when a program asks.
//! Notification Center plays its own sound (and keeps quiet under Focus), so these only go with
//! the toasts in the window.

use crate::activity::Reason;

/// A sound for one kind of notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Finished,
    Failed,
    Waiting,
    Requested,
}

impl Sound {
    /// The sound for a notice's reason.
    pub fn of(reason: Reason) -> Sound {
        match reason {
            Reason::Finished(Some(code)) if code != 0 => Sound::Failed,
            Reason::Finished(_) | Reason::AgentDone => Sound::Finished,
            Reason::Waiting => Sound::Waiting,
            Reason::Requested => Sound::Requested,
        }
    }

    /// The system sound file it plays.
    pub fn path(self) -> &'static str {
        match self {
            Sound::Finished => "/System/Library/Sounds/Glass.aiff",
            Sound::Failed => "/System/Library/Sounds/Basso.aiff",
            Sound::Waiting => "/System/Library/Sounds/Ping.aiff",
            Sound::Requested => "/System/Library/Sounds/Purr.aiff",
        }
    }
}

/// Plays `sound` with `afplay` on its own thread, so the window never waits for it. Missing
/// files or a missing `afplay` stay silent.
pub fn play(sound: Sound) {
    let path = sound.path();
    if !std::path::Path::new(path).exists() {
        return;
    }
    let _ = std::thread::Builder::new().name("sound".into()).spawn(move || {
        let _ = std::process::Command::new("/usr/bin/afplay")
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_notice_has_its_own_system_sound() {
        assert_eq!(Sound::of(Reason::Finished(Some(0))), Sound::Finished);
        assert_eq!(Sound::of(Reason::Finished(None)), Sound::Finished);
        assert_eq!(Sound::of(Reason::AgentDone), Sound::Finished);
        assert_eq!(Sound::of(Reason::Finished(Some(2))), Sound::Failed);
        assert_eq!(Sound::of(Reason::Waiting), Sound::Waiting);
        let mut paths: Vec<_> = [Sound::Finished, Sound::Failed, Sound::Waiting, Sound::Requested]
            .map(Sound::path)
            .to_vec();
        paths.dedup();
        assert_eq!(paths.len(), 4);
    }
}
