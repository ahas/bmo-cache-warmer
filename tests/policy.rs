//! The policy file and its reader (docs/warming.md, "The policy").

use bmo_cache_warmer::policy::{Policy, PolicyError};

const SAMPLE: &str = "
start_delay_seconds = 30
tick_seconds = 60
warm_by_default = false
idle_percent = 66
reason_units = 400
log_days = 14
event_days = 2
drain_seconds = 15
";

#[test]
fn an_idle_stretch_left_out_is_the_share_of_the_usable_lifetime() {
  let policy = Policy::read(SAMPLE).unwrap();

  assert_eq!(policy.idle_ms(60 * 60_000, 0), Some(2_376_000));
  assert_eq!(policy.idle_ms(60 * 60_000, 10 * 60_000), Some(1_980_000));
  assert_eq!(policy.idle_ms(1, 0), Some(1), "a share under a millisecond is a millisecond");
  assert_eq!(policy.idle_ms(5, 5), None, "no usable lifetime has no share to take");
}

#[test]
fn a_zero_where_one_must_be_above_it_is_refused_and_so_is_a_share_over_the_whole() {
  for (stated, key) in [
    ("tick_seconds = 60", "tick_seconds"),
    ("idle_percent = 66", "idle_percent"),
    ("reason_units = 400", "reason_units"),
    ("log_days = 14", "log_days"),
    ("event_days = 2", "event_days"),
    ("drain_seconds = 15", "drain_seconds"),
  ] {
    let zero = format!("{key} = 0");
    let refused = Policy::read(&SAMPLE.replace(stated, &zero)).expect_err("a zero is refused");
    assert!(
      matches!(refused, PolicyError::Zero { key: refused_key } if refused_key == key),
      "{refused}"
    );
  }
  let over = Policy::read(&SAMPLE.replace("idle_percent = 66", "idle_percent = 101"));
  assert!(matches!(over, Err(PolicyError::OverWhole)));
}
