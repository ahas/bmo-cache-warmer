//! The round: whether it runs, and its interval.

use sea_orm::{ConnectionTrait, DbErr};

use super::{Store, StoreError, statement};

/// The round as it is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Round {
  pub stopped: bool,
  /// The interval set; none while the policy's tick stands.
  pub interval_ms: Option<i64>,
}

/// What a change of the round sets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RoundChange {
  pub stopped: Option<bool>,
  pub interval_ms: Option<Option<i64>>,
}

impl Store {
  /// The round as it is kept.
  pub async fn round(&self) -> Result<Round, StoreError> {
    let row = self
      .db
      .query_one(statement(r#"SELECT "stopped", "interval_ms" FROM "round" WHERE "only" = 1"#, []))
      .await?
      .ok_or_else(|| DbErr::RecordNotFound("the round".into()))?;

    Ok(Round {
      stopped: row.try_get("", "stopped")?,
      interval_ms: row.try_get("", "interval_ms")?,
    })
  }

  /// Whether the round is stopped.
  pub async fn round_stopped(&self) -> Result<bool, StoreError> {
    Ok(self.round().await?.stopped)
  }

  /// Changes the round as `change` says; the round as it then stands.
  pub async fn change_round(&self, change: RoundChange) -> Result<Round, StoreError> {
    let txn = self.transaction().await?;
    if let Some(stopped) = change.stopped {
      txn
        .execute(statement(r#"UPDATE "round" SET "stopped" = ?1 WHERE "only" = 1"#, [stopped.into()]))
        .await?;
    }
    if let Some(interval_ms) = change.interval_ms {
      txn
        .execute(statement(
          r#"UPDATE "round" SET "interval_ms" = ?1 WHERE "only" = 1"#,
          [interval_ms.into()],
        ))
        .await?;
    }
    txn.commit().await?;
    self.round().await
  }
}
