//! Bounded in-memory request metrics for the application listener.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LATENCY_BUCKETS_MS: [u64; 8] = [5, 10, 25, 50, 100, 250, 500, 1000];
const MAX_HISTORY: usize = 120;

/// Shared application-plane metrics. Cardinality stays bounded.
#[derive(Clone, Default)]
pub struct RequestMetrics {
    inner: Arc<MetricsInner>,
}

#[derive(Default)]
struct MetricsInner {
    requests: AtomicU64,
    errors: AtomicU64,
    active_connections: AtomicU64,
    latency_ms_sum: AtomicU64,
    buckets: [AtomicU64; 8],
    started: Mutex<Option<Instant>>,
    history: Mutex<Vec<MetricsSample>>,
}

/// Point-in-time request metrics snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricsSnapshot {
    /// Total completed requests.
    pub request_count: u64,
    /// Requests with status >= 500 or gateway failures.
    pub error_count: u64,
    /// Currently open application connections.
    pub active_connections: u64,
    /// Average latency in milliseconds since process start.
    pub average_latency_ms: f64,
    /// Approximate P95 latency from bounded buckets.
    pub p95_latency_ms: u64,
    /// Requests per second since process start.
    pub requests_per_second: f64,
    /// Error ratio in `[0, 1]`.
    pub error_rate: f64,
}

/// Retained metrics sample.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricsSample {
    /// Sample timestamp offset in seconds from collector start.
    pub elapsed_seconds: u64,
    /// Snapshot at sample time.
    pub snapshot: MetricsSnapshot,
}

impl RequestMetrics {
    /// Create an empty metrics registry.
    pub fn new() -> Self {
        let metrics = Self::default();
        *metrics
            .inner
            .started
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Instant::now());
        metrics
    }

    /// Record one completed request.
    pub fn record(&self, status: u16, elapsed: Duration) {
        self.inner.requests.fetch_add(1, Ordering::Relaxed);
        if status >= 500 {
            self.inner.errors.fetch_add(1, Ordering::Relaxed);
        }
        let millis = elapsed.as_millis() as u64;
        self.inner
            .latency_ms_sum
            .fetch_add(millis, Ordering::Relaxed);
        let index = LATENCY_BUCKETS_MS
            .iter()
            .position(|limit| millis <= *limit)
            .unwrap_or(LATENCY_BUCKETS_MS.len() - 1);
        self.inner.buckets[index].fetch_add(1, Ordering::Relaxed);
    }

    /// Increment active connections.
    pub fn connection_opened(&self) {
        self.inner
            .active_connections
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Decrement active connections.
    pub fn connection_closed(&self) {
        self.inner
            .active_connections
            .fetch_sub(1, Ordering::Relaxed);
    }

    /// Current snapshot.
    pub fn snapshot(&self) -> MetricsSnapshot {
        let request_count = self.inner.requests.load(Ordering::Relaxed);
        let error_count = self.inner.errors.load(Ordering::Relaxed);
        let latency_sum = self.inner.latency_ms_sum.load(Ordering::Relaxed);
        let elapsed = self
            .inner
            .started
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .map(|started| started.elapsed().as_secs_f64())
            .unwrap_or(0.0)
            .max(0.001);
        MetricsSnapshot {
            request_count,
            error_count,
            active_connections: self.inner.active_connections.load(Ordering::Relaxed),
            average_latency_ms: if request_count == 0 {
                0.0
            } else {
                latency_sum as f64 / request_count as f64
            },
            p95_latency_ms: self.approximate_p95(request_count),
            requests_per_second: request_count as f64 / elapsed,
            error_rate: if request_count == 0 {
                0.0
            } else {
                error_count as f64 / request_count as f64
            },
        }
    }

    /// Store a bounded history sample.
    pub fn retain_sample(&self) {
        let snapshot = self.snapshot();
        let elapsed_seconds = self
            .inner
            .started
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .map(|started| started.elapsed().as_secs())
            .unwrap_or(0);
        let mut history = self
            .inner
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        history.push(MetricsSample {
            elapsed_seconds,
            snapshot,
        });
        if history.len() > MAX_HISTORY {
            let overflow = history.len() - MAX_HISTORY;
            history.drain(0..overflow);
        }
    }

    /// Copy retained samples, oldest first.
    pub fn history(&self) -> Vec<MetricsSample> {
        self.inner
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn approximate_p95(&self, request_count: u64) -> u64 {
        if request_count == 0 {
            return 0;
        }
        let target = ((request_count as f64) * 0.95).ceil() as u64;
        let mut seen = 0;
        for (index, bucket) in self.inner.buckets.iter().enumerate() {
            seen += bucket.load(Ordering::Relaxed);
            if seen >= target {
                return LATENCY_BUCKETS_MS[index];
            }
        }
        *LATENCY_BUCKETS_MS.last().unwrap_or(&1000)
    }
}

#[cfg(test)]
mod tests {
    use super::RequestMetrics;
    use std::time::Duration;

    #[test]
    fn history_stays_bounded() {
        let metrics = RequestMetrics::new();
        for _ in 0..150 {
            metrics.record(200, Duration::from_millis(12));
            metrics.retain_sample();
        }
        assert_eq!(metrics.history().len(), 120);
        assert_eq!(metrics.snapshot().request_count, 150);
        assert!(metrics.snapshot().p95_latency_ms >= 10);
    }
}
