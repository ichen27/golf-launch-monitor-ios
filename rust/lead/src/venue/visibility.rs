//! Reproduce the paired Behind contrast study on the original outdoor
//! captures. This uses the known projected ball centre and radius.
use super::{
    check, media::Frame, replay::original, Path, Projection, Result, Stage, Value, IMPACT, P,
};
use crate::impact::contact::random::Rng;
use serde_json::json;
use std::{fs::File, io::Write};
pub(super) mod sensor;
use sensor::{ALBEDO, ELECTRONS, READ_NOISE, SIGMA};
const SEED: u32 = 122140;
const TRIALS: usize = 32;
const W: usize = 145;
const H: usize = 25;
const SHUTTER: f64 = 0.001;
const PAIRS: [&str; 3] = ["original", "daylight_noise", "dim_noise"];
const LIGHTS: [(&str, f64, Option<f64>); 6] = [
    ("day", 1., Some(1.)),
    ("dim", 0.25, Some(0.25)),
    ("half_lit", 0.25, Some(0.5)),
    ("lit", 0.25, Some(1.)),
    ("day_blank", 1., None),
    ("dim_blank", 0.25, None),
];

fn strip(frame: &Frame, xy: P) -> Result<(Vec<u8>, P)> {
    let rounded = P::new(xy.x.round_ties_even(), xy.y.round_ties_even());
    let start = rounded - P::new(72., 12.);
    if !xy.is_finite()
        || start.min_element() < 0.
        || start.x + W as f64 > frame.width as f64
        || start.y + H as f64 > frame.height as f64
    {
        return Err("diagnostic strip outside frame".into());
    }
    let mut data = Vec::with_capacity(W * H);
    for y in start.y as usize..start.y as usize + H {
        let i = y * frame.width + start.x as usize;
        for &[r, g, b] in &frame.pixels[i..i + W] {
            data.push(
                ((19595 * u32::from(r) + 38470 * u32::from(g) + 7471 * u32::from(b) + 32768) >> 16)
                    as u8,
            );
        }
    }
    Ok((data, xy - rounded))
}

fn median(v: &mut [f64]) -> f64 {
    let i = v.len() / 2;
    v.sort_unstable_by(f64::total_cmp);
    (v[(v.len() - 1) / 2] + v[i]) / 2.
}

fn measure(responses: &[[f64; 49]]) -> Value {
    let mut deltas = Vec::new();
    let mut thresholds = Vec::new();
    let mut controls = 0;
    #[cfg(test)]
    let mut bounds = [[0usize; 2]; 2];
    let mut hits = 0;
    for r in responses {
        let mut fit: [f64; 24] = std::array::from_fn(|i| r[1 + 2 * i]);
        let base = median(&mut fit);
        let mad = median(&mut fit.map(|v| (v - base).abs()));
        let threshold = (3. * 1.4826 * mad).max(5.);
        let d = (r[0] - base).abs();
        deltas.push(d);
        thresholds.push(threshold);
        hits += usize::from(d >= threshold);
        // A difference of a few ulps in the subpixel projection can move
        // a sample exactly on the 5-code boundary to either side.
        #[cfg(test)]
        for (i, &v) in r.iter().step_by(2).enumerate() {
            let band = &mut bounds[usize::from(i != 0)];
            let margin = (v - base).abs() - threshold;
            band[0] += usize::from(margin > 1e-10);
            band[1] += usize::from(margin >= -1e-10);
        }
        controls += r[2..]
            .iter()
            .step_by(2)
            .filter(|&&v| (v - base).abs() >= threshold)
            .count();
    }
    let metrics = json!({"contrast":median(&mut deltas),"threshold":median(&mut thresholds),
        "hit_fraction":hits as f64/responses.len() as f64,"control_hits":controls,
        "control_trials":responses.len()*24});
    #[cfg(test)]
    tests::record_bounds(bounds);
    metrics
}

struct Probes {
    disc: Vec<(usize, f64)>,
    total: f64,
    ring: Vec<usize>,
}
impl Probes {
    fn new(delta: P, radius: f64) -> Result<Self> {
        let mut disc = Vec::new();
        let mut ring = Vec::new();
        let mut total = 0.;
        for y in 0..H {
            for x in 0..H {
                let d = (x as f64 - 12. - delta.x).hypot(y as f64 - 12. - delta.y);
                let w = (radius + 0.5 - d).clamp(0., 1.);
                if w > 0. {
                    disc.push((y * W + x, w));
                    total += w;
                }
                if (radius + 1.5..=radius + 4.5).contains(&d) {
                    ring.push(y * W + x);
                }
            }
        }
        if disc.is_empty() || ring.is_empty() {
            return Err("ball does not fit the diagnostic window".into());
        }
        Ok(Self { disc, total, ring })
    }
    fn evaluate(&self, draws: &[u8]) -> Value {
        let mut values = Vec::with_capacity(self.ring.len());
        let responses = draws
            .as_chunks::<{ W * H }>()
            .0
            .iter()
            .map(|pixels| {
                std::array::from_fn(|i| {
                    let at = match i {
                        0 => 60,
                        1..=24 => 46 - 2 * (i - 1),
                        _ => 74 + 2 * (i - 25),
                    };
                    let target = self
                        .disc
                        .iter()
                        .map(|&(k, w)| pixels[at + k] as f64 * w)
                        .sum::<f64>()
                        / self.total;
                    values.clear();
                    values.extend(self.ring.iter().map(|&k| pixels[at + k] as f64));
                    target - median(&mut values)
                })
            })
            .collect::<Vec<_>>();
        measure(&responses)
    }
}

fn paired(row: &mut Value, frame: &Frame, center: Projection, rng: &mut Rng) -> Result<()> {
    let (pixels, delta) = strip(frame, center.pixel)?;
    let probes = Probes::new(delta, center.radius)?;
    row["original"] = probes.evaluate(&pixels);
    let linear = pixels.into_iter().map(sensor::linear).collect::<Vec<_>>();
    for (condition, gain) in [("daylight_noise", 1.), ("dim_noise", 0.25)] {
        row[condition] = probes.evaluate(&sensor::expose(&linear, gain, rng, TRIALS));
    }
    Ok(())
}

fn controlled(row: &mut Value, plate: &Frame, path: &[Projection], rng: &mut Rng) -> Result<()> {
    let center = path[path.len() / 2];
    let (pixels, delta) = strip(plate, center.pixel)?;
    let probes = Probes::new(delta, center.radius)?;
    let origin = center.pixel - delta;
    let samples = path
        .iter()
        .map(|p| (p.pixel - origin, p.radius))
        .collect::<Vec<_>>();
    let sphere = sensor::coverage(&samples)?;
    let background = pixels.into_iter().map(sensor::linear).collect::<Vec<_>>();
    for (name, scene, ball) in LIGHTS {
        let mut light = background.iter().map(|v| v * scene).collect::<Vec<_>>();
        if let Some(strength) = ball {
            for (i, (coverage, radiance)) in sphere.into_iter().enumerate() {
                let k = (4 + i / 17) * W + 64 + i % 17;
                light[k] = light[k] * (1. - coverage) + radiance * strength;
            }
        }
        row[name] = probes.evaluate(&sensor::expose(&sensor::blur(&light), 1., rng, TRIALS));
    }
    Ok(())
}

// A convex hull for each projected mesh, including the head and shaft.
fn intersects(mut points: Vec<P>, center: Projection) -> bool {
    points.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    points.dedup();
    if points.is_empty() {
        return false;
    }
    let mut hull = Vec::<P>::new();
    for reverse in [false, true] {
        let first = hull.len();
        if reverse {
            points.reverse();
        }
        for &p in &points {
            while hull.len() >= first + 2 {
                let a = hull[hull.len() - 2];
                let b = hull[hull.len() - 1];
                if (b - a).perp_dot(p - a) > 0. {
                    break;
                }
                hull.pop();
            }
            hull.push(p);
        }
        if hull.len() > 1 {
            hull.pop();
        }
    }
    let mut inside = hull.len() >= 3;
    for (i, &a) in hull.iter().enumerate() {
        let edge = hull[(i + 1) % hull.len()] - a;
        let offset = center.pixel - a;
        inside &= edge.perp_dot(offset) >= 0.;
        let t = offset.dot(edge) / edge.length_squared().max(1e-20);
        if (offset - edge * t.clamp(0., 1.)).length() <= center.radius + 1. {
            return true;
        }
    }
    inside
}

fn summarize(rows: &[Value], name: &str) -> Value {
    let mut hits = 0;
    let mut prefix = 0;
    let mut late = 0;
    let mut late_hits = 0;
    let mut controls = 0;
    let mut trials = 0;
    for (i, r) in rows.iter().enumerate() {
        let m = &r[name];
        let hit = r["club_overlap"] == false && m["hit_fraction"].as_f64().unwrap() > 0.5;
        let is_late = r["ms"].as_f64().unwrap() >= 500.;
        hits += usize::from(hit);
        if prefix == i && hit {
            prefix += 1;
        }
        late += usize::from(is_late);
        late_hits += usize::from(is_late && hit);
        controls += m["control_hits"].as_u64().unwrap();
        trials += m["control_trials"].as_u64().unwrap();
    }
    let continuous = if prefix == 0 {
        json!(0)
    } else {
        rows[prefix - 1]["ms"].clone()
    };
    json!({"hits":hits,"frames":rows.len(),"continuous_from_launch_ms":continuous,"late_hits":late_hits,
        "late_frames":late,"control_hits":controls,"control_trials":trials})
}

fn report(root: &Path, frames: &Path) -> Result<Value> {
    let receipt = check::preflight(root)?;
    let source = &frames.canonicalize().map_err(|e| e.to_string())?;
    let mut lights = json!({});
    for (key, scene, ball) in LIGHTS {
        lights[key] = json!([scene, ball]);
    }
    let mut result = json!({
        "release":receipt["release"],"camera":"Behind","fps":30,"independent_swings":1,
        "measure":"Contrast at known projected centre and radius. No detector or tracking inference.",
        "exposure":"Approximate linearization of tone-mapped luma. Dim is 0.25 times the light everywhere.",
        "limitations":"No new rendering, changing sky, auto-exposure or phone measurements. Noise trials repeat the same image.",
        "criterion":"Over half of trials exceed max(5 luma codes, 3 robust sigmas). Club overlaps count as misses. Prefix stops at first miss.",
        "seed":SEED,"trials":TRIALS,"white_electrons":ELECTRONS,"read_noise_electrons":READ_NOISE,
        "controlled_light":{
            "purpose":"Separate synthetic comparison only. Neither RTX observations nor training data.",
            "model":"White diffuse sphere on tick 4 background. Five shutter samples and 16 x 16 subpixel samples. Brightness varies independently for ball and scene.",
            "assumptions":"Fixed light on the ball throughout flight. No shadows cast onto the backdrop. Blank controls omit the ball. Same club exclusions and contrast criteria.",
            "albedo":ALBEDO,"shutter_seconds":SHUTTER,"blur_sigma_px":SIGMA,"scene_and_ball_irradiance":lights
        }
    });
    for (venue, group) in [("Fairway", "divot"), ("Range", "mats")] {
        check::capture(source, group, &Value::Null)?;
        let stage = Stage::open(root, venue)?;
        let camera = stage.camera("Behind")?;
        let background = original(source, venue, "Behind", 4.)?;
        let mut rows = Vec::new();
        let mut simulations = Vec::new();
        for t in check::ticks(false)
            .into_iter()
            .filter(|&t| t > IMPACT as f64)
        {
            let tick = t as usize;
            let path = [-0.4, -0.2, 0., 0.2, 0.4]
                .into_iter()
                .map(|dt| {
                    stage
                        .ball(t + dt * 240. * SHUTTER)
                        .map(|p| camera.project(p))
                })
                .collect::<Result<Vec<_>>>()?;
            if path.iter().any(|p| !p.inside) {
                return Err("missing outdoor projection".into());
            }
            let p = path[2];
            let crosses = stage.club(tick)?.iter().any(|mesh| {
                intersects(
                    mesh.iter()
                        .map(|&p| camera.project(p).pixel.as_vec2().as_dvec2())
                        .collect(),
                    p,
                )
            });
            let ms = ((t - IMPACT as f64) * 10000. / 240.).round_ties_even() / 10.;
            let mut observed =
                json!({"tick":tick,"ms":ms,"diameter_px":2.*p.radius,"club_overlap":crosses});
            let mut simulated = observed.clone();
            let frame = original(source, venue, "Behind", t)?;
            paired(
                &mut observed,
                &frame,
                p,
                &mut Rng::from_words([SEED, tick as u32, 0, 0]),
            )?;
            controlled(
                &mut simulated,
                &background,
                &path,
                &mut Rng::from_words([SEED, tick as u32, 1, 0]),
            )?;
            rows.push(observed);
            simulations.push(simulated);
        }
        let mut obs = json!({});
        let mut sim = json!({});
        for name in PAIRS {
            obs[name] = summarize(&rows, name);
        }
        for (name, _, _) in LIGHTS {
            sim[name] = summarize(&simulations, name);
        }
        result["venues"][venue] = json!({"summary":obs,"frames":rows});
        result["controlled_light"]["venues"][venue] = json!({"summary":sim,"frames":simulations});
    }
    Ok(result)
}

pub fn run(args: &[String]) -> Result<()> {
    let [release, frames, path] = args else {
        return Err("expected venue-visibility RELEASE FRAMES NEW_OUTPUT.json".into());
    };
    if Path::new(path).try_exists().map_err(|e| e.to_string())? {
        return Err("choose a fresh visibility report".into());
    }
    let study = report(Path::new(release), Path::new(frames))?;
    let mut file = File::create_new(path).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut file, &study).map_err(|e| e.to_string())?;
    writeln!(file).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
