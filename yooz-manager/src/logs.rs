//! Bounded in-memory capture of child process output.

use std::collections::VecDeque;

const MAX_LOG_LINES: usize = 500;
const MAX_LOG_BYTES: usize = 64 * 1024;

/// Bounded ring of recent application log lines.
#[derive(Debug, Clone, Default)]
pub struct LogBuffer {
    lines: VecDeque<String>,
    bytes: usize,
}

impl LogBuffer {
    /// Append one line and drop the oldest data when limits are exceeded.
    pub fn push(&mut self, line: String) {
        self.bytes = self.bytes.saturating_add(line.len());
        self.lines.push_back(line);
        while self.lines.len() > MAX_LOG_LINES || self.bytes > MAX_LOG_BYTES {
            if let Some(removed) = self.lines.pop_front() {
                self.bytes = self.bytes.saturating_sub(removed.len());
            } else {
                break;
            }
        }
    }

    /// Return a snapshot of retained lines.
    pub fn snapshot(&self) -> Vec<String> {
        self.lines.iter().cloned().collect()
    }
}
