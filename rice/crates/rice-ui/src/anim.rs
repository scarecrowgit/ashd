//! Motion for GPUI views. "Anything spatial is a spring, anything that appears is a
//! tween" (TOKENS.md §9).
//!
//! Tweens: GPUI's `with_animation` + an easing from here:
//! ```ignore
//! el.with_animation("osd-in", tween(timing::OSD_IN, EASE_STANDARD), |el, t| el.opacity(t))
//! ```
//! Springs: keep a [`SpringValue`] in your state, retarget it, read it in render and keep
//! frames coming while it moves:
//! ```ignore
//! let x = self.indicator.value_now();
//! if !self.indicator.is_settled_now() { window.request_animation_frame(); }
//! ```

use std::time::{Duration, Instant};

use gpui::Animation;
pub use rice_tokens::motion::{
    self, Bezier, EASE_OUT_CUBIC, EASE_OUT_EXPO, EASE_OUT_QUAD, EASE_STANDARD, SPRING_CANVAS_PAN,
    SPRING_CANVAS_ZOOM, SPRING_SCRATCHPAD, SPRING_SHAKE, SPRING_VIEW, SPRING_WORKSPACE, Spring, timing,
};

pub fn ease_standard(t: f32) -> f32 {
    EASE_STANDARD.eval(t)
}
pub fn ease_out_expo(t: f32) -> f32 {
    EASE_OUT_EXPO.eval(t)
}
pub fn ease_out_quad(t: f32) -> f32 {
    EASE_OUT_QUAD.eval(t)
}
pub fn ease_out_cubic(t: f32) -> f32 {
    EASE_OUT_CUBIC.eval(t)
}

/// A one-shot GPUI animation of `ms` milliseconds on `curve`.
pub fn tween(ms: u64, curve: Bezier) -> Animation {
    Animation::new(Duration::from_millis(ms)).with_easing(move |t| curve.eval(t))
}

/// A scalar animated by a spring. Retargeting mid-flight keeps the current velocity, so
/// motion stays continuous (niri-like).
#[derive(Clone, Copy, Debug)]
pub struct SpringValue {
    pub spring: Spring,
    from: f32,
    to: f32,
    v0: f32,
    start: Instant,
}

impl SpringValue {
    pub fn new(value: f32, spring: Spring) -> Self {
        Self { spring, from: value, to: value, v0: 0.0, start: Instant::now() }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// Jump to `value` without animating.
    pub fn snap(&mut self, value: f32) {
        *self = Self::new(value, self.spring);
    }

    pub fn set_target(&mut self, to: f32) {
        self.set_target_at(to, Instant::now());
    }

    pub fn set_target_at(&mut self, to: f32, now: Instant) {
        if to == self.to {
            return;
        }
        let (x, v) = self.state_at(now);
        *self = Self { spring: self.spring, from: x, to, v0: v, start: now };
    }

    pub fn value_now(&self) -> f32 {
        self.value_at(Instant::now())
    }

    pub fn value_at(&self, now: Instant) -> f32 {
        self.state_at(now).0
    }

    pub fn is_settled_now(&self) -> bool {
        self.is_settled_at(Instant::now())
    }

    pub fn is_settled_at(&self, now: Instant) -> bool {
        let (x, v) = self.state_at(now);
        let span = (self.to - self.from).abs().max(1.0);
        (x - self.to).abs() <= span * motion::SPRING_EPSILON * 10.0 && v.abs() < span * 0.01
    }

    /// (position, velocity) at `now`.
    fn state_at(&self, now: Instant) -> (f32, f32) {
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        let d0 = self.from - self.to;
        if d0 == 0.0 && self.v0 == 0.0 {
            return (self.to, 0.0);
        }
        let d = |t: f32| displacement(self.spring, d0, self.v0, t);
        let h = 1e-3;
        let x = d(t);
        (self.to + x, (d(t + h) - x) / h)
    }
}

/// Damped harmonic oscillator displacement from the target at time `t` (unit mass).
fn displacement(s: Spring, d0: f32, v0: f32, t: f32) -> f32 {
    let w = s.omega();
    let z = s.damping;
    if (z - 1.0).abs() < 1e-4 {
        (d0 + (v0 + w * d0) * t) * (-w * t).exp()
    } else if z < 1.0 {
        let wd = w * (1.0 - z * z).sqrt();
        let b = (v0 + z * w * d0) / wd;
        (-z * w * t).exp() * (d0 * (wd * t).cos() + b * (wd * t).sin())
    } else {
        let r = (z * z - 1.0).sqrt();
        let (r1, r2) = (-w * (z - r), -w * (z + r));
        let c2 = (v0 - r1 * d0) / (r2 - r1);
        (d0 - c2) * (r1 * t).exp() + c2 * (r2 * t).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_value_settles_and_retargets() {
        let t0 = Instant::now();
        let mut s = SpringValue::new(0.0, SPRING_VIEW);
        s.set_target_at(100.0, t0);
        let mid = s.value_at(t0 + Duration::from_millis(50));
        assert!(mid > 0.0 && mid < 100.0);
        s.set_target_at(200.0, t0 + Duration::from_millis(50));
        let after = s.value_at(t0 + Duration::from_millis(60));
        assert!(after > mid, "velocity is kept across retargets");
        assert!(s.is_settled_at(t0 + Duration::from_secs(2)));
        assert!((s.value_at(t0 + Duration::from_secs(2)) - 200.0).abs() < 0.05);
    }
}
