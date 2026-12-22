//! Groups, with the targets that name them.

use sea_orm::{ConnectionTrait, DbErr};

use super::consumers::consumer_exists;
use super::{Store, StoreError, exists, statement};

/// A group, with the targets that name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
  pub id: i64,
  pub consumer: String,
  pub name: String,
  pub limit: i64,
  pub target_names: Vec<String>,
}

pub(super) async fn group_exists(
  db: &impl ConnectionTrait,
  consumer: &str,
  group: &str,
) -> Result<bool, DbErr> {
  let key = vec![consumer.into(), group.into()];

  exists(db, r#"SELECT 1 FROM "groups" WHERE "consumer" = ?1 AND "name" = ?2"#, key).await
}

async fn one_group(db: &impl ConnectionTrait, consumer: &str, group: &str) -> Result<Group, DbErr> {
  let key = || [consumer.into(), group.into()];
  let row = db
    .query_one(statement(
      r#"SELECT "id", "limit" FROM "groups" WHERE "consumer" = ?1 AND "name" = ?2"#,
      key(),
    ))
    .await?
    .ok_or_else(|| DbErr::RecordNotFound(format!("the group {group}")))?;
  let names = db
    .query_all(statement(
      r#"SELECT "name" FROM "targets" WHERE "consumer" = ?1 AND "group" = ?2 ORDER BY "name""#,
      key(),
    ))
    .await?;

  Ok(Group {
    id: row.try_get("", "id")?,
    consumer: consumer.to_owned(),
    name: group.to_owned(),
    limit: row.try_get("", "limit")?,
    target_names: names.iter().map(|row| row.try_get("", "name")).collect::<Result<_, _>>()?,
  })
}

impl Store {
  /// Declares a group or changes its limit; the group, and true when it is new.
  pub async fn put_group(
    &self,
    consumer: &str,
    group: &str,
    limit: i64,
  ) -> Result<(Group, bool), StoreError> {
    let txn = self.transaction().await?;
    if !consumer_exists(&txn, consumer).await? {
      return Err(StoreError::UnknownConsumer);
    }
    let new = !group_exists(&txn, consumer, group).await?;

    txn
      .execute(statement(
        r#"INSERT INTO "groups" ("consumer", "name", "limit") VALUES (?1, ?2, ?3)
           ON CONFLICT ("consumer", "name") DO UPDATE SET "limit" = excluded."limit""#,
        [consumer.into(), group.into(), limit.into()],
      ))
      .await?;
    let answer = one_group(&txn, consumer, group).await?;
    txn.commit().await?;
    Ok((answer, new))
  }

  /// Retires a group no target names.
  pub async fn delete_group(&self, consumer: &str, group: &str) -> Result<(), StoreError> {
    let txn = self.transaction().await?;
    let key = || vec![consumer.into(), group.into()];

    if !group_exists(&txn, consumer, group).await? {
      return Err(StoreError::UnknownGroup);
    }
    if exists(&txn, r#"SELECT 1 FROM "targets" WHERE "consumer" = ?1 AND "group" = ?2"#, key()).await? {
      return Err(StoreError::GroupInUse);
    }
    txn
      .execute(statement(r#"DELETE FROM "groups" WHERE "consumer" = ?1 AND "name" = ?2"#, key()))
      .await?;
    txn.commit().await?;
    Ok(())
  }
}
