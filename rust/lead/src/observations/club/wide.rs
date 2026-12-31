//! Inspect motion on both sides of the resting disk. No dependence on an
//! accepted club landmark, ball flight, direction of travel, or launch fit.
use super::*;

#[derive(Default)]
struct RowBand {
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
    count: usize,
}
impl RowBand {
    fn include(&mut self, run: Run) {
        let (l, r, y) = (run.left as usize, run.right as usize, run.y as usize);
        if self.count == 0 {
            self.left = l;
            self.top = y;
        }
        self.left = self.left.min(l);
        self.right = self.right.max(r);
        self.bottom = y;
        self.count += r - l + 1;
    }
}

/// A long narrow moving line is a shaft candidate. Do not force it to meet
/// a visible head or call a projection an actual strike. A long uninterrupted
/// span above or below the ball can be enough when the ball hides the middle.
fn narrow(rows: &[Vec<Run>], x: f64, y: f64, d: f64) -> Option<Value> {
    let mut best = None;
    let mut best_n = 0;
    for k in -24..=24 {
        let m = k as f64 / 20.;
        for u in -8..=8 {
            let x_at_y = x + u as f64 * d / 8.;
            let mut points = vec![];
            let tol = (d * 0.09).max(2.);
            for row in rows {
                let Some(t) = row.first().map(|s| s.y) else {
                    continue;
                };
                let goal = x_at_y + (t - y) * m;
                if let Some(p) = row
                    .iter()
                    .map(|r| r.x())
                    .min_by(|a, b| (a - goal).abs().total_cmp(&(b - goal).abs()))
                    .filter(|a| (a - goal).abs() <= tol)
                {
                    points.push([p, t]);
                }
            }
            if points.len() < 12 || points.len() <= best_n {
                continue;
            }
            let span = points.last()?[1] - points[0][1];
            if span < 3. * d || points.len() as f64 * (d / 6.).floor().max(1.) < 0.55 * span {
                continue;
            }
            let Some(line) = Line::fit(&points) else {
                continue;
            };
            let start = points[0][1];
            let end = points.last()?[1];
            if line.rms > 0.065 * d || start > y + 0.9 * d || end < y - 0.9 * d {
                continue;
            }
            let distance = (line.x(y) - x).abs() / line.slope.hypot(1.);
            if distance > d {
                continue;
            }
            best_n = points.len();
            best = Some(
                json!({"endpoints_px":[[line.x(start),start],[line.x(end),end]],"rows":best_n,
                "rms_px":line.rms,"line_distance_to_address_px":distance,
                "within_projected_disk_radius":distance<=0.5*d}),
            );
        }
    }
    best
}
pub(in crate::observations) fn inspect(w: &Window) -> Value {
    let [x, y, d] = w.address;
    let n = w.times.len();
    if !(12.0..=80.).contains(&d)
        || !(0.0..WIDTH as f64).contains(&x)
        || !(0.0..HEIGHT as f64).contains(&y)
        || n < 3
        || n.checked_mul(AREA) != Some(w.frames.len())
        || w.times.iter().any(|v| !v.is_finite())
        || w.times.windows(2).any(|t| t[0] >= t[1])
    {
        return json!({"status":"invalid_window","frames":[]});
    }
    let lo = (x - 6. * d).max(1.);
    let hi = (x + 6. * d).min((WIDTH - 2) as f64);
    let top = (y - 10. * d).max(1.) as usize;
    let end = (y + 6. * d).min((HEIGHT - 2) as f64) as usize;
    let at = |i| &w.frames[i * AREA..(i + 1) * AREA];
    let mut frames = vec![];
    for (i, &time) in w.times.iter().enumerate() {
        if !(-0.045..=0.025).contains(&time) {
            continue;
        }
        let im = Image {
            current: at(i),
            reference: [at(0), at(n / 2), at(n - 1)],
            d,
        };
        let mut band = RowBand::default();
        let mut rows = vec![];
        let step = (d / 6.).floor().max(1.) as usize;
        let mut support = 0;
        let mut spans = vec![];
        for v in (top..=end).step_by(step) {
            let mut thin = vec![];
            let mut near = false;
            for run in im.runs(v, lo, hi, 1.) {
                // A disappearing ball alone leaves a circular difference.
                let dy = run.y - y;
                let far = (run.left - x).abs().max((run.right - x).abs()).hypot(dy);
                if far < 0.67 * d || run.width() < 2. {
                    continue;
                }
                if run.width() <= 0.46 * d {
                    thin.push(run)
                }
                let dx = x.clamp(run.left, run.right) - x;
                if dx.hypot(dy) <= 1.2 * d {
                    near = true;
                    spans.push([run.y, run.left, run.right]);
                }
                band.include(run);
            }
            if thin.len() <= 10 && !thin.is_empty() {
                rows.push(thin)
            }
            support += usize::from(near);
        }
        let shaft = narrow(&rows, x, y, d);
        let extent = (band.count > 0).then_some([band.left, band.top, band.right, band.bottom]);
        frames.push(
            json!({"frame_index":i,"time_s":time,"moving_extent_px":extent,
            "adjacent_motion_rows":support,"near_ball":support>=3,"spans_y_left_right_px":spans,
            "narrow_line":shaft}),
        );
    }
    let near = frames.iter().filter(|f| f["near_ball"] == true).count();
    let lines = frames
        .iter()
        .filter(|f| f["narrow_line"].is_object())
        .count();
    json!({"status":if frames.is_empty(){"no_frames_in_time_window"}else{"searched"},
        "search_ltrb_px":[lo,top as f64,hi,end as f64],"near_ball_frames":near,
        "narrow_line_frames":lines,"frames":frames,
        "limits":"Native row samples. Shadows, ball motion and other moving objects can contribute. A line near the ball is not a confirmed shaft strike."})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn window() -> Window {
        Window {
            times: vec![-0.008, -0.004, 0., 0.004, 0.008],
            address: [900., 620., 30.],
            mode: "test".into(),
            camera: Value::Null,
            trigger_s: 0.,
            trigger_confidence: 1.,
            frames: vec![115; AREA * 5],
        }
    }
    #[test]
    fn records_a_narrow_line_without_a_head_or_a_launch_fit() {
        let mut w = window();
        for y in 360..647 {
            let p = AREA + y * WIDTH + 898;
            w.frames[p..p + 5].fill(15);
        }
        let v = inspect(&w);
        assert_eq!(v["narrow_line_frames"], 1);
        assert_eq!(
            v["frames"][1]["narrow_line"]["within_projected_disk_radius"],
            true
        );
        assert_eq!(v["near_ball_frames"], 1);
        w.frames.truncate(AREA);
        assert_eq!(inspect(&w)["status"], "invalid_window");
    }
    #[test]
    fn static_scene_and_disappearing_ball_alone_are_not_club_evidence() {
        let mut w = window();
        for y in 604..=636 {
            for x in 884..=916 {
                if (x as f64 - 900.).hypot(y as f64 - 620.) <= 15. {
                    w.frames[AREA + y * WIDTH + x] = 255;
                }
            }
        }
        let v = inspect(&w);
        assert_eq!(v["narrow_line_frames"], 0);
        assert_eq!(v["near_ball_frames"], 0);
    }
}
