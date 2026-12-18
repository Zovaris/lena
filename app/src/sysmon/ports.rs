//! The ports view: every TCP port listening and every UDP port bound on this Mac, with the
//! process that owns it, so a dev server left running in a tab long closed is easy to find and
//! end. `lsof` lists them on a background thread every two seconds, only while the view shows;
//! it sees the user's own processes, which is where the forgotten servers are.

use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use rune::Waker;

/// How often the ports are listed while the view shows.
const PERIOD: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Proto {
    Tcp,
    Udp,
}

impl Proto {
    pub fn label(self) -> &'static str {
        match self {
            Proto::Tcp => "TCP",
            Proto::Udp => "UDP",
        }
    }
}

/// One listening port and the process that owns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    pub pid: u32,
    /// The process's name as `lsof` gives it.
    pub name: String,
    pub proto: Proto,
    /// The address it listens on: `*` for every interface, `127.0.0.1`, `[::1]`.
    pub addr: String,
    pub port: u16,
}

impl Port {
    /// What tells this row from every other.
    pub fn id(&self) -> (u32, Proto, u16) {
        (self.pid, self.proto, self.port)
    }

    /// Whether a browser can open it: a TCP port.
    pub fn web(&self) -> bool {
        self.proto == Proto::Tcp
    }

    /// The address a browser opens.
    pub fn url(&self) -> String {
        format!("http://localhost:{}", self.port)
    }
}

/// Ports from `lsof -F pcPn` output: a `p` line starts a process, `c` names it, `P` gives each
/// file's protocol and `n` its address. Connected sockets (`a->b`) and lines without a port are
/// skipped; the same port on IPv4 and IPv6 is listed once.
pub fn parse(out: &str) -> Vec<Port> {
    let mut ports: Vec<Port> = Vec::new();
    let (mut pid, mut name, mut proto) = (0u32, String::new(), None);
    for line in out.lines() {
        let Some(field) = line.chars().next() else { continue };
        let rest = &line[field.len_utf8()..];
        match field {
            'p' => {
                pid = rest.parse().unwrap_or(0);
                name.clear();
                proto = None;
            }
            'c' => name = rest.to_string(),
            'P' => {
                proto = match rest {
                    "TCP" => Some(Proto::Tcp),
                    "UDP" => Some(Proto::Udp),
                    _ => None,
                }
            }
            'n' => {
                let (Some(proto), true) = (proto, pid != 0) else {
                    continue;
                };
                if rest.contains("->") {
                    continue;
                }
                let Some((addr, port)) = rest.rsplit_once(':') else {
                    continue;
                };
                let Ok(port) = port.parse::<u16>() else { continue };
                let p = Port {
                    pid,
                    name: name.clone(),
                    proto,
                    addr: addr.to_string(),
                    port,
                };
                if !ports.iter().any(|q| q.id() == p.id()) {
                    ports.push(p);
                }
            }
            _ => {}
        }
    }
    ports
}

/// The order of the ports view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PortSort {
    #[default]
    Port,
    Mem,
    Name,
}

impl PortSort {
    pub const ALL: [PortSort; 3] = [PortSort::Port, PortSort::Mem, PortSort::Name];
}

/// The ports matching `filter` (the start of the port, part of the process name or of the
/// address, any case), in `sort`'s order: ascending by port or name, the largest memory first;
/// ties by port, then protocol. `mem` gives a process's memory.
pub fn rows<'a>(ports: &'a [Port], filter: &str, sort: PortSort, mem: impl Fn(u32) -> u64) -> Vec<&'a Port> {
    let needle = filter.trim().to_lowercase();
    let mut out: Vec<&Port> = ports
        .iter()
        .filter(|p| {
            needle.is_empty()
                || p.port.to_string().starts_with(&needle)
                || p.name.to_lowercase().contains(&needle)
                || p.addr.to_lowercase().contains(&needle)
        })
        .collect();
    out.sort_by(|a, b| {
        let by = match sort {
            PortSort::Port => std::cmp::Ordering::Equal,
            PortSort::Mem => mem(b.pid).cmp(&mem(a.pid)),
            PortSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        by.then(a.port.cmp(&b.port)).then(a.proto.cmp(&b.proto))
    });
    out
}

/// What a listing gives: the ports, or why there are none.
pub type Listing = Result<Vec<Port>, String>;

/// The UI side of the listing thread; dropping it stops the thread at its next tick.
pub struct Scanner {
    listings: Receiver<Listing>,
    _stop: Sender<()>,
}

impl Scanner {
    /// Lists the ports now and every [`PERIOD`]; `wake` is called when a listing is ready.
    pub fn start(wake: Waker) -> std::io::Result<Self> {
        let (stop, stopped) = channel::<()>();
        let (tx, listings) = channel();
        std::thread::Builder::new().name("ports".into()).spawn(move || {
            loop {
                if tx.send(list()).is_err() {
                    return;
                }
                wake();
                match stopped.recv_timeout(PERIOD) {
                    Err(RecvTimeoutError::Timeout) => {}
                    _ => return,
                }
            }
        })?;
        Ok(Scanner { listings, _stop: stop })
    }

    /// The latest listing, if a new one arrived.
    pub fn latest(&self) -> Option<Listing> {
        self.listings.try_iter().last()
    }
}

/// Where `lsof` is on macOS, then wherever the path finds it.
const LSOF: &[&str] = &["/usr/sbin/lsof", "lsof"];

/// The listening TCP ports and bound UDP ports.
fn list() -> Listing {
    let args = ["-nP", "-iTCP", "-sTCP:LISTEN", "-iUDP", "-FpcPn"];
    for lsof in LSOF {
        match Command::new(lsof).args(args).output() {
            // lsof exits with 1 when nothing matched, with nothing on stdout.
            Ok(out) => return Ok(parse(&String::from_utf8_lossy(&out.stdout))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("lsof failed: {e}")),
        }
    }
    Err("lsof is not available, so the ports cannot be listed.".into())
}

/// Ports for the snapshot scene and tests.
#[cfg(any(test, feature = "tooling"))]
pub fn fixture() -> Vec<Port> {
    let port = |pid, name: &str, proto, addr: &str, port| Port {
        pid,
        name: name.into(),
        proto,
        addr: addr.into(),
        port,
    };
    vec![
        port(4142, "node", Proto::Tcp, "*", 3000),
        port(4150, "esbuild", Proto::Tcp, "127.0.0.1", 5173),
        port(3820, "python3.12", Proto::Tcp, "*", 8000),
        port(820, "postgres", Proto::Tcp, "127.0.0.1", 5432),
        port(821, "redis-server", Proto::Tcp, "127.0.0.1", 6379),
        port(733, "ControlCenter", Proto::Tcp, "*", 7000),
        port(733, "ControlCenter", Proto::Tcp, "*", 5000),
        port(4190, "rustc", Proto::Udp, "127.0.0.1", 49_812),
        port(1077, "mDNSResponder", Proto::Udp, "*", 5353),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const LSOF_OUT: &str = "p733\nf9\ncControlCenter\nPTCP\nn*:7000\nf10\nPTCP\nn*:7000\n\
        p4142\ncnode\nf23\nPTCP\nn127.0.0.1:3000\nf24\nPTCP\nn[::1]:3000\n\
        p1077\ncmDNSResponder\nf5\nPUDP\nn*:5353\nf6\nPUDP\nn10.0.0.4:52100->17.1.1.1:443\n\
        p9\ncodd\nf1\nPSCTP\nn*:9\nf2\nPTCP\nn*:notaport\n";

    #[test]
    fn lsof_output_parses_into_ports() {
        let ports = parse(LSOF_OUT);
        let ids: Vec<(u32, &str, Proto, &str, u16)> = ports
            .iter()
            .map(|p| (p.pid, p.name.as_str(), p.proto, p.addr.as_str(), p.port))
            .collect();
        assert_eq!(
            ids,
            [
                (733, "ControlCenter", Proto::Tcp, "*", 7000),
                (4142, "node", Proto::Tcp, "127.0.0.1", 3000),
                (1077, "mDNSResponder", Proto::Udp, "*", 5353),
            ],
            "duplicates, connected sockets, other protocols and bad ports are left out"
        );
        assert!(parse("").is_empty());
        assert_eq!(ports[1].url(), "http://localhost:3000");
        assert!(ports[1].web() && !ports[2].web());
    }

    #[test]
    fn ports_filter_by_port_name_or_address() {
        let all = fixture();
        let none = |_| 0;
        let ports = |rows: Vec<&Port>| rows.iter().map(|p| p.port).collect::<Vec<_>>();
        assert_eq!(ports(rows(&all, "50", PortSort::Port, none)), [5000]);
        assert_eq!(ports(rows(&all, "POST", PortSort::Port, none)), [5432]);
        assert_eq!(
            ports(rows(&all, "127.0", PortSort::Port, none)),
            [5173, 5432, 6379, 49_812]
        );
        assert!(rows(&all, "nothing", PortSort::Port, none).is_empty());
    }

    #[test]
    fn ports_sort_by_port_memory_or_name() {
        let all = fixture();
        let mem = |pid: u32| u64::from(pid);
        let ports = |rows: Vec<&Port>| rows.iter().map(|p| p.port).collect::<Vec<_>>();
        assert_eq!(
            ports(rows(&all, "", PortSort::Port, mem)),
            [3000, 5000, 5173, 5353, 5432, 6379, 7000, 8000, 49_812]
        );
        assert_eq!(
            ports(rows(&all, "", PortSort::Mem, mem)),
            [49_812, 5173, 3000, 8000, 5353, 6379, 5432, 5000, 7000]
        );
        assert_eq!(ports(rows(&all, "", PortSort::Name, mem))[..2], [5000, 7000]);
    }
}
