//! Offline clock recovery near a causal notification. The visual search can
//! examine six later frames. An approaching club is a projected timing cue.
//! Timing tolerances are engineering assumptions, not calibrated probabilities.
use super::*;
use crate::zones::{SIDE, SIZE};
use glam::DVec2 as P;
mod visual;
use visual::{observe, reference, Observation};
#[cfg(test)]
mod tests;

/// Mono PCM on the camera's time base. Omit audio if the synchronization or
/// acoustic and recorder delays have not been measured.
pub struct Audio {
    pub samples: Vec<f64>,
    pub sample_rate: f64,
    pub start_s: f64,
    pub latency_s: f64,
    pub propagation_s: f64,
    pub sync_s: f64,
}
type Cue = (f64, f64, f64);
impl Audio {
    fn onset(&self, start: f64, end: f64) -> Result<Option<Cue>> {
        let rate = self.sample_rate;
        let delay = self.latency_s + self.propagation_s;
        if [rate, self.sync_s, delay, self.start_s]
            .iter()
            .any(|v| !v.is_finite())
            || rate < 8000.
            || self.propagation_s < 0.
            || self.sync_s < 0.
        {
            return Err("invalid audio timing".into());
        }
        let origin = self.start_s - delay;
        let i = ((start - origin) * rate).floor() as usize;
        let j = self
            .samples
            .len()
            .min(((end - origin) * rate).ceil() as usize);
        let base = (0.015 * rate).round_ties_even() as usize;
        if i < base || i >= j || self.sync_s * HZ > 0.5 {
            return Ok(None);
        }
        let data = &self.samples[i - base..j];
        if data.iter().any(|v| !v.is_finite()) {
            return Ok(None);
        }
        let width = 2.max((0.0003 * rate).round_ties_even() as usize);
        let mut delta = vec![0.];
        delta.extend(data.windows(2).map(|p| (p[1] - p[0]).powi(2)));
        let power = (0..data.len())
            .map(|k| delta[(k + 1).saturating_sub(width)..=k].iter().sum::<f64>())
            .collect::<Vec<_>>();
        let floor = power[width..base].iter().sum::<f64>() / (base - width) as f64;
        let window = &power[base..];
        let height = window.iter().copied().fold(0., f64::max);
        if !height.is_finite() || height <= 40. * floor {
            return Ok(None);
        }
        let strong = |x: &f64| *x >= 0.25 * height;
        let duration =
            window.iter().rposition(strong).unwrap() - window.iter().position(strong).unwrap();
        if duration as f64 > 0.004 * rate {
            return Ok(None);
        }
        let onset = window
            .iter()
            .position(|&v| v >= (12. * floor).max(height * 0.08))
            .unwrap();
        let snr = 10. * (height / floor.max(height * 1e-12)).log10();
        Ok(Some((
            (origin + (i + onset) as f64 / rate) * HZ,
            self.sync_s * HZ + 0.1,
            snr,
        )))
    }
}
fn approach(t: &[f64], obs: &[Observation], last: usize, end: usize, r: f64) -> Option<Cue> {
    let mut best: Option<Cue> = None;
    for k in 1.max(last).max(end.saturating_sub(4))..end {
        let (d0, d1) = (obs[k - 1].edge, obs[k].edge);
        if d1 > 3.3 * r || !d0.is_finite() {
            continue;
        }
        let dt = t[k] - t[k - 1];
        let speed = (d0 - d1) / dt;
        if dt > 2.25 || !(1.5 < speed && speed < 135.) {
            continue;
        }
        let lag = (d1 - r).max(0.) / speed;
        let width = 0.5 + r / speed + 0.16 * lag;
        if lag <= 1.3
            && t[k] + lag <= t[end] + 0.45
            && width <= 1.4
            && best.is_none_or(|b| width < b.1)
        {
            best = Some((t[k] + lag, width, speed))
        }
    }
    best
}
struct Track {
    tick: f64,
    spread: f64,
    first: usize,
    count: usize,
    speed: Option<f64>,
}
fn track(obs: &[Observation], t: &[f64], p: P, r: f64, last: usize) -> Option<Track> {
    let mut best = None;
    let mut score = f64::INFINITY;
    for i in last + 1..t.len() {
        if t[i] - t[last] > 30. {
            break;
        }
        for &a in &obs[i].paths {
            let v = a - p;
            for j in i + 1..(i + 4).min(t.len()) {
                let dt = t[j] - t[i];
                if dt > 3.1 {
                    break;
                }
                for &b in &obs[j].paths {
                    let velocity = (b - a) / dt;
                    let speed = velocity.length();
                    if !(3. < speed && speed < 135.) {
                        continue;
                    }
                    let lag = v.dot(velocity) / speed.powi(2);
                    let tick = t[i] - lag;
                    let residual = (v - velocity * lag).length();
                    if !(0.15 < lag
                        && lag <= 4.25
                        && tick >= t[last] - 0.65
                        && residual < r + 0.05 * v.length())
                    {
                        continue;
                    }
                    let mut count = 2;
                    if j + 1 < t.len() {
                        let dt3 = t[j + 1] - t[j];
                        if obs[j + 1]
                            .paths
                            .iter()
                            .any(|&c| (c - b - velocity * dt3).length() < r + 0.23 * speed * dt3)
                        {
                            count += 1
                        }
                    }
                    let spread = 0.2
                        + 0.12 * lag
                        + 0.08 * (dt - 1.)
                        + (residual + r / 4.) / speed
                        + 0.02 * (t[i] - t[last] - 3.).max(0.);
                    let loss = spread - 0.3 * count as f64 + 0.1 * (i - last) as f64;
                    if loss < score {
                        score = loss;
                        best = Some(Track {
                            tick,
                            spread,
                            first: i,
                            count,
                            speed: Some(speed),
                        })
                    }
                }
            }
        }
    }
    let i = last + 1;
    if best.is_none()
        && i < t.len()
        && t[i] - t[last] <= 1.25
        && obs[i].paths.iter().any(|a| a.distance(p) > 3. * r)
    {
        return Some(Track {
            tick: (t[last] + t[i]) / 2.,
            spread: 0.65,
            first: i,
            count: 1,
            speed: None,
        });
    }
    best
}
fn rejected(mut out: Value, reason: &str) -> Value {
    out["reason"] = json!(reason);
    out
}
#[derive(Clone, Copy)]
pub struct Timing<'a> {
    pub fps: f64,
    pub times: Option<&'a [f64]>,
    pub audio: Option<&'a Audio>,
    pub address: Option<[f64; 2]>,
}
impl Default for Timing<'_> {
    fn default() -> Self {
        Self {
            fps: HZ,
            times: None,
            audio: None,
            address: None,
        }
    }
}
pub fn estimate(rgb: &[u8], trigger: usize, timing: Timing<'_>) -> Result<Value> {
    let (frames, extra) = rgb.as_chunks::<SIZE>();
    let n = frames.len();
    let Timing {
        fps,
        times,
        audio,
        address,
    } = timing;
    if !extra.is_empty()
        || trigger >= n
        || !fps.is_finite()
        || fps <= 0.
        || address.is_some_and(|p| p.iter().any(|v| !v.is_finite()))
    {
        return Err("invalid camera stream, trigger, frame rate or address".into());
    }
    let ticks = if let Some(times) = times {
        if times.len() != n
            || times.windows(2).any(|w| w[1] <= w[0])
            || times.iter().any(|v| !v.is_finite())
        {
            return Err("invalid camera timestamps".into());
        }
        times.iter().map(|v| v * HZ).collect::<Vec<_>>()
    } else {
        (0..n).map(|k| k as f64 / fps * HZ).collect()
    };
    let start = ticks.partition_point(|&x| x < ticks[trigger] - 40.1);
    let end = ticks.partition_point(|&x| x < ticks[trigger] + 6.1);
    let trigger = trigger - start;
    let t = &ticks[start..end];
    let frames = &frames[start..end];
    let index = |tick: f64| {
        let i = t.partition_point(|&v| v < tick);
        if i == 0 {
            start as f64
        } else if i == t.len() {
            (end - 1) as f64
        } else {
            (start + i - 1) as f64 + (tick - t[i - 1]) / (t[i] - t[i - 1])
        }
    };
    let mut out = json!({"frame":null,"accepted":false,"uncertainty":null,"reason":"no_lock","visual":null,"club":null,"audio":null,"conflicts":[],"last_visible":null,"n_outbound":0,"mode":null});
    if trigger < 2 {
        return Ok(out);
    }
    let Some(lock) = reference(frames, trigger, address.map(P::from_array))? else {
        return Ok(out);
    };
    let radius = lock.radius;
    out["address"] = json!([
        lock.point.x as usize,
        lock.point.y as usize,
        radius as usize
    ]);
    let Some(obs) = observe(frames, &lock) else {
        return Ok(rejected(out, "unstable_background"));
    };
    let mut visible = obs
        .iter()
        .enumerate()
        .filter_map(|(i, o)| o.present.then_some(i));
    let Some(last) = visible.next_back() else {
        return Ok(out);
    };
    if visible.next().is_none() {
        return Ok(out);
    }
    out["last_visible"] = json!(start + last);
    if last + 2 >= t.len() {
        return Ok(rejected(out, "ball_present_or_short_tail"));
    }
    let Some(Track {
        tick,
        spread,
        first,
        count,
        speed,
    }) = track(&obs, t, lock.point, radius, last)
    else {
        return Ok(rejected(out, "no_outbound"));
    };
    out["visual"] = json!(index(tick));
    out["n_outbound"] = json!(count);
    out["ball_px_per_frame"] = json!(speed.map(|v| v * HZ / fps));
    out["mode"] = json!(if count > 1 { "trajectory" } else { "bracket" });
    let mut cues = vec![("visual", tick, spread)];
    if let Some((time, width, speed)) = approach(t, &obs, last, first, radius) {
        cues.push(("club", time, width));
        out["club"] = json!(index(time));
        out["club_px_per_frame"] = json!(speed * HZ / fps);
    }
    if let Some(audio) = audio {
        if let Some((time, width, snr)) = audio.onset(
            (t[last] - 2.).max(tick - 4.) / HZ,
            (t[first] + 2.).min(tick + 4.) / HZ,
        )? {
            cues.push(("audio", time, width));
            out["audio"] = json!(index(time));
            out["audio_snr_db"] = json!(snr);
        }
    }
    if tick < t[trigger] - 12. {
        let near = obs
            .iter()
            .zip(t)
            .filter(|(o, v)| o.edge < 3. * radius && (t[trigger] - 10. ..=t[trigger]).contains(v))
            .count();
        if tick < t[trigger] - 30. || count < 2 || near < 2 {
            return Ok(rejected(out, "stale_motion"));
        }
    }
    if count == 2 && t[first] - t[last] > 12. && cues.len() == 1 {
        return Ok(rejected(out, "uncorroborated_cover"));
    }
    if count == 1 && cues.len() == 1 {
        return Ok(rejected(out, "uncorroborated_bracket"));
    }
    let mut conflicts = vec![];
    let (mut sum, mut weight) = (0., 0.);
    for &(name, time, width) in &cues {
        if (time - tick).abs() > 1.25f64.max(width + spread) {
            conflicts.push(name)
        }
        let w = 1. / width.max(0.2).powi(2);
        weight += w;
        sum += time * w;
    }
    if !conflicts.is_empty() {
        out["conflicts"] = json!(conflicts);
        return Ok(rejected(out, "conflicting_cues"));
    }
    let result = sum / weight;
    let uncertainty = cues
        .iter()
        .map(|(_, time, _)| (time - result).abs())
        .fold(1. / weight.sqrt(), f64::max);
    out["uncertainty"] = json!(uncertainty * fps / HZ);
    if !(t[last] - 0.55..t[first]).contains(&result)
        || uncertainty > 1.
        || t[last..=first].windows(2).any(|v| v[1] - v[0] > 2.5)
    {
        return Ok(rejected(out, "uncertain_timing"));
    }
    out["accepted"] = json!(true);
    out["frame"] = json!(index(result));
    out["reason"] = json!("accepted");
    Ok(out)
}
