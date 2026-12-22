//! The event window.

use sea_orm::{ConnectionTrait, DbErr, QueryResult};

use super::{Rows, Store, StoreError, paged, statement};

/// One event in the window, its member read back from the JSON text it is kept as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEvent {
  pub id: i64,
  pub kind: String,
  pub at: i64,
  pub data: serde_json::Value,
}

fn event_of(row: &QueryResult) -> Result<StoredEvent, DbErr> {
  let id: i64 = row.try_get("", "id")?;
  let text: String = row.try_get("", "data")?;
  let data = serde_json::from_str(&text)
    .map_err(|why| DbErr::Type(format!("the data of event {id} does not read as JSON: {why}")))?;

  Ok(StoredEvent {
    id,
    kind: row.try_get("", "kind")?,
    at: row.try_get("", "at")?,
    data,
  })
}

impl Store {
  /// Keeps an event in the window; its number.
  pub async fn append_event(&self, kind: &str, at: i64, data: &str) -> Result<i64, StoreError> {
    let row = self
      .db
      .query_one(statement(
        r#"INSERT INTO "events" ("kind", "at", "data") VALUES (?1, ?2, ?3) RETURNING "id""#,
        [kind.into(), at.into(), data.into()],
      ))
      .await?
      .ok_or_else(|| DbErr::RecordNotFound("the event just kept".into()))?;

    Ok(row.try_get("", "id")?)
  }

  /// The number the next event will take: one past the highest ever given, whether or not it is still
  /// kept.
  pub async fn next_event_id(&self) -> Result<i64, StoreError> {
    let row = self
      .db
      .query_one(statement(
        r#"SELECT COALESCE((SELECT "seq" FROM "sqlite_sequence" WHERE "name" = 'events'), 0) + 1 AS "next""#,
        [],
      ))
      .await?
      .ok_or_else(|| DbErr::RecordNotFound("the event sequence".into()))?;

    Ok(row.try_get("", "next")?)
  }

  /// The first event still kept; the next number where none is.
  pub async fn first_kept_event(&self) -> Result<i64, StoreError> {
    let row = self.db.query_one(statement(r#"SELECT MIN("id") AS "first" FROM "events""#, [])).await?;

    match row.map(|row| row.try_get::<Option<i64>>("", "first")).transpose()?.flatten() {
      Some(first) => Ok(first),
      None => self.next_event_id().await,
    }
  }

  /// A page of the events past `after`, of the kinds named where any are.
  pub async fn events(
    &self,
    after: i64,
    kinds: &[String],
    limit: u32,
  ) -> Result<Rows<StoredEvent>, StoreError> {
    // The kinds go in as one comma-joined list, none of them holding a comma, and a kind matches where it
    // stands between two of its commas.
    let rows = self
      .db
      .query_all(statement(
        r#"SELECT "id", "kind", "at", "data" FROM "events"
           WHERE "id" > ?1 AND (?2 = '' OR instr(',' || ?2 || ',', ',' || "kind" || ',') > 0)
           ORDER BY "id" LIMIT ?3"#,
        [after.into(), kinds.join(",").into(), (i64::from(limit) + 1).into()],
      ))
      .await?;
    let items = rows.iter().map(event_of).collect::<Result<_, _>>()?;

    Ok(paged(items, limit))
  }

  /// Removes the window's events from before `before`; how many went.
  pub async fn prune_events(&self, before: i64) -> Result<u64, StoreError> {
    let gone = self
      .db
      .execute(statement(r#"DELETE FROM "events" WHERE "at" < ?1"#, [before.into()]))
      .await?;

    Ok(gone.rows_affected())
  }
}
