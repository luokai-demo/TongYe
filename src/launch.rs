use std::time::Duration;
#[derive(Default)]
pub struct Splash {
    ready: Option<Duration>,
}
impl Splash {
    pub fn ready(&mut self, at: Duration) {
        self.ready.get_or_insert(at);
    }
    pub fn opacity(&self, elapsed: Duration) -> f32 {
        let Some(ready) = self.ready else { return 1. };
        let t = elapsed
            .saturating_sub(ready.max(Duration::from_secs(6)))
            .as_secs_f32();
        (t / 0.32).min(1.).mul_add(std::f32::consts::PI, 0.).cos() * 0.5 + 0.5
    }
}
pub fn dots(w: f32, h: f32, phase: f32, mut paint: impl FnMut(f32, f32, f32, f32)) {
    let nx = (w / 48.).ceil().max(1.) as i32;
    let ny = (h / 48.).ceil().max(1.) as i32;
    let front = phase * (w + h + 600.) - 300.;
    for row in -1..=ny + 1 {
        for col in -1..=nx + 1 {
            let x = col as f32 * w / nx as f32;
            let y = row as f32 * h / ny as f32;
            let d = (x + y - front) / 150.;
            let a = (-2. * d * d).exp();
            paint(
                x,
                y + 18. * a * (d * std::f32::consts::PI).sin(),
                1.65 + a * 0.65,
                0.38 + 0.55 * a,
            );
        }
    }
}
#[test]
fn timing() {
    for ready in [500, 6000, 7500] {
        let mut splash = Splash::default();
        let t = ready.max(6000);
        splash.ready(Duration::from_millis(ready));
        for (dt, expected) in [(0, 1.), (160, 0.5), (320, 0.)] {
            assert!((splash.opacity(Duration::from_millis(t + dt)) - expected).abs() < 0.001);
        }
    }
}
