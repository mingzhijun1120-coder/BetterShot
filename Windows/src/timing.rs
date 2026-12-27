use std::time::Instant;

// Core Animation timing functions are parametric. Invert x before sampling y.
pub fn curve(t: f32, controls: [f32; 4]) -> f32 {
    if !(0.0..1.).contains(&t) || t == 0. {
        return t.clamp(0., 1.);
    }
    let cubic = |u: f32, a: f32, b: f32| {
        let v = 1. - u;
        u * (3. * v * (v * a + u * b) + u * u)
    };
    let [x1, y1, x2, y2] = controls;
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        if cubic(mid, x1, x2) < t {
            lo = mid
        } else {
            hi = mid
        }
    }
    cubic((lo + hi) * 0.5, y1, y2)
}
pub fn lift(t: f32) -> f32 {
    curve(t, [0.2, 0.8, 0.2, 1.])
}
pub fn ease_out(t: f32) -> f32 {
    curve(t, [0., 0., 0.58, 1.])
}
pub fn shrink(t: f32) -> (f32, f32) {
    let u = curve(t, [0.35, 0., 0.25, 1.]);
    (1. - 0.96 * u, ((1. - u) / 0.38).min(1.))
}

// All visible sheets share one phase, including cards swapped in while scrolling.
#[derive(Default)]
pub struct StackClock {
    anchor: Option<Instant>,
    phase: f64,
    dragging: bool,
}
impl StackClock {
    pub fn sample(&mut self, now: Instant, dragging: bool) -> f32 {
        let start = *self.anchor.get_or_insert(now);
        let period = if self.dragging { 0.24 } else { 0.8 };
        let phase =
            (self.phase + now.saturating_duration_since(start).as_secs_f64() / period).fract();
        if dragging != self.dragging {
            self.dragging = dragging;
            self.anchor = Some(now);
            self.phase = phase;
        }
        -0.025 * (phase * std::f64::consts::TAU).sin() as f32
    }
}

pub type Bounds = [i32; 4];
#[derive(Default)]
pub struct Placement(Option<(Instant, Bounds, Bounds, f32)>, Option<Bounds>);
impl Placement {
    pub fn active(&self) -> bool {
        self.0.is_some()
    }
    pub fn release(&mut self, from: Bounds) {
        self.0 = None;
        self.1 = Some(from);
    }
    pub fn frame(&mut self, now: Instant, current: Bounds, target: Bounds, fold: bool) -> Bounds {
        if let Some(from) = self.1.take() {
            self.0 = Some((now, from, target, 0.26));
        } else if current == target {
            self.0 = None;
            return target;
        }
        if self.0.is_none_or(|(_, _, end, _)| end != target) {
            self.0 = Some((now, current, target, if fold { 0.32 } else { 0.30 }));
        }
        let (start, from, _, duration) = self.0.unwrap();
        let t = now.duration_since(start).as_secs_f32() / duration;
        if t >= 1. {
            self.0 = None;
            return target;
        }
        let k = if duration == 0.26 {
            ease_out(t)
        } else {
            curve(t, [0.42, 0., 0.58, 1.])
        };
        std::array::from_fn(|i| (from[i] as f32 + (target[i] - from[i]) as f32 * k).round() as i32)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn stack_speed_preserves_phase() {
        let mut clock = StackClock::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(clock.sample(start, false), 0.);
        let angle = clock.sample(at(200), false);
        assert_eq!(angle, -0.025);
        assert_eq!(angle, clock.sample(at(200), true));
        assert_eq!(clock.sample(at(320), true), 0.025);
        assert_eq!(clock.sample(at(320), false), 0.025);
        assert_eq!(clock.sample(at(720), false), -0.025);
    }
    #[test]
    fn release_uses_pointer_position() {
        let mut p = Placement::default();
        let now = Instant::now();
        let a = [-100, 0, 86, 66];
        let b = [100, 0, 86, 66];
        p.release(a);
        assert_eq!(p.frame(now, b, b, false), a);
        let mid = p.frame(now + Duration::from_millis(130), a, b, false);
        assert_eq!(mid[0], 37);
        assert_eq!(p.frame(now + Duration::from_millis(260), mid, b, false), b);
    }
    #[test]
    fn interrupted_fold_and_frame_rate() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let a = [0, 0, 86, 66];
        let b = [200, 100, 220, 124];
        let mut p = Placement::default();
        assert_eq!(p.frame(start, a, b, true), a);
        let mid = p.frame(at(160), a, b, false);
        assert_eq!(mid, [100, 50, 153, 95]);
        assert_eq!(p.frame(at(160), mid, a, true), mid);
        assert_eq!(p.frame(at(480), mid, a, false), a);
        assert_eq!(p.frame(at(500), a, b, false), a);
        assert_eq!(p.frame(at(800), a, b, false), b);
    }
    #[test]
    fn reference_curves() {
        assert!((lift(0.5) - 0.946).abs() < 0.003);
        assert!((ease_out(0.5) - 0.685).abs() < 0.002);
        assert_eq!(shrink(0.), (1., 1.));
        assert_eq!(shrink(0.25).1, 1.);
        assert!(shrink(0.75).1 < 0.4);
        assert!((shrink(1.).0 - 0.04).abs() < 0.0001);
        assert_eq!(shrink(1.).1, 0.);
    }
}
