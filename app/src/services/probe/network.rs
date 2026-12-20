//! The machine's IP addresses.

use super::*;

/// The machine's IPv4 addresses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Network {
    /// The address on the local network.
    pub local: Option<String>,
    /// The Tailscale address, while Tailscale is connected.
    pub tailscale: Option<String>,
}

/// The local and Tailscale addresses. Tailscale's comes from its CLI when installed (it fails
/// while disconnected), otherwise from a `utun` interface in its 100.64.0.0/10 range.
pub(super) fn network() -> Network {
    let ifconfig = run("ifconfig", &[]).unwrap_or_default();
    let (local, tunnel) = addresses(&ifconfig);
    let cli = crate::hosts::tailscale::ip().filter(|ip| tailnet(ip));
    Network {
        local,
        tailscale: cli.or(tunnel),
    }
}

/// From `ifconfig` output: the first IPv4 address of an `en` interface, and the first of a
/// `utun` interface in Tailscale's range.
pub(super) fn addresses(ifconfig: &str) -> (Option<String>, Option<String>) {
    let (mut local, mut tunnel) = (None, None);
    let mut iface = "";
    for line in ifconfig.lines() {
        if !line.starts_with(char::is_whitespace) {
            iface = line.split(':').next().unwrap_or("");
            continue;
        }
        let Some(ip) = line
            .trim()
            .strip_prefix("inet ")
            .and_then(|r| r.split_whitespace().next())
        else {
            continue;
        };
        if iface.starts_with("en") && local.is_none() && !ip.starts_with("169.254.") {
            local = Some(ip.to_string());
        } else if iface.starts_with("utun") && tunnel.is_none() && tailnet(ip) {
            tunnel = Some(ip.to_string());
        }
    }
    (local, tunnel)
}

/// Whether `ip` is in 100.64.0.0/10, where Tailscale hands out addresses.
pub(super) fn tailnet(ip: &str) -> bool {
    let mut octets = ip.split('.').map(str::parse::<u8>);
    matches!((octets.next(), octets.next()), (Some(Ok(100)), Some(Ok(b))) if (64..128).contains(&b))
}
