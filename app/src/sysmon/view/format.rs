//! Bytes, CPU time and rates as the monitor writes them.

/// Bytes in GiB with one decimal, as `11.2G`.
pub fn gib(bytes: u64) -> String {
    format!("{:.1}G", bytes as f64 / f64::from(1u32 << 30))
}

/// Bytes in whole GiB, as `994G`.
pub(super) fn gib0(bytes: u64) -> String {
    format!("{}G", bytes >> 30)
}

/// Bytes in MiB, or GiB past a thousand.
pub fn mib(bytes: u64) -> String {
    let mib = bytes as f64 / f64::from(1u32 << 20);
    if mib >= 1000.0 {
        format!("{:.1}G", mib / 1024.0)
    } else {
        format!("{mib:.0}M")
    }
}

/// CPU time from milliseconds, as `0:42`, `12:31` or `3:12:40`.
pub fn cpu_time(ms: u64) -> String {
    let secs = ms / 1000;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A rate in bytes a second, in the largest unit that keeps it under a thousand.
pub fn per_second(rate: f64) -> String {
    let units = ["B/s", "KB/s", "MB/s", "GB/s"];
    let mut v = rate.max(0.0);
    let mut i = 0;
    while v >= 1000.0 && i < units.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{v:.0} {}", units[i])
    } else {
        format!("{v:.1} {}", units[i])
    }
}
