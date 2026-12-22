//! The schedule crate has no dependency at all, so a consumer that takes it builds the rule alone.

use toml::{Table, Value};

/// The dependency tables a manifest or a target section may carry.
const DEPENDENCY_TABLES: [&str; 5] = [
  "dependencies",
  "dev-dependencies",
  "build-dependencies",
  "dev_dependencies",
  "build_dependencies",
];

/// The dependency tables standing directly in one section of a manifest.
fn own(section: &Table) -> impl Iterator<Item = &Table> {
  DEPENDENCY_TABLES.iter().filter_map(|name| section.get(*name).and_then(Value::as_table))
}

/// Every dependency table in a manifest: the package's own and each target's.
fn dependency_tables(manifest: &Table) -> Vec<&Table> {
  let mut tables: Vec<&Table> = own(manifest).collect();
  if let Some(targets) = manifest.get("target").and_then(Value::as_table) {
    for target in targets.values().filter_map(Value::as_table) {
      tables.extend(own(target));
    }
  }
  tables
}

#[test]
fn the_schedule_crate_has_no_dependency() {
  let schedule: Table = include_str!("../schedule/Cargo.toml").parse().expect("the manifest reads");
  let tables = dependency_tables(&schedule);
  assert!(tables.is_empty(), "the schedule crate declares dependencies: {tables:?}");
}
