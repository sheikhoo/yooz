//! Best-effort JVM heap and thread sampling through `jcmd`.
//!
//! Collection runs only on the management plane, with a short timeout.
//! Missing tools or unparsable output stay unavailable. Values are never
//! invented as zero.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::time::timeout;

const JCMD_TIMEOUT: Duration = Duration::from_secs(2);

/// Optional JVM internals collected from a live process.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JvmInternals {
    /// Whether `jcmd` returned usable data.
    pub available: bool,
    /// Heap used bytes when `GC.heap_info` could be parsed.
    pub heap_used_bytes: Option<u64>,
    /// Heap committed bytes when `GC.heap_info` could be parsed.
    pub heap_committed_bytes: Option<u64>,
    /// Live thread count when `Thread.print` could be parsed.
    pub thread_count: Option<u64>,
}

/// Collect heap and thread metrics for `pid` using the JDK that owns `java`.
pub async fn sample_jvm_internals(java_executable: &Path, pid: u32) -> JvmInternals {
    let Some(jcmd) = jcmd_path(java_executable) else {
        return JvmInternals::default();
    };
    let heap = run_jcmd(&jcmd, pid, "GC.heap_info").await;
    let threads = run_jcmd(&jcmd, pid, "Thread.print").await;
    let (heap_used_bytes, heap_committed_bytes) =
        heap.as_deref().map(parse_heap_info).unwrap_or((None, None));
    let thread_count = threads.as_deref().and_then(parse_thread_count);
    JvmInternals {
        available: heap_used_bytes.is_some() || thread_count.is_some(),
        heap_used_bytes,
        heap_committed_bytes,
        thread_count,
    }
}

fn jcmd_path(java_executable: &Path) -> Option<PathBuf> {
    let bin = java_executable.parent()?;
    let candidate = bin.join(if cfg!(windows) { "jcmd.exe" } else { "jcmd" });
    candidate.is_file().then_some(candidate)
}

async fn run_jcmd(jcmd: &Path, pid: u32, command: &str) -> Option<String> {
    let child = Command::new(jcmd)
        .arg(pid.to_string())
        .arg(command)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .output();
    let output = timeout(JCMD_TIMEOUT, child).await.ok()?.ok()?;
    if !output.status.success() {
        return None;
    }
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&output.stderr).into_owned();
    }
    Some(text)
}

fn parse_heap_info(output: &str) -> (Option<u64>, Option<u64>) {
    let mut used = None;
    let mut committed = None;
    for line in output.lines() {
        let lower = line.to_ascii_lowercase();
        if !(lower.contains("heap") && lower.contains("used")) {
            continue;
        }
        if let Some(total) = kib_after(line, "total") {
            committed = Some(total.saturating_mul(1024));
        }
        if let Some(value) = kib_after(line, "used") {
            used = Some(value.saturating_mul(1024));
        }
        if used.is_some() {
            break;
        }
    }
    (used, committed)
}

fn kib_after(line: &str, label: &str) -> Option<u64> {
    let lower = line.to_ascii_lowercase();
    let index = lower.find(label)?;
    let rest = line[index + label.len()..].trim_start();
    let digits: String = rest
        .chars()
        .skip_while(|ch| !ch.is_ascii_digit())
        .take_while(|ch| ch.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

fn parse_thread_count(output: &str) -> Option<u64> {
    let count = output
        .lines()
        .filter(|line| line.starts_with('"') && line.contains(" nid="))
        .count() as u64;
    (count > 0).then_some(count)
}

#[cfg(test)]
mod tests {
    use super::{parse_heap_info, parse_thread_count};

    #[test]
    fn parses_g1_heap_info() {
        let (used, committed) = parse_heap_info(
            "garbage-first heap   total 262144K, used 12345K [0x00000000, 0x00000000)\n",
        );
        assert_eq!(used, Some(12345 * 1024));
        assert_eq!(committed, Some(262144 * 1024));
    }

    #[test]
    fn missing_heap_output_stays_unavailable() {
        assert_eq!(parse_heap_info("not a heap dump"), (None, None));
        assert_eq!(parse_thread_count("no threads"), None);
    }

    #[test]
    fn counts_thread_print_headers() {
        let output = "\"main\" #1 prio=5 os_prio=0 nid=0x1 runnable\n\"GC Thread\" #2 nid=0x2\n";
        assert_eq!(parse_thread_count(output), Some(2));
    }
}
