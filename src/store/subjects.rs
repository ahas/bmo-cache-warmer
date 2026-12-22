//! Subjects, with their switches and pauses.

use sea_orm::{ConnectionTrait, DbErr, QueryResult};

use super::consumers::consumer_exists;
use super::{Paging, Rows, Store, StoreError, paged, statement};

/// A pause as it is kept: when it was set and when it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pause {
  pub at: i64,
  pub until: i64,
}

impl Pause {
  /// Whether the pause still stands at `now`.
  pub fn stands(self, now: i64) -> bool {
    now < self.until
  }
}

/// A subject of a consumer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
  pub id: i64,
  pub consumer: String,
  pub name: String,
  pub switch: Option<bool>,
  /// Its pause, as kept; it may have run out.
  pub pause: Option<Pause>,
  /// How many targets name it.
  pub targets: i64,
}

/// What a change of a subject sets: each field given sets its part, `None` inside unsetting it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SubjectChange {
  pub switch: Option<Option<bool>>,
  pub pause: Option<Option<Pause>>,
}

/// A subject's columns and how many targets name it.
const SUBJECTS: &str = r#"
  SELECT s."id", s."consumer", s."name", s."switch", s."paused_at", s."paused_until",
         (SELECT COUNT(*) FROM "targets" t WHERE t."consumer" = s."consumer" AND t."subject" = s."name") AS "targets"
  FROM "subjects" s
"#;

pub(super) fn pause_of(row: &QueryResult) -> Result<Option<Pause>, DbErr> {
  Ok(
    match (
      row.try_get::<Option<i64>>("", "paused_at")?,
      row.try_get::<Option<i64>>("", "paused_until")?,
    ) {
      (Some(at), Some(until)) => Some(Pause { at, until }),
      _ => None,
    },
  )
}

fn subject_of(row: &QueryResult) -> Result<Subject, DbErr> {
  Ok(Subject {
    id: row.try_get("", "id")?,
    consumer: row.try_get("", "consumer")?,
    name: row.try_get("", "name")?,
    switch: row.try_get("", "switch")?,
    pause: pause_of(row)?,
    targets: row.try_get("", "targets")?,
  })
}

/// Makes a subject where none stands yet.
pub(super) async fn ensure_subject(
  db: &impl ConnectionTrait,
  consumer: &str,
  subject: &str,
) -> Result<(), DbErr> {
  db.execute(statement(
    r#"INSERT INTO "subjects" ("consumer", "name") VALUES (?1, ?2) ON CONFLICT DO NOTHING"#,
    [consumer.into(), subject.into()],
  ))
  .await
  .map(drop)
}

async fn find_subject(
  db: &impl ConnectionTrait,
  consumer: &str,
  subject: &str,
) -> Result<Option<Subject>, DbErr> {
  let sql = format!(r#"{SUBJECTS} WHERE s."consumer" = ?1 AND s."name" = ?2"#);
  let row = db.query_one(statement(&sql, [consumer.into(), subject.into()])).await?;

  row.as_ref().map(subject_of).transpose()
}

impl Store {
  /// A page of a consumer's subjects by id.
  pub async fn subjects(&self, consumer: &str, paging: Paging) -> Result<Rows<Subject>, StoreError> {
    if !consumer_exists(&self.db, consumer).await? {
      return Err(StoreError::UnknownConsumer);
    }
    let sql = format!(r#"{SUBJECTS} WHERE s."consumer" = ?1 AND s."id" > ?2 ORDER BY s."id" LIMIT ?3"#);
    let rows = self
      .db
      .query_all(statement(
        &sql,
        [consumer.into(), paging.after.into(), (i64::from(paging.limit) + 1).into()],
      ))
      .await?;
    let items = rows.iter().map(subject_of).collect::<Result<_, _>>()?;

    Ok(paged(items, paging.limit))
  }

  /// One subject; none when there is no such subject.
  pub async fn subject(&self, consumer: &str, subject: &str) -> Result<Option<Subject>, StoreError> {
    Ok(find_subject(&self.db, consumer, subject).await?)
  }

  /// Sets a subject's switch or pause as `change` says; the subject is made where none stands.
  pub async fn change_subject(
    &self,
    consumer: &str,
    subject: &str,
    change: SubjectChange,
  ) -> Result<Subject, StoreError> {
    let txn = self.transaction().await?;
    if !consumer_exists(&txn, consumer).await? {
      return Err(StoreError::UnknownConsumer);
    }
    ensure_subject(&txn, consumer, subject).await?;
    if let Some(switch) = change.switch {
      txn
        .execute(statement(
          r#"UPDATE "subjects" SET "switch" = ?3 WHERE "consumer" = ?1 AND "name" = ?2"#,
          [consumer.into(), subject.into(), switch.into()],
        ))
        .await?;
    }
    if let Some(pause) = change.pause {
      txn
        .execute(statement(
          r#"UPDATE "subjects" SET "paused_at" = ?3, "paused_until" = ?4 WHERE "consumer" = ?1 AND "name" = ?2"#,
          [
            consumer.into(),
            subject.into(),
            pause.map(|pause| pause.at).into(),
            pause.map(|pause| pause.until).into(),
          ],
        ))
        .await?;
    }
    let answer = find_subject(&txn, consumer, subject)
      .await?
      .ok_or_else(|| DbErr::RecordNotFound(format!("the subject {subject}")))?;
    txn.commit().await?;
    Ok(answer)
  }
}
