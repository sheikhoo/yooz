//! Bounded in-process event bus for SSE subscribers.

use tokio::sync::broadcast;

use crate::models::EventResource;

const EVENT_BUS_CAPACITY: usize = 256;

/// Broadcasts management events to SSE clients.
#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<EventResource>,
}

impl EventBus {
    /// Create an empty event bus.
    pub fn new() -> Self {
        let (sender, _) = broadcast::channel(EVENT_BUS_CAPACITY);
        Self { sender }
    }

    /// Publish an event. Slow subscribers may miss events.
    pub fn publish(&self, event: EventResource) {
        let _ = self.sender.send(event);
    }

    /// Subscribe to future events.
    pub fn subscribe(&self) -> broadcast::Receiver<EventResource> {
        self.sender.subscribe()
    }
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}
