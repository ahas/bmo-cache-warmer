//! The events (docs/api.md, "Events"): a page of the window, or the stream that follows it.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use futures_util::{Stream, StreamExt};

use super::refusal::Narrowed;
use super::{Answer, Refusal, Shared, answer, paging};
use crate::pass::Warmer;
use crate::store::StoredEvent;
use crate::wire::{self, EventQuery, PAGE_SIZE, Page};

/// How often the stream says it is still there.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

/// An event as the stream and the page carry it.
fn event_of(stored: StoredEvent) -> wire::Event {
  wire::Event {
    id: stored.id,
    kind: stored.kind,
    at: stored.at,
    data: stored.data,
  }
}

pub(super) async fn events(
  State(served): Shared,
  headers: HeaderMap,
  Narrowed(query): Narrowed<EventQuery>,
) -> Answer {
  let warmer = served.warmer.clone();
  let resumed = headers
    .get("last-event-id")
    .map(|value| value.to_str().ok().and_then(|value| value.trim().parse::<i64>().ok()))
    .map(|read| read.ok_or_else(|| Refusal::bad_request("The Last-Event-ID is not an event number.")))
    .transpose()?;
  let cursor = query.after.or(resumed);
  let kinds: Vec<String> = query
    .kinds
    .as_deref()
    .map(|kinds| {
      kinds
        .split(',')
        .map(str::trim)
        .filter(|kind| !kind.is_empty())
        .map(str::to_owned)
        .collect()
    })
    .unwrap_or_default();
  // A reader with no cursor starts at the window; one whose cursor stands before it has lost events.
  let first_kept = warmer.store().first_kept_event().await?;
  let after = cursor.unwrap_or(first_kept - 1);
  if after.saturating_add(1) < first_kept {
    return Err(Refusal::new(
      StatusCode::GONE,
      "gone",
      "The events past that number are no longer kept; read the collections again.",
    ));
  }

  let wants_page = headers
    .get(header::ACCEPT)
    .and_then(|value| value.to_str().ok())
    .is_some_and(|accept| accept.contains("application/json"));
  if wants_page {
    let page = paging(Some(after), query.limit)?;
    let rows = warmer.store().events(page.after, &kinds, page.limit).await?;
    return Ok(answer(StatusCode::OK, &Page::of(rows, event_of)));
  }

  Ok(
    Sse::new(stream(warmer, after, kinds))
      .keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
      .into_response(),
  )
}

/// What the stream holds between the events it sends.
struct Reading {
  warmer: Arc<Warmer>,
  after: i64,
  kinds: Vec<String>,
  ready: VecDeque<wire::Event>,
  published: tokio::sync::watch::Receiver<i64>,
}

/// The events past `after`, then each one as it is published, for as long as the reader stays and the
/// service does not stop; a reader resumes from the last number it read.
fn stream(
  warmer: Arc<Warmer>,
  after: i64,
  kinds: Vec<String>,
) -> impl Stream<Item = Result<SseEvent, Infallible>> {
  let published = warmer.published();
  let stopped = warmer.stop().begun();
  let reading = Reading {
    warmer,
    after,
    kinds,
    ready: VecDeque::new(),
    published,
  };

  futures_util::stream::unfold(reading, |mut reading| async move {
    loop {
      if let Some(event) = reading.ready.pop_front() {
        let sent = SseEvent::default()
          .id(event.id.to_string())
          .event(event.kind.clone())
          .json_data(&event)
          .unwrap_or_else(|_| SseEvent::default().comment("an event did not write"));
        return Some((Ok(sent), reading));
      }
      reading.published.borrow_and_update();
      match reading.warmer.store().events(reading.after, &reading.kinds, PAGE_SIZE).await {
        Ok(rows) if !rows.items.is_empty() => {
          reading.after = rows.items.last().map_or(reading.after, |last| last.id);
          reading.ready.extend(rows.items.into_iter().map(event_of));
        }
        // A store that cannot be read ends the stream; the reader resumes from the last number it read.
        Err(_) => return None,
        Ok(_) => reading.published.changed().await.ok()?,
      }
    }
  })
  .take_until(stopped)
}
