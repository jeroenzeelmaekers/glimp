//! Timing marks for the paths that have to feel instant: `GLIMP_TRACE=1` prints one line per
//! step with the milliseconds since the process started, so a shortcut-to-picker or
//! release-to-thumbnail delay can be read off a terminal. Off, a mark is one relaxed load.

use std::sync::OnceLock;
use std::time::Instant;

fn state() -> &'static (bool, Instant) {
    static STATE: OnceLock<(bool, Instant)> = OnceLock::new();
    STATE.get_or_init(|| (std::env::var_os("GLIMP_TRACE").is_some_and(|v| v != "0"), Instant::now()))
}

/// Starts the clock. Call first in `main`.
pub fn init() {
    state();
}

pub fn on() -> bool {
    state().0
}

/// Prints `what` with the time since launch, when tracing.
pub fn mark(what: &str) {
    let (on, epoch) = state();
    if *on {
        eprintln!("glimp {:>9.2} ms  {what}", epoch.elapsed().as_secs_f64() * 1e3);
    }
}

/// `mark` for a message that costs something to build.
pub fn mark_with(what: impl FnOnce() -> String) {
    if on() {
        mark(&what());
    }
}
