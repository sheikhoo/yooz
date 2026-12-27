//! Process CPU and RSS sampling for Core and child JVMs.

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// Sampled resource usage for one process.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProcessUsage {
    /// CPU usage percentage reported by the OS.
    pub cpu_percent: f32,
    /// Resident set size in bytes.
    pub rss_bytes: u64,
}

/// Read CPU and RSS for the given PIDs. Missing processes return `None`.
pub fn sample_processes(pids: &[u32]) -> Vec<Option<ProcessUsage>> {
    if pids.is_empty() {
        return Vec::new();
    }
    let Ok(mut system) = System::new() else {
        return pids.iter().map(|_| None).collect();
    };
    let converted: Vec<Pid> = pids.iter().copied().map(Pid::from_u32).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&converted),
        true,
        ProcessRefreshKind::nothing().with_cpu().with_memory(),
    );
    converted
        .iter()
        .map(|pid| {
            system.process(*pid).map(|process| ProcessUsage {
                cpu_percent: process.cpu_usage(),
                rss_bytes: process.memory(),
            })
        })
        .collect()
}

/// Sample the current YOOZ process.
pub fn sample_current() -> Option<ProcessUsage> {
    sample_processes(&[std::process::id()])
        .into_iter()
        .next()
        .flatten()
}
