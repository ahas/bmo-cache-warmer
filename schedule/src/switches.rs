//! The switches as values (docs/warming.md, 「The switches」): whether a target warms. Where the switches
//! are kept is the caller's.

/// Whether a target warms: its subject's switch where thrown, else its registration's default, else the
/// policy's.
pub fn is_on(switch: Option<bool>, warm_by_default: Option<bool>, policy_default: bool) -> bool {
  switch.or(warm_by_default).unwrap_or(policy_default)
}
