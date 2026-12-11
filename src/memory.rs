//! How much memory the computer has, with the levels the window colours the model's use by.

use std::sync::OnceLock;

/// Shares of the computer's memory from which the model's use shows yellow, then red.
pub const YELLOW: f64 = 0.25;
pub const RED: f64 = 0.50;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Level {
    Green,
    Yellow,
    Red,
}

pub fn level(bytes: u64, total: u64) -> Level {
    let share = bytes as f64 / total.max(1) as f64;
    if share >= RED {
        Level::Red
    } else if share >= YELLOW {
        Level::Yellow
    } else {
        Level::Green
    }
}

/// `3.2 GB`, `512 MB`.
pub fn text(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1.0 { format!("{gb:.1} GB") } else { format!("{:.0} MB", bytes as f64 / 1e6) }
}

/// The memory of the computer, read once.
pub fn total() -> Option<u64> {
    static TOTAL: OnceLock<Option<u64>> = OnceLock::new();
    *TOTAL.get_or_init(read_total)
}

#[cfg(target_os = "macos")]
fn read_total() -> Option<u64> {
    let out = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(target_os = "linux")]
fn read_total() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = info.lines().find_map(|l| l.strip_prefix("MemTotal:"))?.trim().trim_end_matches("kB").trim().parse().ok()?;
    Some(kb * 1024)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn read_total() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_by_share_of_the_memory() {
        let total = 24_000_000_000;
        assert_eq!(level(3_200_000_000, total), Level::Green);
        assert_eq!(level(6_000_000_000, total), Level::Yellow);
        assert_eq!(level(12_000_000_000, total), Level::Red);
        assert_eq!(text(3_244_566_772), "3.2 GB");
        assert_eq!(text(512_000_000), "512 MB");
    }
}
