//! Показатели процесса измерителя из procfs.

use std::time::Duration;

/// Текущий и пиковый RSS, МиБ.
pub fn memory() -> Option<(u64, u64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let field = |name: &str| -> Option<u64> {
        let line = status.lines().find_map(|line| line.strip_prefix(name))?;
        let kibibytes = line.trim().trim_end_matches(" kB").parse::<u64>().ok()?;
        Some(kibibytes / 1024)
    };
    Some((field("VmRSS:")?, field("VmHWM:")?))
}

/// Время процессора, потраченное процессом.
pub fn processor() -> Option<Duration> {
    let status = std::fs::read_to_string("/proc/self/schedstat").ok();
    // `schedstat` относится к одному потоку, поэтому потоки складываются.
    let threads = std::fs::read_dir("/proc/self/task").ok()?;
    status?;
    let total = threads.flatten().filter_map(|thread| {
        let text = std::fs::read_to_string(thread.path().join("schedstat")).ok()?;
        text.split(' ').next()?.parse::<u64>().ok()
    });
    Some(Duration::from_nanos(total.sum()))
}
