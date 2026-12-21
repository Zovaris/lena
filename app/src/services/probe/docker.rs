//! The running Docker containers and the ports they publish.

/// Each running container with the host ports it publishes, from
/// `docker ps --format '{{.Names}}\t{{.Ports}}'`: `0.0.0.0:5432->5432/tcp, :::5432->5432/tcp`
/// becomes `5432`, and a container that publishes none has an empty string.
pub(super) fn docker_ports(ps: &str) -> Vec<(String, String)> {
    ps.lines()
        .filter_map(|line| {
            let (name, ports) = line.split_once('\t').unwrap_or((line, ""));
            if name.trim().is_empty() {
                return None;
            }
            let mut host: Vec<&str> = Vec::new();
            for p in ports.split(", ") {
                let Some((from, _)) = p.split_once("->") else { continue };
                let port = from.rsplit(':').next().unwrap_or(from);
                if !port.is_empty() && !host.contains(&port) {
                    host.push(port);
                }
            }
            Some((name.trim().to_string(), host.join(", ")))
        })
        .collect()
}
