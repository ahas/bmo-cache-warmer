//! Consumers and their hooks.

use sea_orm::{ConnectionTrait, DbErr, QueryResult};

use super::{Paging, Rows, Store, StoreError, exists, paged, statement};

/// A consumer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Consumer {
  pub id: i64,
  pub name: String,
  pub url: String,
  pub created_at: i64,
}

fn consumer_of(row: &QueryResult) -> Result<Consumer, DbErr> {
  Ok(Consumer {
    id: row.try_get("", "id")?,
    name: row.try_get("", "name")?,
    url: row.try_get("", "url")?,
    created_at: row.try_get("", "created_at")?,
  })
}

pub(super) async fn consumer_exists(db: &impl ConnectionTrait, consumer: &str) -> Result<bool, DbErr> {
  exists(db, r#"SELECT 1 FROM "consumers" WHERE "name" = ?1"#, vec![consumer.into()]).await
}

impl Store {
  /// Registers a consumer at `now` or moves its hook; the consumer, and true when it is new.
  pub async fn put_consumer(
    &self,
    name: &str,
    url: &str,
    now: i64,
  ) -> Result<(Consumer, bool), StoreError> {
    let txn = self.transaction().await?;
    let new = !consumer_exists(&txn, name).await?;

    txn
      .execute(statement(
        r#"INSERT INTO "consumers" ("name", "url", "created_at") VALUES (?1, ?2, ?3)
           ON CONFLICT ("name") DO UPDATE SET "url" = excluded."url""#,
        [name.into(), url.into(), now.into()],
      ))
      .await?;
    let row = txn
      .query_one(statement(r#"SELECT * FROM "consumers" WHERE "name" = ?1"#, [name.into()]))
      .await?
      .ok_or(StoreError::UnknownConsumer)?;
    let consumer = consumer_of(&row)?;
    txn.commit().await?;
    Ok((consumer, new))
  }

  /// A page of consumers by id.
  pub async fn consumers(&self, paging: Paging) -> Result<Rows<Consumer>, StoreError> {
    let rows = self
      .db
      .query_all(statement(
        r#"SELECT * FROM "consumers" WHERE "id" > ?1 ORDER BY "id" LIMIT ?2"#,
        [paging.after.into(), (i64::from(paging.limit) + 1).into()],
      ))
      .await?;
    let items = rows.iter().map(consumer_of).collect::<Result<_, _>>()?;

    Ok(paged(items, paging.limit))
  }

  /// A consumer's hook URL; none when there is no such consumer.
  pub async fn hook_url(&self, consumer: &str) -> Result<Option<String>, StoreError> {
    let row = self
      .db
      .query_one(statement(r#"SELECT "url" FROM "consumers" WHERE "name" = ?1"#, [consumer.into()]))
      .await?;

    Ok(row.map(|row| row.try_get("", "url")).transpose()?)
  }
}
