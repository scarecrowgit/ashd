//! The running screen recording, for everybody: the capture panel writes it, the bar and the
//! capture's own frame read it.
//!
//! ```ignore
//! let rec = recording::state(cx);                    // in `new`
//! cx.observe(&rec, |_, _, cx| cx.notify()).detach(); // once a second while it runs
//! rec.read(cx).current.as_ref().map(|r| r.clock())   // "0:14"
//! recording::stop(&self.ctx.shell, cx);              // the bar's button
//! ```
//!
//! For the test session `ASHD_RECORDING_FIXTURE=<name>[@x,y,w,h][+seconds]` starts the shell with
//! a recording that is not one ("ray.rs@76,12,910,1004+14").

use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Bounds, Entity, Global, Pixels, SharedString, point, px, size};
use ashd_ipc::{RecordOp, Request};

use crate::ShellHandle;

pub const FIXTURE_ENV: &str = "ASHD_RECORDING_FIXTURE";

/// One recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    /// niri output name (or the display id) it films.
    pub output: String,
    /// The filmed rectangle in output-local px; `None`: the whole output.
    pub rect: Option<Bounds<Pixels>>,
    /// What is filmed, in the user's words: the window's title, "Region", "Screen".
    pub name: SharedString,
    pub started: Instant,
    /// Stop was asked for; the recorder is finishing the file.
    pub stopping: bool,
}

impl Recording {
    /// Time since the start: `0:14`, `12:03`, `1:02:09`.
    pub fn clock(&self) -> String {
        clock(self.started.elapsed())
    }
}

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

#[derive(Default)]
pub struct RecordingState {
    pub current: Option<Recording>,
}

struct Shared(Entity<RecordingState>);

impl Global for Shared {}

/// The shared state (made by whoever asks first). Observers are told on every change and once a
/// second while a recording runs.
pub fn state(cx: &mut App) -> Entity<RecordingState> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let entity = cx.new(|_| RecordingState::default());
    cx.set_global(Shared(entity.clone()));
    if let Some(name) = std::env::var(FIXTURE_ENV).ok().as_deref().and_then(parse_fixture) {
        begin(name, cx);
    }
    entity
}

/// A recording started.
pub fn begin(rec: Recording, cx: &mut App) {
    let s = state(cx);
    let started = rec.started;
    s.update(cx, |s, cx| {
        s.current = Some(rec);
        cx.notify();
    });
    let weak = s.downgrade();
    cx.spawn(async move |cx| {
        loop {
            // On the second, so that every clock turns at the same time.
            let into = started.elapsed().as_millis() as u64 % 1000;
            cx.background_executor().timer(Duration::from_millis(1000 - into)).await;
            let runs = weak.update(cx, |s, cx| {
                let runs = s.current.as_ref().is_some_and(|r| r.started == started);
                if runs {
                    cx.notify();
                }
                runs
            });
            if !matches!(runs, Ok(true)) {
                break;
            }
        }
    })
    .detach();
}

/// Stop was asked for.
pub fn stopping(cx: &mut App) {
    state(cx).update(cx, |s, cx| {
        if let Some(r) = &mut s.current {
            r.stopping = true;
            cx.notify();
        }
    });
}

/// The recording is over (saved or failed).
pub fn end(cx: &mut App) {
    state(cx).update(cx, |s, cx| {
        if s.current.take().is_some() {
            cx.notify();
        }
    });
}

/// Stop the recording like `ashd record stop` does (the capture panel answers).
pub fn stop(shell: &ShellHandle, cx: &mut App) {
    shell.request(Request::Record(RecordOp::Stop), None, cx);
}

/// `name[@x,y,w,h][+seconds]`
fn parse_fixture(s: &str) -> Option<Recording> {
    let (s, secs) = match s.rsplit_once('+') {
        Some((a, n)) if n.parse::<u64>().is_ok() => (a, n.parse().ok()?),
        _ => (s, 0),
    };
    let (name, rect) = match s.rsplit_once('@') {
        Some((name, r)) => {
            let v: Vec<f32> = r.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
            let [x, y, w, h] = v[..] else { return None };
            (name, Some(Bounds::new(point(px(x), px(y)), size(px(w), px(h)))))
        }
        None => (s, None),
    };
    if name.is_empty() {
        return None;
    }
    let now = Instant::now();
    Some(Recording {
        output: String::new(),
        rect,
        name: name.to_string().into(),
        started: now.checked_sub(Duration::from_secs(secs)).unwrap_or(now),
        stopping: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clocks() {
        let at = |s| clock(Duration::from_secs(s));
        assert_eq!((at(14), at(723), at(3729)), ("0:14".into(), "12:03".into(), "1:02:09".into()));
    }

    #[test]
    fn fixtures() {
        let r = parse_fixture("ray.rs@76,12,910,1004+14").unwrap();
        assert_eq!((r.name.as_ref(), r.clock().as_str()), ("ray.rs", "0:14"));
        assert_eq!(r.rect.unwrap().size.width, px(910.));
        let r = parse_fixture("Screen").unwrap();
        assert!(r.rect.is_none() && r.clock() == "0:00");
        assert!(parse_fixture("").is_none() && parse_fixture("a@1,2").is_none());
    }
}
