//! Fit the rising half-height and apex only. The descending half-height
//! remains available to test timing away from the fitted landmarks.
use super::super::library::hand_landmarks;
use super::*;
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    x: [f64; 4],
    y: [f64; 4],
    slopes: [f64; 4],
}
impl Clock {
    pub fn at(&self, t: f64) -> f64 {
        if t <= -1.8 || t >= -0.08 {
            return t;
        }
        let i = self.x.partition_point(|&v| v < t).saturating_sub(1).min(2);
        let h = self.x[i + 1] - self.x[i];
        let u = (t - self.x[i]) / h;
        let v = 1. - u;
        v * v * (1. + 2. * u) * self.y[i]
            + u * u * (1. + 2. * v) * self.y[i + 1]
            + h * u * v * (v * self.slopes[i] - u * self.slopes[i + 1])
    }
}
pub fn phase_clock(source: [f64; 2], target: [f64; 2]) -> Result<Clock> {
    let knots = |[a, b]: [f64; 2]| {
        if -1. < a && a < b && b < -0.08 {
            Ok([-1.8, a, b, -0.08])
        } else {
            Err("invalid timing landmarks")
        }
    };
    let x = knots(target)?;
    let y = knots(source)?;
    let h: [f64; 3] = std::array::from_fn(|i| x[i + 1] - x[i]);
    let d: [f64; 3] = std::array::from_fn(|i| (y[i + 1] - y[i]) / h[i]);
    let mut slopes = [1.; 4];
    for k in [1, 2] {
        let (a, b) = (h[k - 1], h[k]);
        slopes[k] = 3. * (a + b) / ((2. * b + a) / d[k - 1] + (b + 2. * a) / d[k])
    }
    let valid = |rate: f64| (0.4..=2.).contains(&rate);
    if !slopes.iter().copied().all(valid) {
        return Err("excessive change in tempo".into());
    }
    for i in 0..3 {
        let (a, b, c) = (
            3. * (slopes[i] + slopes[i + 1] - 2. * d[i]),
            6. * d[i] - 4. * slopes[i] - 2. * slopes[i + 1],
            slopes[i],
        );
        let t = -0.5 * b / a;
        if (0.0..=1.).contains(&t) && !valid(c + t * (b + t * a)) {
            return Err("excessive change in tempo".into());
        }
    }
    Ok(Clock { x, y, slopes })
}
pub fn reference_arc(swing: &SceneSwing) -> Result<([f64; 3], Vec<f64>)> {
    let t = (0..=240).map(|k| k as f64 / 240. - 1.).collect::<Vec<_>>();
    let h = t
        .iter()
        .map(|&s| {
            let j = swing.body(s)?.joints;
            Ok(j["grip"].z - j["pelvis"].z)
        })
        .collect::<Result<Vec<_>>>()?;
    hand_landmarks(&t, &h)
}
pub fn match_timing(mut swing: SceneSwing, row: &Value) -> Result<SceneSwing> {
    if swing.club != "7i"
        || !swing.equipped
        || swing.clock.is_some()
        || row["club"] != "7-iron"
        || row["usage"] != "development"
        || row["clock_or_track_flags"] != "none"
        || row["status"] != "arc"
    {
        return Err("expected a screened 7-iron timing record".into());
    }
    let ([rise, apex, _], _) = reference_arc(&swing)?;
    let number = |key: &str| {
        row[key]
            .as_f64()
            .or_else(|| row[key].as_str()?.parse().ok())
            .ok_or("missing timing landmark")
    };
    let clock = phase_clock([rise, apex], [number("rise_half_s")?, number("apex_s")?])?;
    for t in swing.events.values_mut() {
        *t = invert(*t, |v| clock.at(v))?
    }
    swing.clock = Some(clock);
    Ok(swing)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_protects_delivery_and_gives_monotone_motion() -> Result<()> {
        let clock = phase_clock([-0.68, -0.36], [-0.7, -0.41])?;
        assert_eq!(clock.at(-0.7), -0.68);
        assert_eq!(clock.at(-0.41), -0.36);
        for k in -1800..=1200 {
            let t = k as f64 / 1000.;
            if t >= -0.08 {
                assert_eq!(clock.at(t), t)
            }
            let rate = (clock.at(t + 1e-6) - clock.at(t)) * 1e6;
            assert!((0.4..=2.).contains(&rate))
        }
        for target in [
            [-0.9, -0.899],
            [-0.5, -0.6],
            [-1., -0.1],
            [f64::NAN, -0.2],
            [-0.7, -0.08],
        ] {
            assert!(phase_clock([-0.68, -0.36], target).is_err())
        }
        Ok(())
    }
}
