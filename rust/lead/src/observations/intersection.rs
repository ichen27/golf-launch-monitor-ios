//! Sweep supported image samples through the *resting* ball disk. There is no
//! depth measurement here. A projected entry can precede actual impact by a
//! large amount, especially when the head travels in front of the ball.
use crate::field::Window;
use serde_json::{json, Value};

#[cfg(test)]
mod tests;

type Point = [f64; 2];
fn point(v: &Value) -> Option<Point> {
    Some([v[0].as_f64()?, v[1].as_f64()?])
}

fn rows(frame: &Value, shaft: bool) -> Option<Vec<Point>> {
    if shaft {
        frame["shaft"]["centerline_px"]
            .as_array()?
            .iter()
            .map(point)
            .collect()
    } else {
        frame["silhouette"]["spans_y_left_right_px"]
            .as_array()?
            .iter()
            .map(|v| Some([v[2].as_f64()?, v[0].as_f64()?]))
            .collect()
    }
}

// The first root, never the exit or a closest-approach substitution.
fn entry([x, y]: Point, [u, v]: Point, [cx, cy, d]: [f64; 3]) -> Option<(f64, Point)> {
    let (dx, dy) = (u - x, v - y);
    let a = dx * dx + dy * dy;
    let b = dx * (x - cx) + dy * (y - cy);
    let c = (x - cx).powi(2) + (y - cy).powi(2) - (0.5 * d).powi(2);
    let t = (-b - (b * b - a * c).sqrt()) / a;
    (0.0..=2.0)
        .contains(&t)
        .then_some((t, [x + t * dx, y + t * dy]))
}

struct Approach<'a> {
    w: &'a Window,
    departure: f64,
    readout: f64,
}

#[derive(Default)]
struct Coverage {
    supported_pairs: usize,
    observed_pass: bool,
    isolated_entry: bool,
}

impl Approach<'_> {
    fn time(&self, t: f64, y: f64) -> f64 {
        t + self.readout * ((y + 0.5) / 1080. - 0.5)
    }

    fn scan(
        &self,
        pair: &[Value],
        shaft: bool,
        last_pair: bool,
        coverage: &mut Coverage,
    ) -> Option<Value> {
        let [a, b] = pair else { return None };
        let i = usize::try_from(a["frame_index"].as_u64()?).ok()?;
        let j = usize::try_from(b["frame_index"].as_u64()?).ok()?;
        let ta = *self.w.times.get(i)?;
        let tb = *self.w.times.get(j)?;
        let [cx, cy, d] = self.w.address;
        let dt = tb - ta;
        if j != i + 1
            || !(0.003..=0.0055).contains(&dt)
            || tb < self.departure - 3. * dt
            || tb > self.departure + self.readout.abs()
        {
            return None;
        }
        for (row, t) in [(a, ta), (b, tb)] {
            if !(0.40..=1.).contains(&row["confidence"].as_f64()?)
                || (row["time_s"].as_f64()? - t).abs() > 1e-6
            {
                return None;
            }
        }
        let [x, y] = point(&a["landmark_px"])?;
        let [u, v] = point(&b["landmark_px"])?;
        let (dx, dy) = (u - x, v - y);
        // Reject gross changes of component (often the head joining a shadow).
        let p = &a["silhouette"];
        let q = &b["silhouette"];
        let [ax, ay] = point(&p["center_px"])?;
        let [bx, by] = point(&q["center_px"])?;
        let ratio = q["area_px2"].as_f64()? / p["area_px2"].as_f64()?;
        if !(0.3..=7.0).contains(&(dx / d))
            || dy.abs() > 1.8 * d
            || (bx - ax - dx).hypot(by - ay - dy) > 0.55 * d
            || !(0.56..=1.8).contains(&ratio)
        {
            return None;
        }
        let prev = rows(a, shaft)?;
        let next = rows(b, shaft)?;
        if prev.len() < 6 || next.len() < 6 {
            return None;
        }
        let mut hits = Vec::new();
        let mut matched = 0;
        let mut crossed = 0;
        let mut used = vec![false; prev.len()];
        for &[xx, yy] in &next {
            if matched == prev.len() {
                break;
            }
            // Match nearby observed rows only. No shaft extension into the hosel.
            let (k, &[px, py]) =
                prev.iter()
                    .enumerate()
                    .filter(|(k, _)| !used[*k])
                    .min_by(|(_, a), (_, b)| {
                        (a[1] + dy - yy).abs().total_cmp(&(b[1] + dy - yy).abs())
                    })?;
            let err = (xx - px - dx).hypot(yy - py - dy);
            if err > 0.32 * d
                || (yy - py - dy).abs() > if shaft { 0.21 * d } else { 0.10 * d }
                || xx - px < 0.5 * dx
            {
                continue;
            }
            let t0 = self.time(ta, py);
            let t1 = self.time(tb, yy);
            if t1 > self.departure || t1 <= t0 {
                continue;
            }
            used[k] = true;
            matched += 1;
            // A negative diagnostic requires a *measured* pass. An extrapolated
            // miss, clipped approach or weak single-row hit is inconclusive.
            if px < cx - d / 2. && xx >= cx + d / 2. {
                crossed += 1
            }
            let Some((t, pt)) = entry([px, py], [xx, yy], self.w.address) else {
                continue;
            };
            let time = t0 + t * (t1 - t0);
            // Never continue a stale pair through a subsequent weak or
            // contradictory observation. The tracker ends short of the disk.
            if (!last_pair && t > 1.) || time > self.departure || time < self.departure - 3. * dt {
                continue;
            }
            hits.push((
                time,
                pt,
                t,
                yy,
                err,
                if t > 1. {
                    [t1, (2. * t1 - t0).min(self.departure)]
                } else {
                    [t0, t1]
                },
            ));
        }
        if matched < 4 || matched * 2 < prev.len().min(next.len()) {
            return None;
        }
        coverage.supported_pairs += 1;
        coverage.observed_pass |= crossed >= 3;
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let &(time, pt, t, yy, err, bounds) = hits.first()?;
        // A single noise spike on a moving edge must not determine entry.
        if !hits
            .iter()
            .skip(1)
            .any(|h| h.0 - time < 0.25 * dt && (h.3 - yy).abs() < 0.45 * d)
        {
            coverage.isolated_entry = true;
            return None;
        }
        let offset = 2. * (cy - pt[1]) / d;
        let region = if shaft {
            None
        } else {
            let top = q["box_ltrb_px"][1].as_f64()?;
            let bottom = q["box_ltrb_px"][3].as_f64()?;
            Some((yy - top) / (bottom - top))
        };
        let possible = match region {
            None => Some("shaft"),
            Some(f) if f >= 0.7 && offset > 0.35 => Some("top"),
            Some(f) if f >= 0.7 && offset.abs() <= 0.35 => Some("thin"),
            Some(f) if f <= 0.3 && offset < -0.35 => Some("sky"),
            _ => None,
        };
        Some(json!({"frame_indices":[i,j],"time_s":time,"point_px":pt,
            "extrapolated":t>1.,"extrapolation_frames":(t-1.).max(0.),
            "time_support_s":bounds,
            "ball_vertical_offset_radii":offset,"outline_fraction_from_top":region,
            "matched_rows":matched,"intersecting_rows":hits.len(),"motion_disagreement_px":err,
            "compatible_with":possible}))
    }
}

pub(super) fn inspect(w: &Window, head: &Value, ball: &[[f64; 5]], impact_s: Option<f64>) -> Value {
    let [cx, cy, d] = w.address;
    let readout = w.camera["readout_s"].as_f64().unwrap_or_default();
    let mut out = json!({"status":"insufficient_evidence","reason":"missing resting disk or credible departure",
        "time_s":null,"point_px":null,"ball_vertical_offset_radii":null,"contributor":null,
        "possibilities":[],"outline":null,"shaft":null,"physical_contact_confirmed":false,
        "difference_from_fit_s":null,"first_departure_s":null,"supported_pairs":{"outline":0,"shaft":0},
        "meaning":"First projected entry on resting disk, positive upward in image. Time support is one frame of sampling, not a confidence interval. Silhouette can include blur or shadow. Shaft centerline omits width. Depth, face coordinates and actual contact remain unknown."});
    if !(8.0..=160.0).contains(&d)
        || !(d / 2. ..1920. - d / 2.).contains(&cx)
        || !(d / 2. ..1080. - d / 2.).contains(&cy)
    {
        return out;
    }
    let Some(departure) = ball
        .iter()
        .filter(|r| {
            (0.35..=1.).contains(&r[4])
                && r[1] > cx + 0.5 * d
                && r[1] < 1920.
                && (0. ..1080.).contains(&r[2])
                && w.times.iter().any(|t| (t - r[0]).abs() < 1e-6)
        })
        .map(|r| r[0] + readout * ((r[2] + 0.5) / 1080. - 0.5))
        .min_by(f64::total_cmp)
    else {
        return out;
    };
    out["first_departure_s"] = json!(departure);
    let approach = Approach {
        w,
        departure,
        readout,
    };
    let mut observed_pass = false;
    let mut isolated_entry = false;
    let frames = head["frames"].as_array().map_or(&[][..], Vec::as_slice);
    let mut sources = Vec::new();
    let mut possibilities = Vec::new();
    for name in ["outline", "shaft"] {
        let mut coverage = Coverage::default();
        let best = frames
            .windows(2)
            .enumerate()
            .filter_map(|(i, pair)| {
                approach.scan(pair, name == "shaft", i + 2 == frames.len(), &mut coverage)
            })
            .min_by_key(|hit| hit["extrapolated"] == true);
        out["supported_pairs"][name] = json!(coverage.supported_pairs);
        observed_pass |= coverage.observed_pass;
        isolated_entry |= coverage.isolated_entry;
        if let Some(hit) = best {
            if !hit["compatible_with"].is_null() {
                possibilities.push(hit["compatible_with"].clone())
            }
            sources.push(name);
            out[name] = hit;
        }
    }
    if sources.is_empty() {
        if isolated_entry {
            out["reason"] = json!("isolated entry without neighboring support");
        } else if observed_pass {
            out["status"] = json!("no_projected_overlap");
            out["reason"] = json!("supported rows swept past disk without corroborated entry");
        } else if out["supported_pairs"]["outline"] != 0 || out["supported_pairs"]["shaft"] != 0 {
            out["reason"] = json!("no supported entry within one frame of approach evidence");
        } else {
            out["reason"] = json!("insufficient adjacent consistent motion near departure")
        }
        return out;
    }
    out["status"] = json!("projected_overlap");
    out["possibilities"] = json!(possibilities);
    if let [name] = sources[..] {
        out["reason"] = Value::Null;
        out["contributor"] = json!(name);
        for key in ["time_s", "point_px", "ball_vertical_offset_radii"] {
            out[key] = out[name][key].clone()
        }
        out["difference_from_fit_s"] =
            json!(impact_s.zip(out["time_s"].as_f64()).map(|(fit, t)| t - fit));
    } else {
        out["reason"] = json!("both outline and shaft project onto disk");
        out["contributor"] = json!("ambiguous");
    }
    out
}
