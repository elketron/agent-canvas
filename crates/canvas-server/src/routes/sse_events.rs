//! `GET /api/events` — Server-Sent Events stream for live canvas updates.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::Stream;
use tokio::sync::broadcast;

use crate::events::ServerEvent;
use crate::state::CanvasAppState;

/// Endpoint: `GET /api/events`.
pub async fn endpoint(
    State(state): State<CanvasAppState>,
) -> Sse<impl Stream<Item = Result<SseEvent, Infallible>>> {
    let mut rx = state.events_tx.subscribe();
    let boot_id = state.boot_id.clone();

    let stream = async_stream::stream! {
        let hello = ServerEvent::Hello { boot_id };
        if let Ok(data) = serde_json::to_string(&hello) {
            yield Ok(SseEvent::default().data(data));
        }
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(data) = serde_json::to_string(&ev) {
                        yield Ok(SseEvent::default().data(data));
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };

    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(20))
            .text("ping"),
    )
}
