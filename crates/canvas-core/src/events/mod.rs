//! Event log for interactive canvas UIs.

pub mod log;

pub use log::EventLog;

/// Filter options for [`EventLog::list_events`].
#[derive(Debug, Clone, Copy, Default)]
pub struct EventQuery<'a> {
    /// Only return events from this canvas.
    pub canvas_id: Option<&'a str>,
    /// Only return events from this node.
    pub node_id: Option<&'a str>,
    /// Only return events with `id > since`.
    pub since: Option<u64>,
    /// Maximum number of events to return (clamped to `1..=200`, default 50).
    pub limit: Option<usize>,
    /// Remove the returned events from the log.
    pub clear: bool,
}
