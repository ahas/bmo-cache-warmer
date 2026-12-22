//! What each attempt answered, on its target and in the attempt log.

use schemars::JsonSchema;
use sea_orm::{ConnectionTrait, DbErr, QueryResult};
use serde::{Deserialize, Serialize};

use super::{Store, StoreError, statement};

/// What an attempt answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
  Warmed,
  Busy,
  Skipped,
  Failed,
}

impl Outcome {
  pub fn as_str(self) -> &'static str {
    match self {
      Self::Warmed => "warmed",
      Self::Busy => "busy",
      Self::Skipped => "skipped",
      Self::Failed => "failed",
    }
  }

  pub fn parse(word: &str) -> Option<Self> {
    [Self::Warmed, Self::Busy, Self::Skipped, Self::Failed]
      .into_iter()
      .find(|outcome| outcome.as_str() == word)
  }
}

/// One attempt: when it ended, what it answered, and the code and reason it carried.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
  pub at: i64,
  pub outcome: Outcome,
  pub code: Option<String>,
  pub reason: Option<String>,
}

pub(super) fn outcome_of(word: &str) -> Result<Outcome, DbErr> {
  Outcome::parse(word).ok_or_else(|| DbErr::Type(format!("an attempt's outcome reads {word}")))
}

impl Store {
  /// Records an attempt on a target: its last attempt, the log, and the last warmed or failed time its
  /// outcome moves. A target retired while it was pinged records nothing; false then.
  pub async fn record_attempt(
    &self,
    consumer: &str,
    target: &str,
    attempt: &Attempt,
  ) -> Result<bool, StoreError> {
    let txn = self.transaction().await?;
    let warmed = (attempt.outcome == Outcome::Warmed).then_some(attempt.at);
    let failed = (attempt.outcome == Outcome::Failed).then_some(attempt.at);
    let updated = txn
      .execute(statement(
        r#"UPDATE "targets" SET "attempt_at" = ?3, "attempt_outcome" = ?4, "attempt_code" = ?5,
             "attempt_reason" = ?6, "last_warmed_at" = COALESCE(?7, "last_warmed_at"),
             "last_failed_at" = COALESCE(?8, "last_failed_at")
           WHERE "consumer" = ?1 AND "name" = ?2"#,
        [
          consumer.into(),
          target.into(),
          attempt.at.into(),
          attempt.outcome.as_str().into(),
          attempt.code.clone().into(),
          attempt.reason.clone().into(),
          warmed.into(),
          failed.into(),
        ],
      ))
      .await?;
    if updated.rows_affected() == 0 {
      return Ok(false);
    }
    txn
      .execute(statement(
        r#"INSERT INTO "attempts" ("consumer", "target", "at", "outcome", "code", "reason")
           VALUES (?1, ?2, ?3, ?4, ?5, ?6)"#,
        [
          consumer.into(),
          target.into(),
          attempt.at.into(),
          attempt.outcome.as_str().into(),
          attempt.code.clone().into(),
          attempt.reason.clone().into(),
        ],
      ))
      .await?;
    txn.commit().await?;
    Ok(true)
  }

  /// A target's attempts in the log, oldest first.
  pub async fn attempts(&self, consumer: &str, target: &str) -> Result<Vec<Attempt>, StoreError> {
    let rows = self
      .db
      .query_all(statement(
        r#"SELECT "at", "outcome", "code", "reason" FROM "attempts"
           WHERE "consumer" = ?1 AND "target" = ?2 ORDER BY "id""#,
        [consumer.into(), target.into()],
      ))
      .await?;

    let attempt = |row: &QueryResult| -> Result<Attempt, DbErr> {
      let outcome: String = row.try_get("", "outcome")?;
      Ok(Attempt {
        at: row.try_get("", "at")?,
        outcome: outcome_of(&outcome)?,
        code: row.try_get("", "code")?,
        reason: row.try_get("", "reason")?,
      })
    };
    Ok(rows.iter().map(attempt).collect::<Result<_, _>>()?)
  }

  /// Removes the log's attempts from before `before`; how many went.
  pub async fn prune_attempts(&self, before: i64) -> Result<u64, StoreError> {
    let gone = self
      .db
      .execute(statement(r#"DELETE FROM "attempts" WHERE "at" < ?1"#, [before.into()]))
      .await?;

    Ok(gone.rows_affected())
  }
}
