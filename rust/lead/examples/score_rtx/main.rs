//! Score frozen app replays against prepare_rtx scene labels after inference.
//! See docs/LEAD-RTX-REPLAY.md for inputs, assumptions and comparison rules.
#![recursion_limit = "512"]
use serde_json::{json, Value as V};
use std::{
    collections::{BTreeMap as Map, BTreeSet as Set},
    env, fs,
    io::{BufRead, BufReader, Write},
    path::Path,
};

type R<T> = Result<T, Box<dyn std::error::Error>>;
type Errors = Map<String, f64>;
const YARD: f64 = 0.9144;
const METRICS: &str = "speed_mph elevation_deg direction_deg spin_rpm spin_axis_deg carry_yd
    side_yd forward_yd landing_2d_yd club_mph attack_deg path_deg face_deg toe_mm high_mm
    strike_2d_mm impact_ms launch_impact_ms height_cm ball_center_px diameter_px track_mean_px";

fn number(v: &V, path: &str) -> Option<f64> {
    v.pointer(path)?.as_f64().filter(|x| x.is_finite())
}
fn need(v: &V, path: &str) -> R<f64> {
    number(v, path).ok_or_else(|| format!("missing numeric field {path}").into())
}
fn text<'a>(v: &'a V, k: &str) -> R<&'a str> {
    v[k].as_str()
        .filter(|x| !x.is_empty())
        .ok_or_else(|| format!("missing string field {k}").into())
}
fn boolean(v: &V, k: &str) -> bool {
    v[k].as_bool().unwrap_or(false)
}
fn read(path: &Path) -> R<Map<String, V>> {
    let mut result = Map::new();
    for (n, line) in BufReader::new(fs::File::open(path)?).lines().enumerate() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let row: V = serde_json::from_str(&line)
            .map_err(|e| format!("{}:{}: {e}", path.display(), n + 1))?;
        let id = text(&row, "id")?.to_string();
        if result.insert(id.clone(), row).is_some() {
            return Err(format!("{}: duplicate id {id}", path.display()).into());
        }
    }
    if result.is_empty() {
        return Err(format!("empty file {}", path.display()).into());
    }
    Ok(result)
}

fn signed_error(metric: &str, pred: f64, truth: f64) -> f64 {
    let d = pred - truth;
    if metric.ends_with("_deg") {
        (d + 180.0).rem_euclid(360.0) - 180.0
    } else {
        d
    }
}

// Sensor trigger coordinates are 960x540 pixel centers. The render labels
// use 1920x1080. Undo rolling readout exactly once to recover the frame PTS.
fn track(r: &V, t: &V) -> Option<(usize, f64)> {
    let t0 = number(r, "/clip_t0")?;
    let event = number(r, "/live/event")?;
    let readout = number(r, "/live/readout")?;
    let fps = number(t, "/camera/clock_hz")?;
    let mut seen = Set::new();
    let mut errors = vec![];
    for obs in r.pointer("/live/observations")?.as_array()? {
        let (Some(x), Some(y), Some(time)) = (
            number(obs, "/pixel/x"),
            number(obs, "/pixel/y"),
            number(obs, "/time"),
        ) else {
            continue;
        };
        let frame = (event - t0 + time - readout * ((y + 0.5) / 540.0 - 0.5)) * fps;
        if frame < -0.001 || (frame.round() - frame).abs() > 0.01 {
            continue;
        }
        let index = frame.round() as usize;
        let truth = &t["frames"][index];
        if !boolean(truth, "ball_in_frame") || number(truth, "/tick")? <= 0.0 || !seen.insert(index)
        {
            continue;
        }
        errors.push(
            (x * 2.0 + 0.5 - number(truth, "/ball_px/0")?)
                .hypot(y * 2.0 + 0.5 - number(truth, "/ball_px/1")?),
        );
    }
    (!errors.is_empty()).then(|| {
        (
            errors.len(),
            errors.iter().sum::<f64>() / errors.len() as f64,
        )
    })
}

fn errors(r: &V, t: &V) -> R<Errors> {
    let mut e = Errors::new();
    for (pred, key) in [
        ("/launch/mph", "speed_mph"),
        ("/launch/elevation", "elevation_deg"),
        ("/launch/direction", "direction_deg"),
        ("/spin/rpm", "spin_rpm"),
        ("/spin/axisDegrees", "spin_axis_deg"),
        ("/club_mph", "club_mph"),
        ("/attack_deg", "attack_deg"),
        ("/path_deg", "path_deg"),
        ("/face_deg", "face_deg"),
        ("/toe_mm", "toe_mm"),
        ("/high_mm", "high_mm"),
    ] {
        if let (Some(a), Some(b)) = (number(r, pred), t[key].as_f64()) {
            e.insert(key.into(), signed_error(key, a, b));
        }
    }
    if let (Some(x), Some(y)) = (e.get("toe_mm"), e.get("high_mm")) {
        e.insert("strike_2d_mm".into(), x.hypot(*y));
    }
    if let Some(at) = number(r, "/impact_frame") {
        let target = need(t, "/impact_frame")? - need(t, "/first_frame")?;
        e.insert(
            "impact_ms".into(),
            (at - target) * 1000.0 / need(t, "/camera/clock_hz")?,
        );
    }
    if let (Some(at), Some(start)) = (number(r, "/launch/impactSeconds"), number(r, "/clip_t0")) {
        let target =
            (need(t, "/impact_frame")? - need(t, "/first_frame")?) / need(t, "/camera/clock_hz")?;
        e.insert("launch_impact_ms".into(), 1000. * (at - start - target));
    }
    if let Some(h) = number(r, "/height_m") {
        e.insert("height_cm".into(), (h - need(t, "/camera/eye/2")?) * 100.0);
    }
    if let (Some(x), Some(y)) = (number(r, "/lock/x"), number(r, "/lock/y")) {
        e.insert(
            "ball_center_px".into(),
            (2.0 * x + 0.5 - need(t, "/frames/0/ball_px/0")?)
                .hypot(2.0 * y + 0.5 - need(t, "/frames/0/ball_px/1")?),
        );
    }
    if let (Some(px), Some(target)) = (
        number(r, "/live/addressCheck/fittedDiameter"),
        number(t, "/diameter_px"),
    ) {
        e.insert("diameter_px".into(), 2.0 * px - target);
    }
    // The app and source use radial carry and signed rightward side.
    // The simulated shots are all forward, so the positive root is defined.
    if boolean(t, "background_swap") {
        return Ok(e);
    }

    if let (Some(pred), Some(value)) = (number(r, "/flight/carryYards"), number(t, "/carry_yd")) {
        e.insert("carry_yd".into(), pred - value);
    }
    if let (Some(pred), Some(value)) = (number(r, "/flight/sideYards"), number(t, "/landing_m/1")) {
        e.insert("side_yd".into(), pred - value / YARD);
    }
    if let (Some(c), Some(s), Some(radial), Some(x), Some(y)) = (
        number(r, "/flight/carryYards"),
        number(r, "/flight/sideYards"),
        number(t, "/carry_yd"),
        number(t, "/landing_m/0"),
        number(t, "/landing_m/1"),
    ) {
        if c < s.abs() - 1e-6 || x < 0.0 || (x.hypot(y) / YARD - radial).abs() > 0.01 {
            return Err("inconsistent carry, side or target coordinates".into());
        }
        let dx = (c * c - s * s).max(0.0).sqrt() - x / YARD;
        let dy = s - y / YARD;
        e.insert("forward_yd".into(), dx);
        e.insert("landing_2d_yd".into(), dx.hypot(dy));
    }
    Ok(e)
}

fn stats(values: &[f64]) -> V {
    if values.is_empty() {
        return json!({"n":0});
    }
    let mut abs = values.iter().map(|v| v.abs()).collect::<Vec<_>>();
    abs.sort_by(f64::total_cmp);
    let n = values.len() as f64;
    let q = |p: f64| abs[(n * p).ceil() as usize - 1];
    json!({"n":values.len(),"mae":abs.iter().sum::<f64>()/n,"mean_signed_error":values.iter().sum::<f64>()/n,
        "rmse":(values.iter().map(|a|a*a).sum::<f64>()/n).sqrt(),"p50_abs":q(0.50),"p90_abs":q(0.90),"max_abs":q(1.0)})
}
#[derive(Default)]
struct Replay {
    head: usize,
    shaft: usize,
    at_impact: bool,
}
fn replay(r: &V, t: &V) -> Replay {
    let mut observed = Replay::default();
    let Some(frames) = r["replay"]["frames"].as_array() else {
        return observed;
    };
    for frame in frames {
        let head = number(frame, "/head/x").is_some() && number(frame, "/head/y").is_some();
        observed.head += head as usize;
        observed.shaft += number(frame, "/shaftDegrees").is_some() as usize;
        if let (Some(time), Some(start), Some(impact), Some(first), Some(fps)) = (
            number(frame, "/time"),
            number(r, "/clip_t0"),
            number(t, "/impact_frame"),
            number(t, "/first_frame"),
            number(t, "/camera/clock_hz"),
        ) {
            observed.at_impact |= head && ((time - start) * fps - (impact - first)).abs() < 0.01;
        }
    }
    observed
}

struct Score {
    case: V,
    flags: Map<&'static str, bool>,
    errors: Errors,
    reason: Option<String>,
}

impl Score {
    fn label(&self, k: &str) -> &str {
        self.case[k].as_str().unwrap_or_default()
    }
    fn case_key(&self) -> (&str, &str, &str) {
        (
            self.label("truth_id"),
            self.label("condition"),
            self.label("id"),
        )
    }
    fn groups(&self) -> Vec<(&str, &str)> {
        let mut groups = vec![("all", "all"), ("condition", self.label("condition"))];
        if self.flags["negative"] {
            groups.push(("negative", "all"));
        } else {
            groups.push(("positive", "all"));
            for key in [
                "pose",
                "pose_group",
                "angle",
                "area",
                "venue",
                "split",
                "mount",
            ] {
                groups.push((key, self.label(key)));
            }
            groups.push(("source_clip", self.label("clip_id")));
            groups.push((
                "surface",
                if self.flags["background_swap"] {
                    "background_swap"
                } else {
                    "source_venue"
                },
            ));
        }
        groups
    }
}
fn pose_group(pose: &str) -> &'static str {
    match pose {
        "00" | "01" => "center",
        "02" | "03" | "04" | "05" => "standard_corners",
        "06" | "07" | "08" | "09" => "standard_edges",
        "10" | "11" | "12" | "13" => "extended_corners",
        "14" | "15" => "extended_center",
        "16" | "17" => "far_edges",
        _ => "other",
    }
}
fn score_row(policy: &str, id: &str, input: &V, r: V, truth: &Map<String, V>) -> R<Score> {
    let source = input["truth_id"]
        .as_str()
        .or_else(|| input["scene_id"].as_str())
        .unwrap_or(id);
    let truth_id = if truth.contains_key(source) {
        source
    } else {
        source
            .split(['-', '_', ':'])
            .find(|k| truth.contains_key(*k))
            .ok_or_else(|| format!("unrecognized id {id}, provide truth_id for renamed inputs"))?
    };
    let t = &truth[truth_id];
    let still = boolean(input, "stationary") || boolean(&r, "stationary");
    let condition = if let Some(s) = input["condition"].as_str() {
        s
    } else if id.contains("empty") {
        "empty"
    } else if still || id.contains("still") {
        "stationary"
    } else {
        "swing"
    };
    let negative = still
        || boolean(input, "negative")
        || matches!(
            condition,
            "empty"
                | "empty_mat"
                | "stationary"
                | "occlusion_only"
                | "no_swing"
                | "negative"
                | "still"
                | "no_ball"
                | "two_balls"
        );
    let c = &t["camera"];
    if need(c, "/clock_hz")? != 240. {
        return Err(format!("{id}: expected 240 Hz").into());
    }
    for k in ["focal", "pitch_deg", "roll_deg"] {
        if let Some(number) = r[k].as_f64() {
            let expected = c[k]
                .as_f64()
                .ok_or_else(|| format!("missing {id} camera {k}"))?;
            if (number - expected).abs() > 0.0001 {
                return Err(format!("{id}: camera mismatch {k}").into());
            }
        }
    }
    if let Some(n) = r["input_frames"].as_i64().filter(|_| !negative) {
        if n != need(t, "/last_frame")? as i64 - need(t, "/first_frame")? as i64 + 1 {
            return Err(format!("{id}: truncated swing input {n}").into());
        }
    }
    let pitch = need(c, "/pitch_deg")?;
    let roll = need(c, "/roll_deg")?.abs();
    let x = need(t, "/address_x")?;
    let y = need(t, "/address_y")?;
    let in_old = (0.30..=0.37).contains(&x) && (0.50..=0.66).contains(&y);
    let angle = if (45.0..=75.0).contains(&pitch) && roll <= 1.5 {
        "standard"
    } else if (38.0..=47.0).contains(&pitch) && roll <= 6.0 {
        "extended"
    } else {
        "outside"
    };

    let mut errors = Errors::new();
    let mut matched_frames = None;
    if !negative {
        errors = self::errors(&r, t)?;
        if let Some((n, mae)) = track(&r, t) {
            matched_frames = Some(n);
            errors.insert("track_mean_px".into(), mae);
        }
    }
    let pose = truth_id.chars().skip(1).collect::<String>();
    let observed = replay(&r, t);
    let swap = boolean(t, "background_swap");
    let head = !negative && observed.at_impact;
    let launch = r["launch"].is_object();
    let flight = r["flight"].is_object();
    let case = json!({
        "id":id,"truth_id":truth_id,"policy":policy,"report":r["report"],"condition":condition,
        "negative":negative,"split":text(t,"split")?,"pose":pose,"pose_group":pose_group(&pose),
        "mount":text(c,"mount")?,"angle":angle,"area":if in_old{"original"}else{"outside_original"},
        "clip_id":text(t,"clip_id")?,"source_group":t["source_group"],"venue":text(t,"venue")?,
        "background_swap":swap,"x":x,"y":y,"diameter_px":t["diameter_px"],"room_diameters":t["room_diameters"],
        "stage":r["stage"],"issue":r["issue"],"prompt":r["box_prompt"],"setup_issue":r["setup_issue"],
        "calibrated":boolean(&r,"calibrated"),"armed":boolean(&r,"armed"),"ready":boolean(&r,"ready"),
        "triggered":boolean(&r,"triggered"),"saved":boolean(&r,"saved"),"reopened":boolean(&r,"reopened"),
        "spin_source":r["spin"]["source"],"used_optical_spin":r["flight"]["usedOpticalSpin"],
        "lead_head_frames":observed.head,"lead_shaft_frames":observed.shaft,"head_at_impact":head,
        "launch":launch,"flight":flight,"observations":r["observations"],"matched_track_frames":matched_frames,
        "errors":errors
    });
    let mut flags = Map::from([
        ("launch", launch),
        ("flight", flight),
        ("negative", negative),
        ("background_swap", swap),
        ("head_at_impact", head),
        ("shaft_track", observed.shaft > 0),
        ("head_track", observed.head > 0),
        ("native_playback", boolean(&r, "native_playback")),
        (
            "stored_camera_relative",
            boolean(&r, "stored_camera_relative"),
        ),
        ("estimated_spin", r["spin"]["source"] == "estimated"),
        (
            "optical_spin_used",
            boolean(&r["flight"], "usedOpticalSpin"),
        ),
        ("spin", r["spin"]["rpm"].is_number()),
        ("club", r["club_mph"].is_number()),
        ("face", r["face_deg"].is_number()),
        ("impact", r["impact_frame"].is_number()),
        (
            "face_at_limit",
            number(&r, "/face_deg").is_some_and(|x| x.abs() >= 15.99999),
        ),
        ("false_trigger", negative && boolean(&r, "triggered")),
        ("false_launch", negative && launch),
        ("false_flight", negative && flight),
        (
            "endpoints_eligible",
            !negative && !swap && t["landing_m"].is_array() && t["carry_yd"].is_number(),
        ),
    ]);
    for key in [
        "calibrated",
        "armed",
        "ready",
        "triggered",
        "saved",
        "reopened",
    ] {
        flags.insert(key, boolean(&case, key));
    }
    let stage = r["stage"].as_str().unwrap_or("unknown");
    let reason = if stage != "flight"
        && (!negative || flags["triggered"] || matches!(stage, "missing_result" | "harness_error"))
    {
        let prompt = if stage == "trigger" {
            "final_prompt"
        } else {
            "box_prompt"
        };
        Some(
            ["error", "issue", "setup_issue", prompt]
                .iter()
                .find_map(|k| r[*k].as_str())
                .unwrap_or(stage)
                .to_string(),
        )
    } else {
        None
    };
    Ok(Score {
        case,
        flags,
        errors,
        reason,
    })
}

fn report(rows: &[&Score]) -> V {
    let mut counts = Map::from([("n", rows.len())]);
    let mut stages = Map::new();
    let mut issues = Map::new();
    for row in rows {
        for (&key, &set) in &row.flags {
            *counts.entry(key).or_insert(0) += usize::from(set);
        }
        *stages
            .entry(row.case["stage"].as_str().unwrap_or("unknown"))
            .or_insert(0) += 1;
        if let Some(issue) = &row.reason {
            *issues.entry(issue).or_insert(0) += 1;
        }
    }
    let distinct = |key: &str| {
        rows.iter()
            .filter_map(|r| r.case[key].as_str())
            .collect::<Set<_>>()
            .len()
    };
    let mut errors = Map::new();
    for key in METRICS.split_ascii_whitespace() {
        let values = rows
            .iter()
            .filter_map(|r| r.errors.get(key).copied())
            .collect::<Vec<_>>();
        errors.insert(key, stats(&values));
    }
    json!({"counts":counts,"stages":stages,"issues":issues,"clips":distinct("clip_id"),
        "source_groups":distinct("source_group"),"mounts":distinct("mount"),"errors":errors})
}
fn matched(a: &[&Score], b: &[&Score]) -> V {
    let left: Map<_, _> = a.iter().map(|s| (s.case_key(), *s)).collect();
    let right: Map<_, _> = b.iter().map(|s| (s.case_key(), *s)).collect();
    let mut c = Map::new();
    let mut common: Map<String, (Vec<f64>, Vec<f64>)> = Map::new();
    let mut changes = vec![];
    let mut n = 0;
    for (key, x) in left.iter() {
        let Some(y) = right.get(key) else { continue };
        n += 1;
        let mut diff = Map::new();
        for metric in [
            "calibrated",
            "ready",
            "triggered",
            "saved",
            "launch",
            "flight",
        ] {
            let (p, q) = (x.flags[metric], y.flags[metric]);
            let state = match (p, q) {
                (true, true) => "both",
                (true, false) => "lost",
                (false, true) => "gained",
                (false, false) => "neither",
            };
            if p != q {
                diff.insert(metric, state);
            }
            *c.entry(format!("{metric}_{state}")).or_insert(0) += 1;
        }
        if !diff.is_empty() {
            changes.push(json!({"id":x.label("id"),"changed":diff}));
        }
        for (k, v) in &x.errors {
            if let Some(w) = y.errors.get(k) {
                let pair = common.entry(k.to_owned()).or_default();
                pair.0.push(*v);
                pair.1.push(*w);
            }
        }
    }
    let errors: Map<_, _> = common
        .iter()
        .map(|(k, (x, y))| {
            let delta =
                x.iter().zip(y).map(|(x, y)| y.abs() - x.abs()).sum::<f64>() / x.len() as f64;
            (
                k,
                json!({"n":x.len(),"first":stats(x),"second":stats(y),"mae_change":delta}),
            )
        })
        .collect();
    json!({"common_n":n,"first_only":left.len()-n,"second_only":right.len()-n,
           "counts":c,"changes":changes,"paired_errors":errors})
}

fn report_labels(reports: &Path, args: &[String]) -> R<Vec<(String, String)>> {
    let mut labels: Vec<(String, String)> = Vec::new();
    if args.is_empty() {
        for entry in fs::read_dir(reports)? {
            let f = entry?.path();
            if f.extension().and_then(|s| s.to_str()) == Some("jsonl") {
                let label = f
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or("bad file label")?;
                let policy = label.split_once('-').map_or(label, |p| p.0);
                if policy != "harness" {
                    labels.push((policy.into(), label.into()));
                }
            }
        }
        labels.sort();
    } else {
        for arg in args {
            let (policy, label) = arg
                .split_once('=')
                .ok_or("expected POLICY=report_basename")?;
            labels.push((policy.into(), label.trim_end_matches(".jsonl").to_owned()));
        }
    }
    if labels.is_empty() {
        return Err("no reports selected".into());
    }
    Ok(labels)
}

fn main() -> R<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [manifest, dir, output, rest @ ..] = &args[..] else {
        return Err(
            "usage: score_rtx manifest.jsonl reports_dir output_dir [POLICY=stem ...]".into(),
        );
    };
    let truth = read(Path::new(manifest))?;
    let reports = Path::new(dir);
    let out = Path::new(output);
    let labels = report_labels(reports, rest)?;
    let mut rows = Vec::new();
    let mut unique = Set::new();
    let mut names = vec![];
    let mut inputs = Map::new();
    for (policy, label) in &labels {
        if policy.is_empty() || label.contains('/') || label.is_empty() {
            return Err("invalid report label".into());
        }
        if !names.contains(policy) {
            names.push(policy.clone());
        }
        let mut objects = read(&reports.join(format!("{label}.jsonl")))?;
        let spec_path = reports.join(format!("{label}-input.json"));
        let specs: Vec<V> = if spec_path.is_file() {
            serde_json::from_slice(&fs::read(spec_path)?)?
        } else {
            objects.keys().map(|id| json!({"id":id})).collect()
        };
        for input in specs {
            let id = text(&input, "id")?;
            if !unique.insert((policy.clone(), id.to_owned())) {
                return Err(format!("duplicate id {id} for {policy}, label separate iterations with different policy names").into());
            }
            let mut r = objects
                .remove(id)
                .unwrap_or_else(|| json!({"id":id,"stage":"missing_result"}));
            r["report"] = json!(label);
            let s = score_row(policy, id, &input, r, &truth)?;
            let key = (
                s.label("truth_id").to_owned(),
                s.label("condition").to_owned(),
                id.to_owned(),
            );
            let fields = inputs.entry(key).or_insert_with(Map::new);
            for k in "file format address_frame warmup_blocks hold_tail exposure_s tee_mm club stationary".split_ascii_whitespace() {
                let Some(value)=input.get(k) else{ continue };
                if fields.insert(k,value.clone()).is_some_and(|prior| prior!=*value) {
                    return Err(format!("{id}: unequal {k} in paired runs").into());
                }
            }
            rows.push(s);
        }
        if !objects.is_empty() {
            return Err(format!("{label}: output IDs absent from its input list").into());
        }
    }
    fs::create_dir_all(out)?;
    let mut scored = fs::File::create(out.join("scored.jsonl"))?;
    let mut groups: Map<(&str, &str, &str), Vec<&Score>> = Map::new();
    let mut summary =
        json!({"schema":"dimple-box-score-v1","reports":labels,"policies":{},"paired":{}});
    for s in &rows {
        for (axis, value) in s.groups() {
            groups
                .entry((s.label("policy"), axis, value))
                .or_default()
                .push(s);
        }
        writeln!(scored, "{}", s.case)?;
    }
    for ((policy, axis, value), g) in groups {
        let group = report(&g);
        if axis == "positive" || axis == "negative" {
            let c = &group["counts"];
            println!("{policy} {axis} n={} calibrated={} ready={} triggers={} saved={} reopened={} launch={} flight={} speed_MAE={} landing2D_MAE={} endpoint_n={}",
                c["n"],c["calibrated"],c["ready"],c["triggered"],c["saved"],c["reopened"],c["launch"],c["flight"],
                group["errors"]["speed_mph"]["mae"],group["errors"]["landing_2d_yd"]["mae"],group["errors"]["landing_2d_yd"]["n"]);
        }
        summary["policies"][policy][axis][value] = group;
    }
    for (i, a) in names.iter().enumerate() {
        for b in &names[(i + 1)..] {
            for (condition, neg) in [("positive", false), ("negative", true)] {
                let get = |p: &str| {
                    rows.iter()
                        .filter(|s| s.label("policy") == p && s.flags["negative"] == neg)
                        .collect::<Vec<_>>()
                };
                summary["paired"][format!("{a}__{b}")][condition] = matched(&get(a), &get(b));
            }
        }
    }
    fs::write(
        out.join("summary.json"),
        serde_json::to_vec_pretty(&summary)?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
