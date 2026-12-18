//! The session multiplexer: shells that outlive the window. A per-user server process (this
//! executable as `terminal mux-server`) owns the PTYs and the terminal state; the app attaches
//! to its sessions over a unix socket and detaches when it quits. See `docs/multiplexer.md`.

pub mod client;
pub mod layout;
pub mod proto;
pub mod server;

use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The subcommand that runs the server.
pub const SUBCOMMAND: &str = "mux-server";

/// The socket the app attaches through, when sessions persist; set once at startup.
static ACTIVE: OnceLock<PathBuf> = OnceLock::new();

/// The server's socket, when this run keeps its shells in the server.
pub fn active() -> Option<&'static Path> {
    ACTIVE.get().map(PathBuf::as_path)
}

/// Starts (or finds) the server and routes new panes through it; false, leaving every shell
/// in this process, when it cannot.
pub fn enable() -> bool {
    let path = socket_path();
    match client::ensure_server(&path) {
        Ok(()) => {
            let _ = ACTIVE.set(path);
            warn_old_servers();
            true
        }
        Err(e) => {
            eprintln!("terminal: sessions will not persist: {e}");
            false
        }
    }
}

fn uid() -> u32 {
    nix::unistd::geteuid().as_raw()
}

/// The folder for the socket: `$TMPDIR/terminal-mux-<uid>`, which on macOS is under the
/// user's own temporary folder.
pub fn dir() -> PathBuf {
    std::env::temp_dir().join(format!("terminal-mux-{}", uid()))
}

/// The socket of the server that speaks this protocol version.
pub fn socket_path() -> PathBuf {
    dir().join(format!("mux-v{}.sock", proto::PROTOCOL))
}

/// This build: the crate version and the executable's modification time, so a rebuilt app is
/// told apart from the one that started the server.
pub fn build() -> String {
    let stamp = std::env::current_exe()
        .and_then(std::fs::metadata)
        .map(|m| m.mtime())
        .unwrap_or(0);
    format!("{} {stamp}", env!("CARGO_PKG_VERSION"))
}

/// Creates `dir` for the current user only (0700), refusing one that someone else owns or that
/// others can reach.
pub fn secure_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != uid() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is not a folder of this user", dir.display()),
        ));
    }
    if meta.mode() & 0o077 != 0 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Whether the peer on `stream` runs as this user.
pub fn same_user(stream: &std::os::unix::net::UnixStream) -> bool {
    nix::unistd::getpeereid(stream).is_ok_and(|(peer, _)| peer.as_raw() == uid())
}

/// Says when a server of another protocol version still holds shells: they keep running but
/// this app cannot attach to them.
fn warn_old_servers() {
    let ours = socket_path();
    let Ok(entries) = std::fs::read_dir(dir()) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path != ours
            && name.starts_with("mux-v")
            && name.ends_with(".sock")
            && std::os::unix::net::UnixStream::connect(&path).is_ok()
        {
            eprintln!(
                "terminal: sessions from another version are still running ({}); they end when their shells exit",
                path.display()
            );
        }
    }
}

#[cfg(test)]
mod tests;
