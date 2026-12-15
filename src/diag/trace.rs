use std::sync::OnceLock;
use std::time::Instant;

fn state() -> &'static (bool, Instant) {
    static STATE: OnceLock<(bool, Instant)> = OnceLock::new();
    STATE.get_or_init(|| {
        (
            std::env::var_os("GLIMP_TRACE").is_some_and(|v| v != "0"),
            Instant::now(),
        )
    })
}

pub fn init() {
    state();
}

pub fn on() -> bool {
    state().0
}

pub fn mark(what: &str) {
    let (on, epoch) = state();
    if *on {
        eprintln!("glimp {:>9.2} ms  {what}", epoch.elapsed().as_secs_f64() * 1e3);
    }
}

pub fn mark_with(what: impl FnOnce() -> String) {
    if on() {
        mark(&what());
    }
}
