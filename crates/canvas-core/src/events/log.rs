//! Ring-buffered UI event log persisted to `data/ui-events.json`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde_json::Value;

use super::EventQuery;
use crate::model::UiEvent;

const MAX_EVENTS: usize = 500;
const MAX_TYPE: usize = 120;
const MAX_PAYLOAD: usize = 32 * 1024;

/// Ring-buffered UI event log backed by a JSON file.
#[derive(Debug)]
pub struct EventLog {
    file: PathBuf,
    events: Vec<UiEvent>,
    next_id: u64,
}

impl EventLog {
    /// Open or initialize an event log at `file`. Missing or unreadable files start empty.
    #[must_use]
    pub fn open(file: impl Into<PathBuf>) -> Self {
        let file = file.into();
        let mut events: Vec<UiEvent> = Vec::new();
        let mut next_id = 1_u64;

        if let Ok(text) = std::fs::read_to_string(&file)
            && let Ok(parsed) = serde_json::from_str::<Vec<Value>>(&text)
        {
            for item in parsed {
                if let Ok(ev) = serde_json::from_value::<UiEvent>(item) {
                    next_id = next_id.max(ev.id.saturating_add(1));
                    events.push(ev);
                }
            }
        }

        Self {
            file,
            events,
            next_id,
        }
    }

    /// Path to the persisted log file.
    #[must_use]
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Record a new UI event and persist the log.
    pub fn record_event(
        &mut self,
        canvas_id: impl Into<String>,
        node_id: impl Into<String>,
        kind: &str,
        payload: Value,
    ) -> UiEvent {
        let truncated_kind: String = kind.chars().take(MAX_TYPE).collect();
        let kind = if truncated_kind.is_empty() {
            "event".to_owned()
        } else {
            truncated_kind
        };

        let data = match serde_json::to_string(&payload) {
            Ok(json) if json.len() > MAX_PAYLOAD => {
                let preview: String = json.chars().take(MAX_PAYLOAD).collect();
                serde_json::json!({ "truncated": true, "preview": preview })
            }
            Ok(_) => payload,
            Err(_) => Value::Null,
        };

        let ev = UiEvent {
            id: self.next_id,
            at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            canvas_id: canvas_id.into(),
            node_id: node_id.into(),
            kind,
            payload: data,
        };
        self.next_id = self.next_id.saturating_add(1);
        self.events.push(ev.clone());
        if self.events.len() > MAX_EVENTS {
            let excess = self.events.len() - MAX_EVENTS;
            self.events.drain(..excess);
        }
        self.persist();
        ev
    }

    /// Query events matching `query`, oldest first.
    pub fn list_events(&mut self, query: EventQuery<'_>) -> Vec<UiEvent> {
        let mut out: Vec<UiEvent> = self
            .events
            .iter()
            .filter(|e| {
                query.canvas_id.is_none_or(|cid| e.canvas_id == cid)
                    && query.node_id.is_none_or(|nid| e.node_id == nid)
                    && query.since.is_none_or(|since| e.id > since)
            })
            .cloned()
            .collect();

        let limit = query.limit.unwrap_or(50).clamp(1, 200);
        if out.len() > limit {
            out = out.split_off(out.len() - limit);
        }

        if query.clear && !out.is_empty() {
            let ids: HashSet<u64> = out.iter().map(|e| e.id).collect();
            self.events.retain(|e| !ids.contains(&e.id));
            self.persist();
        }
        out
    }

    /// Drop events belonging to a deleted node. Returns how many were removed.
    pub fn remove_node_events(&mut self, node_id: &str) -> usize {
        let before = self.events.len();
        self.events.retain(|e| e.node_id != node_id);
        let removed = before - self.events.len();
        if removed > 0 {
            self.persist();
        }
        removed
    }

    fn persist(&self) {
        if let Some(parent) = self.file.parent()
            && let Err(error) = std::fs::create_dir_all(parent)
        {
            tracing::error!(path = %self.file.display(), %error, "could not create ui-events directory");
            return;
        }
        match serde_json::to_string(&self.events) {
            Ok(text) => {
                if let Err(error) = std::fs::write(&self.file, text) {
                    tracing::error!(path = %self.file.display(), %error, "could not persist ui events");
                }
            }
            Err(error) => {
                tracing::error!(%error, "could not serialize ui events");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{EventLog, EventQuery};

    #[test]
    fn records_filters_clears_and_reloads() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("ui-events.json");
        {
            let mut log = EventLog::open(&file);
            let e1 = log.record_event("c1", "n1", "click", json!({"ok": true}));
            let e2 = log.record_event("c1", "n2", "submit", json!({"plan": "pro"}));
            assert_eq!(e1.id, 1);
            assert_eq!(e2.id, 2);

            let since = log.list_events(EventQuery {
                since: Some(1),
                ..Default::default()
            });
            assert_eq!(since.len(), 1);
            assert_eq!(since[0].id, 2);

            let cleared = log.list_events(EventQuery {
                node_id: Some("n1"),
                clear: true,
                ..Default::default()
            });
            assert_eq!(cleared.len(), 1);
        }

        let mut reloaded = EventLog::open(&file);
        let rest = reloaded.list_events(EventQuery::default());
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].id, 2);
        let next = reloaded.record_event("c1", "n2", "again", json!(null));
        assert_eq!(next.id, 3);
    }
}
