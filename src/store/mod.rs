//! What the warmer keeps between passes and restarts (docs/store.md): consumers, groups, subjects,
//! targets with their records, the attempt log, the event window and the round, in one SQLite file.
//! Every time it writes is handed in by the caller.

mod attempts;
mod consumers;
mod events;
mod groups;
mod round;
mod subjects;
mod targets;

use std::path::Path;
use std::time::Duration;

use sea_orm::{
  ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DbErr, RuntimeErr,
  SqlxSqliteConnector, Statement, TransactionTrait, Value,
};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

pub use attempts::{Attempt, Outcome};
pub use consumers::Consumer;
pub use events::StoredEvent;
pub use groups::Group;
pub use round::{Round, RoundChange};
pub use subjects::{Pause, Subject, SubjectChange};
pub use targets::{Registration, Target};

/// The store, open and migrated.
#[derive(Clone)]
pub struct Store {
  db: DatabaseConnection,
}

/// Why the store refused or failed.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
  #[error("There is no consumer by that name.")]
  UnknownConsumer,
  #[error("There is no target by that name under that consumer.")]
  UnknownTarget,
  #[error("There is no group by that name under that consumer.")]
  UnknownGroup,
  #[error("A target still names the group.")]
  GroupInUse,
  #[error("The store could not be read or written: {0}")]
  Database(#[from] DbErr),
}

/// A page of rows read by id: the rows and whether more stand past the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rows<T> {
  pub items: Vec<T>,
  pub more: bool,
}

/// Where a page starts and how long it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paging {
  /// The id of the last row read; the page starts past it.
  pub after: i64,
  pub limit: u32,
}

fn statement(sql: &str, values: impl IntoIterator<Item = Value>) -> Statement {
  Statement::from_sql_and_values(DbBackend::Sqlite, sql, values)
}

/// The rows of a page read with one row more than its limit, and whether that row came.
fn paged<T>(mut items: Vec<T>, limit: u32) -> Rows<T> {
  let limit = limit as usize;
  let more = items.len() > limit;
  items.truncate(limit);

  Rows { items, more }
}

async fn exists(db: &impl ConnectionTrait, sql: &str, values: Vec<Value>) -> Result<bool, DbErr> {
  Ok(db.query_one(statement(sql, values)).await?.is_some())
}

impl Store {
  /// The store in the SQLite file at `path`, created where missing and migrated to the latest shape.
  pub async fn open(path: &Path) -> Result<Self, StoreError> {
    // A statement waits for another connection's lock, and a call for a free connection, until the holder
    // gives it back: the lock's wait is the longest SQLite takes and the connection's a span no service
    // lives through, so no clock ends store work.
    let options = SqliteConnectOptions::new()
      .filename(path)
      .create_if_missing(true)
      .foreign_keys(true)
      .busy_timeout(Duration::from_millis(i32::MAX.unsigned_abs().into()));
    let pool = SqlitePoolOptions::new()
      .max_connections(4)
      .acquire_timeout(Duration::from_secs(u32::MAX.into()))
      .connect_with(options)
      .await
      .map_err(|error| DbErr::Conn(RuntimeErr::SqlxError(error)))?;
    let db = SqlxSqliteConnector::from_sqlx_sqlite_pool(pool);

    crate::migration::up(&db).await?;
    Ok(Self { db })
  }

  async fn transaction(&self) -> Result<DatabaseTransaction, StoreError> {
    Ok(self.db.begin().await?)
  }
}
