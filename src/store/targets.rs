//! Targets: their registrations, records and uses.

use sea_orm::{ConnectionTrait, DbErr, QueryResult};

use super::attempts::{Attempt, outcome_of};
use super::consumers::consumer_exists;
use super::groups::group_exists;
use super::subjects::{Pause, ensure_subject, pause_of};
use super::{Paging, Rows, Store, StoreError, exists, paged, statement};
use crate::schedule::{Candidate, Clocks, Group as PlannedGroup, Record, is_on};

/// What a registration declares, every value filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registration {
  pub kind: Option<String>,
  pub label: Option<String>,
  pub subject: String,
  pub rank: i64,
  /// Its clocks, a lifetime always declared.
  pub clocks: Clocks,
  /// The stretch the consumer keeps for its own reading of a ping, handed back in each; none where it
  /// declared none.
  pub ping_bound_ms: Option<i64>,
  pub group: Option<String>,
  pub warm_by_default: Option<bool>,
  /// The last use the consumer knows, taken only where later than the record's.
  pub last_used_at: Option<i64>,
}

/// A registered target with its record and its subject's switches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
  pub id: i64,
  pub consumer: String,
  pub name: String,
  pub kind: Option<String>,
  pub label: Option<String>,
  pub subject: String,
  pub rank: i64,
  /// The lifetime the row holds, which `clocks` states as its own.
  pub ttl_ms: i64,
  pub clocks: Clocks,
  pub ping_bound_ms: Option<i64>,
  /// The group it is in, with that group's limit.
  pub group: Option<PlannedGroup>,
  /// As registered; none where the registration said nothing.
  pub warm_by_default: Option<bool>,
  /// Its subject's switch; none while unset.
  pub switch: Option<bool>,
  /// Its subject's pause, as kept; it may have run out.
  pub pause: Option<Pause>,
  pub record: Record,
  pub last_attempt: Option<Attempt>,
}

impl Target {
  /// Whether it warms, given the policy's default for a registration that says nothing.
  pub fn on(&self, policy_default: bool) -> bool {
    is_on(self.switch, self.warm_by_default, policy_default)
  }

  /// Its subject's pause, where it stands at `now`.
  pub fn pause_at(&self, now: i64) -> Option<Pause> {
    self.pause.filter(|pause| pause.stands(now))
  }

  /// The target as a pass judges it at `now`.
  pub fn candidate(&self, policy_default: bool, now: i64) -> Candidate {
    Candidate {
      consumer: self.consumer.clone(),
      target: self.name.clone(),
      rank: self.rank,
      group: self.group.clone(),
      clocks: self.clocks.clone(),
      record: self.record.clone(),
      on: self.on(policy_default),
      paused: self.pause_at(now).is_some(),
    }
  }
}

/// A target's columns, its group's limit and its subject's switches.
const TARGETS: &str = r#"
  SELECT t."id", t."consumer", t."name", t."kind", t."label", t."subject", t."rank", t."idle_ms",
         t."lifetime_ms", t."margin_ms", t."ping_bound_ms", t."group", g."limit" AS "group_limit",
         t."warm_by_default", t."failure_touches", t."honours_idle_override", t."last_used_at",
         t."last_warmed_at", t."last_failed_at", t."attempt_at", t."attempt_outcome", t."attempt_code",
         t."attempt_reason", s."switch", s."paused_at", s."paused_until"
  FROM "targets" t
  JOIN "subjects" s ON s."consumer" = t."consumer" AND s."name" = t."subject"
  LEFT JOIN "groups" g ON g."consumer" = t."consumer" AND g."name" = t."group"
"#;

fn target_of(row: &QueryResult) -> Result<Target, DbErr> {
  let group = match row.try_get::<Option<String>>("", "group")? {
    Some(name) => {
      let stored = row.try_get::<i64>("", "group_limit")?;
      let limit = usize::try_from(stored).map_err(|_| {
        DbErr::Type(format!("the limit of group {name} reads {stored}, which is not a count"))
      })?;
      Some(PlannedGroup { name, limit })
    }
    None => None,
  };
  let ttl_ms: i64 = row.try_get("", "lifetime_ms")?;
  let last_attempt = match (
    row.try_get::<Option<i64>>("", "attempt_at")?,
    row.try_get::<Option<String>>("", "attempt_outcome")?,
  ) {
    (Some(at), Some(outcome)) => Some(Attempt {
      at,
      outcome: outcome_of(&outcome)?,
      code: row.try_get("", "attempt_code")?,
      reason: row.try_get("", "attempt_reason")?,
    }),
    _ => None,
  };

  Ok(Target {
    id: row.try_get("", "id")?,
    consumer: row.try_get("", "consumer")?,
    name: row.try_get("", "name")?,
    kind: row.try_get("", "kind")?,
    label: row.try_get("", "label")?,
    subject: row.try_get("", "subject")?,
    rank: row.try_get("", "rank")?,
    ttl_ms,
    clocks: Clocks {
      idle_ms: row.try_get("", "idle_ms")?,
      lifetime_ms: Some(ttl_ms),
      margin_ms: row.try_get("", "margin_ms")?,
      failure_touches: row.try_get("", "failure_touches")?,
      honours_idle_override: row.try_get("", "honours_idle_override")?,
    },
    ping_bound_ms: row.try_get("", "ping_bound_ms")?,
    group,
    warm_by_default: row.try_get("", "warm_by_default")?,
    switch: row.try_get("", "switch")?,
    pause: pause_of(row)?,
    record: Record {
      last_used_at: row.try_get("", "last_used_at")?,
      last_warmed_at: row.try_get("", "last_warmed_at")?,
      last_failed_at: row.try_get("", "last_failed_at")?,
    },
    last_attempt,
  })
}

impl Store {
  /// Registers a target or restates one, keeping its record and its id; true when it is new. Its subject is
  /// made where none stands.
  pub async fn put_target(
    &self,
    consumer: &str,
    target: &str,
    registration: &Registration,
  ) -> Result<bool, StoreError> {
    let txn = self.transaction().await?;
    if !consumer_exists(&txn, consumer).await? {
      return Err(StoreError::UnknownConsumer);
    }
    if let Some(group) = &registration.group
      && !group_exists(&txn, consumer, group).await?
    {
      return Err(StoreError::UnknownGroup);
    }
    let new = !exists(
      &txn,
      r#"SELECT 1 FROM "targets" WHERE "consumer" = ?1 AND "name" = ?2"#,
      vec![consumer.into(), target.into()],
    )
    .await?;
    ensure_subject(&txn, consumer, &registration.subject).await?;

    let clocks = &registration.clocks;
    let lifetime_ms = clocks.lifetime_ms.ok_or_else(|| {
      DbErr::Type(format!("the registration of target {consumer}/{target} states no lifetime"))
    })?;
    txn
      .execute(statement(
        r#"INSERT INTO "targets" ("consumer", "name", "kind", "label", "subject", "rank", "idle_ms",
             "lifetime_ms", "margin_ms", "ping_bound_ms", "group", "warm_by_default", "failure_touches",
             "honours_idle_override", "last_used_at")
           VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
           ON CONFLICT ("consumer", "name") DO UPDATE SET
             "kind" = excluded."kind", "label" = excluded."label", "subject" = excluded."subject",
             "rank" = excluded."rank", "idle_ms" = excluded."idle_ms", "lifetime_ms" = excluded."lifetime_ms",
             "margin_ms" = excluded."margin_ms", "ping_bound_ms" = excluded."ping_bound_ms",
             "group" = excluded."group", "warm_by_default" = excluded."warm_by_default",
             "failure_touches" = excluded."failure_touches",
             "honours_idle_override" = excluded."honours_idle_override",
             "last_used_at" = CASE
               WHEN "targets"."last_used_at" IS NULL OR excluded."last_used_at" > "targets"."last_used_at"
                 THEN COALESCE(excluded."last_used_at", "targets"."last_used_at")
               ELSE "targets"."last_used_at" END"#,
        [
          consumer.into(),
          target.into(),
          registration.kind.clone().into(),
          registration.label.clone().into(),
          registration.subject.as_str().into(),
          registration.rank.into(),
          clocks.idle_ms.into(),
          lifetime_ms.into(),
          clocks.margin_ms.into(),
          registration.ping_bound_ms.into(),
          registration.group.clone().into(),
          registration.warm_by_default.into(),
          clocks.failure_touches.into(),
          clocks.honours_idle_override.into(),
          registration.last_used_at.into(),
        ],
      ))
      .await?;
    txn.commit().await?;
    Ok(new)
  }

  /// Retires a target with its record and its attempts; its id, and its subject stays.
  pub async fn delete_target(&self, consumer: &str, target: &str) -> Result<i64, StoreError> {
    let row = self
      .db
      .query_one(statement(
        r#"DELETE FROM "targets" WHERE "consumer" = ?1 AND "name" = ?2 RETURNING "id""#,
        [consumer.into(), target.into()],
      ))
      .await?
      .ok_or(StoreError::UnknownTarget)?;

    Ok(row.try_get("", "id")?)
  }

  /// Records a use: the last use moves to `at` where that is later, and a pause on the subject set before
  /// `started_at` is lifted. The target's subject, and whether its pause was lifted.
  pub async fn report_use(
    &self,
    consumer: &str,
    target: &str,
    at: i64,
    started_at: i64,
  ) -> Result<(String, bool), StoreError> {
    let txn = self.transaction().await?;
    let row = txn
      .query_one(statement(
        r#"SELECT "subject" FROM "targets" WHERE "consumer" = ?1 AND "name" = ?2"#,
        [consumer.into(), target.into()],
      ))
      .await?
      .ok_or(StoreError::UnknownTarget)?;
    let subject: String = row.try_get("", "subject")?;

    txn
      .execute(statement(
        r#"UPDATE "targets" SET "last_used_at" = ?3
           WHERE "consumer" = ?1 AND "name" = ?2 AND ("last_used_at" IS NULL OR "last_used_at" < ?3)"#,
        [consumer.into(), target.into(), at.into()],
      ))
      .await?;
    let lifted = txn
      .execute(statement(
        r#"UPDATE "subjects" SET "paused_at" = NULL, "paused_until" = NULL
           WHERE "consumer" = ?1 AND "name" = ?2 AND "paused_at" < ?3"#,
        [consumer.into(), subject.as_str().into(), started_at.into()],
      ))
      .await?
      .rows_affected()
      > 0;
    txn.commit().await?;
    Ok((subject, lifted))
  }

  /// Every target, in no order; the pass orders them by its plan.
  pub async fn all_targets(&self) -> Result<Vec<Target>, StoreError> {
    let rows = self.db.query_all(statement(TARGETS, [])).await?;

    Ok(rows.iter().map(target_of).collect::<Result<_, _>>()?)
  }

  /// A page of targets by id; `consumer` and `subject` narrow it.
  pub async fn targets(
    &self,
    consumer: Option<&str>,
    subject: Option<&str>,
    paging: Paging,
  ) -> Result<Rows<Target>, StoreError> {
    let sql = format!(
      r#"{TARGETS} WHERE (?1 IS NULL OR t."consumer" = ?1) AND (?2 IS NULL OR t."subject" = ?2) AND t."id" > ?3
         ORDER BY t."id" LIMIT ?4"#
    );
    let rows = self
      .db
      .query_all(statement(
        &sql,
        [
          consumer.map(str::to_owned).into(),
          subject.map(str::to_owned).into(),
          paging.after.into(),
          (i64::from(paging.limit) + 1).into(),
        ],
      ))
      .await?;
    let items = rows.iter().map(target_of).collect::<Result<_, _>>()?;

    Ok(paged(items, paging.limit))
  }

  /// One target; none when there is no such target.
  pub async fn target(&self, consumer: &str, target: &str) -> Result<Option<Target>, StoreError> {
    let sql = format!(r#"{TARGETS} WHERE t."consumer" = ?1 AND t."name" = ?2"#);
    let row = self.db.query_one(statement(&sql, [consumer.into(), target.into()])).await?;

    Ok(row.as_ref().map(target_of).transpose()?)
  }
}
