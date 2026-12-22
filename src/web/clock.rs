//! The time a web read keeps: times are epoch milliseconds, as the store's pacing holds them, and a test
//! hands in a clock of its own so a wait costs it no real time.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Now on the machine's own clock, in epoch milliseconds.
pub fn now_ms() -> u64 {
  SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

/// What a wait is.
pub type Sleeping = Pin<Box<dyn Future<Output = ()> + Send>>;

pub trait Clock: Send + Sync {
  /// Now, in epoch milliseconds.
  fn now(&self) -> u64;
  /// A wait of this many milliseconds.
  fn sleep(&self, ms: u64) -> Sleeping;
}

/// The machine's own clock.
pub struct SystemClock;

impl Clock for SystemClock {
  fn now(&self) -> u64 {
    now_ms()
  }

  fn sleep(&self, ms: u64) -> Sleeping {
    Box::pin(tokio::time::sleep(Duration::from_millis(ms)))
  }
}

/// The clock every read takes where its caller hands none.
pub fn system() -> Arc<dyn Clock> {
  Arc::new(SystemClock)
}
