//! The ticker (docs/warming.md, "The pass") on tokio's paused clock: the first pass a start delay after
//! the start, then one every interval; beats missed while it was late are not run to catch up; a new
//! interval moves the next pass.

use std::sync::Arc;
use std::time::Duration;

use bmo_cache_warmer::ticker::{Beat, run_ticks};
use tokio::sync::mpsc;
use tokio::time::{Instant, advance, sleep};

const DELAY: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_secs(60);

/// Runs the ticker on `beat`; answers the receiver of when each pass started, in seconds from `start`.
fn ticking(beat: Arc<Beat>, start: Instant) -> (mpsc::UnboundedReceiver<u64>, tokio::task::JoinHandle<()>) {
  let (sender, receiver) = mpsc::unbounded_channel();
  let ticker = tokio::spawn(async move {
    run_ticks(&beat, move || sender.send(start.elapsed().as_secs()).expect("the test listens")).await
  });

  (receiver, ticker)
}

#[tokio::test(start_paused = true)]
async fn the_first_pass_waits_the_start_delay_and_the_rest_come_an_interval_apart() {
  let start = Instant::now();
  let (mut receiver, ticker) = ticking(Arc::new(Beat::new(DELAY, TICK)), start);

  for at in [30, 90, 150, 210] {
    assert_eq!(receiver.recv().await, Some(at));
  }
  ticker.abort();
}

#[tokio::test(start_paused = true)]
async fn a_late_ticker_skips_the_missed_beats_and_goes_on_an_interval_apart() {
  let start = Instant::now();
  let (mut receiver, ticker) = ticking(Arc::new(Beat::new(DELAY, TICK)), start);
  assert_eq!(receiver.recv().await, Some(30));

  // The clock jumps past the passes due at 90, 150 and 210: the late one runs, one more comes at once, and
  // the one after a whole interval later.
  advance(Duration::from_secs(180)).await;
  for at in [210, 210, 270] {
    assert_eq!(receiver.recv().await, Some(at));
  }
  ticker.abort();
}

#[tokio::test(start_paused = true)]
async fn a_new_interval_moves_the_next_pass_from_the_last_one() {
  let start = Instant::now();
  let beat = Arc::new(Beat::new(DELAY, TICK));
  let (mut receiver, ticker) = ticking(beat.clone(), start);

  // Before the first pass, the first stays at the start delay.
  sleep(Duration::from_secs(10)).await;
  beat.set_interval(Duration::from_secs(20));
  assert_eq!(beat.next(), start + DELAY);
  assert_eq!(receiver.recv().await, Some(30));

  // After it, the next is the last pass's time plus the new interval.
  sleep(Duration::from_secs(5)).await;
  beat.set_interval(Duration::from_secs(100));
  assert_eq!(beat.next(), start + Duration::from_secs(130));
  assert_eq!(receiver.recv().await, Some(130));

  // An interval whose time has already passed brings the next pass now.
  sleep(Duration::from_secs(50)).await;
  beat.set_interval(Duration::from_secs(10));
  assert_eq!(receiver.recv().await, Some(180));
  assert_eq!(receiver.recv().await, Some(190));
  ticker.abort();
}
