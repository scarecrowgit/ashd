//! Leaving when the Wayland connection is dead.
//!
//! After a fatal error (a protocol error, the compositor gone) every use of the connection fails
//! again, and GPUI's event loop, which cannot be told to stop, calls it again at once: the shell
//! showed nothing and wrote the same line to its log at 25 MB/s until the disk was full. The one
//! place that sees it is the log: `wayland-backend` reports each failure there. [`LostConnection`]
//! listens, and a burst of them ends the process with one line, for the service manager to start
//! it again (`Restart=on-failure`).
//!
//! A burst, not the first one: the clipboard, idle and night light services have connections of
//! their own, and one of those failing once is not the end of the shell.

use std::{
    fmt,
    sync::Mutex,
    time::{Duration, Instant},
};

use tracing::{Event, Level, Subscriber, field::{Field, Visit}};
use tracing_subscriber::{Layer, layer::Context};

/// This many fatal connection errors ...
const BURST: u32 = 20;
/// ... within this time mean a loop.
const WITHIN: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Counter {
    since: Option<Instant>,
    count: u32,
}

impl Counter {
    /// One more error at `now`: is this a loop?
    fn hit(&mut self, now: Instant) -> bool {
        match self.since {
            Some(t) if now.duration_since(t) <= WITHIN => self.count += 1,
            _ => (self.since, self.count) = (Some(now), 1),
        }
        self.count >= BURST
    }
}

/// Does this log record say that a Wayland connection has failed for good?
fn is_fatal(target: &str, message: &str) -> bool {
    target.starts_with("wayland_backend") && (message.starts_with("Protocol error") || message.starts_with("Io error"))
}

/// Records of the `log` crate carry their target in a field.
#[derive(Default)]
struct Record {
    target: String,
    message: String,
}

impl Visit for Record {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "log.target" => self.target = value.into(),
            "message" => self.message = value.into(),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        }
    }
}

/// See the module docs. A layer of the log subscriber.
#[derive(Default)]
pub struct LostConnection(Mutex<Counter>);

impl<S: Subscriber> Layer<S> for LostConnection {
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        if *event.metadata().level() != Level::ERROR {
            return;
        }
        let mut r = Record::default();
        event.record(&mut r);
        let target = if r.target.is_empty() { event.metadata().target() } else { &r.target };
        if is_fatal(target, &r.message) && self.0.lock().is_ok_and(|mut c| c.hit(Instant::now())) {
            eprintln!("ashd-shell: the Wayland connection is lost ({}); leaving", r.message);
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_burst_is_a_loop() {
        let t0 = Instant::now();
        let mut c = Counter::default();
        // one failing service connection, now and then
        assert!((0..100).all(|i| !c.hit(t0 + Duration::from_secs(2 * i))));
        let t = t0 + Duration::from_secs(1000);
        let hits: Vec<bool> = (0..BURST as u64).map(|i| c.hit(t + Duration::from_millis(i))).collect();
        assert_eq!(hits.iter().position(|h| *h), Some(BURST as usize - 1));
    }

    #[test]
    fn what_counts() {
        assert!(is_fatal("wayland_backend::sys::client", "Protocol error 0 on object wp_viewport@31: "));
        assert!(is_fatal("wayland_backend::rs::client_impl", "Io error: Broken pipe (os error 32)"));
        assert!(!is_fatal("wayland_backend::rs", "Attempted to send a message to a dead object"));
        assert!(!is_fatal("ashd_shell_core", "Protocol error 0"));
    }
}
