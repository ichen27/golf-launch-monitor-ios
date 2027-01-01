//! Three separate phases. Only scoring accepts the TrackMan results.
pub mod contact;
pub mod observed;
pub mod overlay;
mod pose_chart;
pub mod pose_study;
mod sensor;
pub mod strike_review;
pub mod through;
use super::{
    generate::{checked, sha, string},
    Result,
};
use lead::{
    camera_main, compact, field,
    fusion::{Example, Heads, Input},
    source::Delivery,
    tracker::Tracker,
};
use sensor::Sensor;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
const FIT: &str = "2e825c40d1094189c11da5bc564a182474e4570090f377c273577a3a54d04f70";
const AREA: usize = camera_main::WIDTH * camera_main::HEIGHT;
const MAIN_WEIGHTS: &str = "lead-four-main-1080-v1";
fn json_file(file: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}
fn save(file: &Path, v: &impl Serialize) -> Result<String> {
    use std::io::Write;
    let bytes = serde_json::to_vec(v)?;
    fs::File::create_new(file)?.write_all(&bytes)?;
    Ok(sha(&bytes))
}
#[derive(Serialize, Deserialize)]
struct Weights {
    schema: String,
    collection: String,
    tracker: Tracker,
    heads: Heads,
}
struct Clip {
    pixels: Vec<u8>,
    cam: Value,
    labels: Vec<Value>,
    times: Vec<f64>,
    address: [f64; 3],
    t0: f64,
}
fn read_clip(dir: &Path, case: &Value, n: usize) -> Result<Clip> {
    let manifest = json_file(&dir.join("manifest.json"))?;
    for (key, field) in [
        ("clip_id", "id"),
        ("split", "split"),
        ("motion_id", "motion"),
    ] {
        if manifest[key] != case[field] {
            return Err("mismatched capture split".into());
        }
    }
    if manifest["schema"] != "dimple-lead-main-review-v1"
        || manifest["diagnostic"] != false
        || manifest["renderer"] != "Storm instantaneous"
    {
        return Err("diagnostic or wrong clock".into());
    }
    let labels: Value = serde_json::from_slice(&checked(
        &dir.join("targets.json"),
        &manifest["targets_sha256"],
    )?)?;
    camera_main::require(&labels["camera"])?;
    let mut pixels = compact::read_main(dir, string(&manifest["pixels_sha256"])?)?;
    let frames = labels["frames"]
        .as_array()
        .filter(|v| v.len() == 37)
        .ok_or("bad frame count")?;
    // Vary both the number of pre-shot frames and time zero. Supply the same
    // type of resting-ball reference as the calibration step on real windows.
    let start = n * 3 % 5;
    let stop = 37 - (n * 7 % 4);
    let t0 = ((n * 37 % 17) as f64 - 8.) / 1800.;
    let times = (start..stop)
        .map(|i| t0 + (i as f64 - 12.) / 240.)
        .collect();
    pixels.copy_within(start * AREA..stop * AREA, 0);
    pixels.truncate((stop - start) * AREA);
    Ok(Clip {
        pixels,
        cam: labels["camera"].clone(),
        address: serde_json::from_value(frames[0]["ball_px"].clone())?,
        labels: frames[start..stop].to_vec(),
        times,
        t0,
    })
}
fn example(scene: &Value, input: Input, time: f64) -> Result<Example> {
    let club = &scene["club"];
    Ok(Example {
        input,
        delivery: serde_json::from_value::<Delivery>(club["delivery"].clone())?.values(),
        launch: serde_json::from_value(club["separation_mph_deg_deg_rpm_deg"].clone())?,
        time,
    })
}
struct Noise(u64);
impl Noise {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.0 >> 32) as f64 / 4294967296.
    }
    fn signed(&mut self) -> f64 {
        self.unit() + self.unit() + self.unit() - 1.5
    }
}
fn perturb(scene: &Value, noise: &mut Noise) -> Result<Example> {
    let labels = scene["frames"].as_array().ok_or("no rolling labels")?;
    let mut cam = scene["camera"].clone();
    cam["readout_s"] = scene["readout_s"].clone();
    let mut address: [f64; 3] = serde_json::from_value(labels[0]["ball_px"].clone())?;
    address[0] += noise.signed();
    address[1] += noise.signed();
    let scale = 1. + 0.035 * noise.signed();
    for x in cam["eye"].as_array_mut().ok_or("missing eye")? {
        *x = json!(x.as_f64().ok_or("bad eye")? * scale);
    }
    let shift = noise.signed() * 0.006;
    let jitter = 0.4 + 1.9 * noise.unit();
    let mut tracks = [vec![], vec![]];
    for row in labels {
        let t = row["time_s"].as_f64().ok_or("time")?;
        let obj = usize::from(t < 0.);
        let name = ["ball", "club"][obj];
        if t.abs() < 0.001 || row[format!("{name}_in_frame")] != true || noise.unit() < 0.23 {
            continue;
        }
        let px = &row[format!("{name}_px")];
        let amplitude = jitter * if obj == 0 { 1. } else { 2.5 };
        // Preserve the recorded synthetic row instant when mapping a saved
        // setup's landmarks. The solver adds the observed row offset once.
        let frame_time = if cam["mount"] == "main-setup" {
            let y = px[1].as_f64().ok_or("missing y")?;
            let row_time = row[format!("{name}_row_s")]
                .as_f64()
                .ok_or("missing row observation time")?;
            row_time
                - cam["readout_s"].as_f64().ok_or("missing scan time")?
                    * (((y + 0.5) / camera_main::HEIGHT as f64).clamp(0., 1.) - 0.5)
        } else {
            t
        };
        tracks[obj].push([
            frame_time + shift,
            px[0].as_f64().ok_or("x")? + amplitude * noise.signed(),
            px[1].as_f64().ok_or("y")? + amplitude * noise.signed(),
            px[2].as_f64().unwrap_or(0.) * (1. + 0.15 * noise.signed()),
            0.55 + 0.45 * noise.unit(),
        ]);
    }
    example(
        scene,
        Input::new(&cam, address, &tracks[0], &tracks[1]),
        shift,
    )
}
#[derive(Default, Serialize)]
struct Landmarks {
    targets: usize,
    detections: usize,
    on_target_frame: usize,
    within_half_diameter: usize,
    sum_distance_px: f64,
}
impl Landmarks {
    fn add(&mut self, clip: &Clip, name: &str, track: &[[f64; 5]]) {
        self.detections += track.len();
        for (label, &time) in clip.labels.iter().zip(&clip.times) {
            if label[format!("{name}_target")] != true {
                continue;
            }
            self.targets += 1;
            if let Some(p) = track.iter().find(|p| p[0] == time) {
                let y = &label[format!("{name}_px")];
                let distance = (p[1] - y[0].as_f64().unwrap()).hypot(p[2] - y[1].as_f64().unwrap());
                self.on_target_frame += 1;
                self.sum_distance_px += distance;
                self.within_half_diameter += usize::from(distance <= clip.address[2] / 2.);
            }
        }
    }
}
fn validate(dev: &[Example], model: &Heads) -> (f64, Value) {
    let mut errors: [Vec<f64>; 13] = Default::default();
    let mut loss = 0.;
    for row in dev {
        let p = model.predict(&row.input);
        if let Some(launch) = p.launch {
            for i in 0..3 {
                let e = (launch[i] - row.launch[i]).abs();
                errors[i].push(e);
                loss += (e / [3., 1.5, 1.5][i]).min(5.);
            }
        } else {
            loss += 15.;
        }
        if let Some(t) = p.impact_s {
            errors[3].push(1000. * (t - row.time).abs());
        }
        if let Some(c) = p.club {
            for j in 0..7 {
                errors[4 + j].push((c[j] - row.delivery[j]).abs());
            }
            for j in 0..2 {
                errors[11 + j].push((p.spin.unwrap()[j] - row.launch[j + 3]).abs());
            }
        }
    }
    let names = [
        "mph",
        "elevation",
        "direction",
        "impact_ms",
        "club_mph",
        "attack",
        "path",
        "face",
        "loft",
        "toe_mm",
        "high_mm",
        "spin_rpm",
        "axis",
    ];
    let report:BTreeMap<_,_>=names.into_iter().zip(errors.iter().map(|err|json!({"n":err.len(),"mae":(!err.is_empty()).then(||err.iter().sum::<f64>()/err.len() as f64)}))).collect();
    (loss / dev.len() as f64, json!(report))
}
fn check_groups(cases: &[Value]) -> Result<()> {
    let mut groups = BTreeMap::new();
    let mut ids = BTreeSet::new();
    for c in cases {
        let id = string(&c["id"])?;
        let split = string(&c["split"])?;
        let fold = c["fold"].as_i64().ok_or("fold")?;
        if !ids.insert(id)
            || id.is_empty()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            || fold < 0
            || split != if fold == 14 { "dev" } else { "train" }
        {
            return Err("unsafe scene or transfer fold".into());
        }
        for name in ["motion", "source_group"] {
            if groups
                .insert((name, string(&c[name])?), split)
                .is_some_and(|s| s != split)
            {
                return Err("split leakage".into());
            }
        }
    }
    Ok(())
}

struct Collection {
    scenes: PathBuf,
    captures: PathBuf,
    book: Value,
    audit: Value,
    hash: String,
    grid: Option<Value>,
}
impl Collection {
    fn load(root: &Path, grid: Option<Value>) -> Result<Self> {
        let scenes = root.join("scenes");
        let captures = root.join("captures");
        let audit = json_file(&captures.join("audit.json"))?;
        let bytes = checked(&scenes.join("collection.json"), &audit["collection_sha256"])?;
        let book: Value = serde_json::from_slice(&bytes)?;
        if book["schema"] != camera_main::SET
            || book["camera_profile"] != camera_main::PROFILE
            || audit["camera_profile"] != camera_main::PROFILE
            || book["historical"] != true
            || book["model_sha256"] != FIT
            || !book["rejections"].as_array().is_some_and(Vec::is_empty)
        {
            return Err("expected historical pre-transfer collection".into());
        }
        if book["cases"].as_array().is_none_or(Vec::is_empty)
            || audit["clips"].as_array().is_none_or(Vec::is_empty)
        {
            return Err("empty collection".into());
        }
        Ok(Self {
            scenes,
            captures,
            book,
            audit,
            hash: sha(&bytes),
            grid,
        })
    }
    fn cases(&self) -> &[Value] {
        self.book["cases"].as_array().unwrap()
    }
    fn scene(&self, c: &Value) -> Result<Value> {
        let dir = self.scenes.join("scenes").join(string(&c["id"])?);
        let scene: Value =
            serde_json::from_slice(&checked(&dir.join("scene.json"), &c["sha256"])?)?;
        camera_main::require(&scene["camera"])?;
        if scene["camera"]["mount"].as_str() != Some(self.book["mount"].as_str().unwrap_or("main"))
            || scene["clip_id"] != c["id"]
            || scene["split"] != c["split"]
            || scene["motion_id"] != c["motion"]
        {
            return Err("scene and collection disagree".into());
        }
        Ok(scene)
    }
    fn clip(&self, dir: &Path, c: &Value, n: usize, stress: f64) -> Result<Clip> {
        let mut clip = read_clip(dir, c, n)?;
        if clip.cam != self.scene(c)?["camera"] {
            return Err("capture and camera disagree".into());
        }
        Sensor::new(&clip.cam, self.grid.as_ref(), stress)?.transform(&mut clip)?;
        Ok(clip)
    }
}

pub fn train(root: &Path, out: &Path) -> Result<()> {
    fit(&[Collection::load(root, None)?], None, out)
}

pub fn train_calibrated(base: &Path, extra: &Path, lens: &str, out: &Path) -> Result<()> {
    let grid = if lens == "nominal" {
        None
    } else {
        let g = json_file(Path::new(lens))?;
        lead::grid::validated_k1(&g)?;
        Some(g)
    };
    let standard = Collection::load(base, None)?;
    let second = Collection::load(extra, grid)?;
    if !standard.book["mount"].is_null()
        || !matches!(
            second.book["mount"].as_str(),
            Some("main-near" | "main-setup")
        )
        || second.grid.is_some() && second.book["mount"] != "main-setup"
        || ["shots_sha256", "folds_sha256", "pilot_sha256"]
            .iter()
            .any(|k| standard.book[*k].as_str().is_none() || standard.book[*k] != second.book[*k])
    {
        return Err("expected matched standard and near or saved-setup collections".into());
    }
    let baseline = load_main(&base.join("freeze"))?;
    if baseline.0.collection != standard.hash {
        return Err("baseline trained on a different collection".into());
    }
    fit(&[standard, second], Some(baseline), out)
}

fn fit(runs: &[Collection], baseline: Option<(Weights, String)>, out: &Path) -> Result<()> {
    let multi = runs.len() > 1;
    let cases: Vec<_> = runs.iter().flat_map(Collection::cases).cloned().collect();
    check_groups(&cases)?;
    let mut tracker = Tracker::new();
    let mut samples = vec![];
    let mut ids = BTreeSet::new();
    let mut train_groups = BTreeSet::new();
    let mut frames = 0;
    let mut clip_hashes = BTreeMap::new();
    let mut augmented = 0usize;
    for run in runs {
        let cases = run.cases();
        let mut split_count = [0; 2];
        for (n, item) in run.audit["clips"]
            .as_array()
            .ok_or("missing audit")?
            .iter()
            .enumerate()
        {
            let id = string(&item["id"])?;
            let case = cases.iter().find(|c| c["id"] == id).ok_or("unknown clip")?;
            if case["diagnostic"] != false || case["split"] != item["split"] || !ids.insert(id) {
                return Err("invalid or repeated clip".into());
            }
            let dir = run.captures.join("clips").join(id);
            clip_hashes.insert(id, sha(&fs::read(dir.join("manifest.json"))?));
            if case["split"] == "train" {
                split_count[0] += 1;
                let clip = run.clip(&dir, case, n, 0.)?;
                train_groups.insert(string(&case["source_group"])?);
                frames += clip.times.len();
                tracker.add(&clip.pixels, &clip.times, clip.address, &clip.labels)?;
                if multi {
                    let k = if augmented.is_multiple_of(2) {
                        sensor::STRESS
                    } else {
                        -sensor::STRESS
                    };
                    let extra = run.clip(&dir, case, n, k)?;
                    tracker.add(&extra.pixels, &extra.times, extra.address, &extra.labels)?;
                    frames += extra.times.len();
                    augmented += 1;
                }
            } else {
                split_count[1] += 1
            }
            samples.push((case, dir, run, n));
        }
        if split_count.contains(&0) {
            return Err("each render needs training and development clips".into());
        }
    }
    tracker.fit()?;
    let mut dev = vec![];
    let mut synthetic = vec![];
    let mut noise = Noise(20261230);
    let mut routed = 0;
    for run in runs {
        for c in run
            .cases()
            .iter()
            .filter(|c| c["diagnostic"] == false && c["split"] == "train")
        {
            let mut scene = run.scene(c)?;
            let mut cam = scene["camera"].clone();
            if cam["mount"] == "main-setup" {
                Sensor::new(&cam, run.grid.as_ref(), 0.)?
                    .labels(&mut cam, scene["frames"].as_array_mut().ok_or("no labels")?)?;
                scene["camera"] = cam;
            }
            for _ in 0..6 {
                synthetic.push(perturb(&scene, &mut noise)?);
            }
            routed += 1;
        }
    }
    let mut quality = [Landmarks::default(), Landmarks::default()];
    let mut control_dev = vec![];
    let mut control_quality = [Landmarks::default(), Landmarks::default()];
    for (case, dir, run, n) in &samples {
        let clip = run.clip(dir, case, *n, 0.)?;
        let scene = run.scene(case)?;
        let (ball, club) = tracker.predict(&clip.pixels, &clip.times, clip.address)?;
        let row = example(
            &scene,
            Input::new(&clip.cam, clip.address, &ball, &club),
            clip.t0,
        )?;
        if case["split"] == "dev" {
            if let Some((control, _)) = &baseline {
                let (b, c) = control
                    .tracker
                    .predict(&clip.pixels, &clip.times, clip.address)?;
                control_quality[0].add(&clip, "ball", &b);
                control_quality[1].add(&clip, "club", &c);
                control_dev.push(example(
                    &scene,
                    Input::new(&clip.cam, clip.address, &b, &c),
                    clip.t0,
                )?);
            }
            quality[0].add(&clip, "ball", &ball);
            quality[1].add(&clip, "club", &club);
            dev.push(row);
        } else {
            synthetic.push(row);
        }
    }
    if dev.is_empty() {
        return Err("empty development split".into());
    }
    let mut best = None;
    let mut trials = vec![];
    for penalty in [0.1, 0.5, 2.] {
        let mut heads = Heads::train(&synthetic, penalty)?;
        for shrink in [1., 0.5, 0.25] {
            heads.shrink = shrink;
            let (loss, metrics) = validate(&dev, &heads);
            let index = trials.len();
            trials.push(json!({"lambda":penalty,"shrink":shrink,"loss":loss,"metrics":metrics}));
            if best.as_ref().is_none_or(|(l, _, _)| loss < *l) {
                best = Some((loss, index, heads.clone()));
            }
        }
    }
    let (_, selected, heads) = best.ok_or("no candidates")?;
    let mut anchor = heads.clone();
    anchor.shrink = 0.;
    let geometry = validate(&dev, &anchor);
    let inputs: Vec<_> = runs
        .iter()
        .map(|run| {
            json!({
                "collection":run.hash,"mount":run.book["mount"].as_str().unwrap_or("main"),
                "grid_sha256":run.grid.as_ref().map(|v|sha(v.to_string().as_bytes())),
                "k1":run.grid.as_ref().map(|v|&v["k1"]),
            })
        })
        .collect();
    let weights = Weights {
        schema: MAIN_WEIGHTS.into(),
        collection: if multi {
            sha(&serde_json::to_vec(&inputs)?)
        } else {
            runs[0].hash.clone()
        },
        tracker,
        heads,
    };
    fs::create_dir(out)?;
    let digest = save(&out.join("weights.json"), &weights)?;
    let control=baseline.map(|(w,digest)|json!({"sha256":digest,"validation":validate(&control_dev,&w.heads),"dev_landmarks":{"ball":control_quality[0],"club":control_quality[1]}}));
    let summary = json!({"inputs":inputs,"stress_clips":augmented,"train_only_k1_amplitude":if multi{sensor::STRESS}else{0.},"control":control,"camera_profile":camera_main::PROFILE,"sha256":digest,"physics_sha256":FIT,"manifest_hashes":clip_hashes,
        "rendered_train":samples.len()-dev.len(),"train_groups":train_groups.len(),"rendered_dev":dev.len(),
        "train_frames":frames,"projected_train":routed,"jitter_per_scene":6,
        "fusion_rows":synthetic.iter().filter(|r|r.input.geometry.launch.is_some()).count(),
        "contact_rows":synthetic.iter().filter(|r|r.input.geometry.delivery.is_some()).count(),
        "dev_landmarks":{"ball":quality[0],"club":quality[1]},"selected":selected,"candidates":trials,"anchor":geometry});
    save(&out.join("training.json"), &summary)?;
    println!(
        "Frozen {digest} | {} train | {} dev | selected {selected}",
        samples.len() - dev.len(),
        dev.len()
    );
    Ok(())
}
fn load_main(model: &Path) -> Result<(Weights, String)> {
    let receipt = json_file(&model.join("training.json"))?;
    let bytes = checked(&model.join("weights.json"), &receipt["sha256"])?;
    let weights: Weights = serde_json::from_slice(&bytes)?;
    if weights.schema != MAIN_WEIGHTS
        || receipt["camera_profile"] != camera_main::PROFILE
        || !weights.tracker.is_main()
        || receipt["physics_sha256"] != FIT
    {
        return Err("incompatible weights".into());
    }
    Ok((weights, sha(&bytes)))
}

fn predict(weights: &Weights, w: &field::Window) -> Result<Value> {
    let (ball, club) = weights.tracker.predict(&w.frames, &w.times, w.address)?;
    let input = Input::new(&w.camera, w.address, &ball, &club);
    let p = weights.heads.predict(&input);
    let mut pred = serde_json::to_value(&p)?;
    pred["impact_s"] = json!(p.impact_s.map(|t| t + w.trigger_s));
    pred["trigger_s"] = json!(w.trigger_s);
    pred["trigger_confidence"] = json!(w.trigger_confidence);
    pred["raw"] = json!(input.geometry.launch);
    pred["solve"] = json!(input.geometry);
    pred["ball_track"] = json!(ball);
    pred["club_track"] = json!(club);
    pred["rest_diagnostic"] = lead::rest_main::inspect(w);
    pred["address"] = json!(w.address);
    pred["observations"] = lead::observations::inspect(w, &ball, &club, &input.geometry, &p);
    Ok(pred)
}

pub fn burst(model: &Path, root: &Path, target: &Path) -> Result<()> {
    let (weights, digest) = load_main(model)?;
    let window = field::main_burst(root)?;
    let result = predict(&weights, &window)?;
    let receipt = save(
        target,
        &json!({"camera_profile":camera_main::PROFILE,"weights_sha256":digest,
        "frames_sha256":sha(&window.frames),"times_s":window.times,"camera":window.camera,
        "mode":window.mode,"prediction":result}),
    )?;
    println!("Main burst report {receipt}");
    Ok(())
}

pub fn replay(model: &Path, root: &Path, target: &Path) -> Result<()> {
    let (weights, digest) = load_main(model)?;
    let mut shots = BTreeMap::new();
    let ids = field::main_ids(root)?;
    let total = ids.len();
    for id in ids {
        let mut lanes = BTreeMap::new();
        for w in field::main_load(root, &id)? {
            let pred = predict(&weights, &w)?;
            lanes.insert(w.mode, pred);
        }
        shots.insert(id, lanes);
        if shots.len() % 10 == 0 {
            println!("{} / {total}", shots.len());
        }
    }
    let digest = save(
        target,
        &json!({"camera_profile":camera_main::PROFILE,"weights_sha256":digest,"shots":shots}),
    )?;
    println!("Replay sealed {digest}");
    Ok(())
}
/// Predict radial ground distance to first landing in still air. The private
/// replay has no surveyed touchdown point, so this cannot score lateral miss.
fn carry(fit: &Value, p: &Value) -> Option<f64> {
    let [v, e, h]: [f64; 3] = serde_json::from_value(p["launch"].clone()).ok()?;
    let [rpm, axis]: [f64; 2] = serde_json::from_value(p["spin"].clone()).ok()?;
    let env = json!({"venue":"Range","hit":true,"conditions":{"elevation_m":0.,"slope":0.,"surface":"fairway","tee_m":0.,"wind_mps":[0.,0.]}});
    let t = lead::flight::simulate(fit, &env, [v, e, h, rpm, axis]).ok()?;
    let xy = &t["events"]
        .as_array()?
        .iter()
        .find(|e| e["kind"] == "landing")?["position_m"];
    Some(xy[0].as_f64()?.hypot(xy[1].as_f64()?) / 0.9144)
}
pub fn score_main(csv: &Path, baseline: &Path, pred: &Path, out: &Path) -> Result<()> {
    let report = lead::score::score_main(csv, baseline, &json_file(pred)?)?;
    println!("Main report {}", save(out, &report)?);
    Ok(())
}
pub fn score(csv: &Path, evidence: &Path, fit: &Path, pred: &Path, out: &Path) -> Result<()> {
    let predictions = json_file(pred)?;
    let mut report = lead::score::score(csv, &predictions)?;
    let physics = serde_json::from_slice(&checked(fit, &json!(FIT))?)?;
    let text = checked(
        evidence,
        &json!("a51fa8723083877ae52fffaccd8d398e080110b0eb2cc2c054d0096b2ba0fa4a"),
    )?;
    let mut inventory = BTreeMap::new();
    for line in std::str::from_utf8(&text)?.lines() {
        let value: Value = serde_json::from_str(line)?;
        if value["date"] == "2026-12-22" {
            inventory.insert(string(&value["key"])?.to_owned(), value);
        }
    }
    let mut cases = vec![];
    let mut warnings = 0;
    for row in fs::read_to_string(csv)?.lines().skip(1) {
        let v: Vec<_> = row.split(',').collect();
        let id = v[0];
        let key = sha(format!("measurement:{}", v[2]).as_bytes());
        let r = inventory
            .remove(&key)
            .ok_or("missing matching measurement")?;
        let shot = &mut report["shots"][id];
        if (r["launch"]["speed_mph"].as_f64().ok_or("missing speed")?
            - shot["reference"]["ball_speed_mph"]
                .as_f64()
                .ok_or("no speed")?)
        .abs()
            > 0.002
        {
            return Err("mismatched reference speed".into());
        }
        shot["flags"] = r["flags"].clone();
        let flagged = !r["flags"].as_array().ok_or("no flags")?.is_empty();
        warnings += usize::from(flagged);
        for name in [
            "attack_deg",
            "path_deg",
            "face_deg",
            "loft_deg",
            "toe_mm",
            "high_mm",
        ] {
            shot["reference"][name] = r["delivery"][name].clone();
        }
        shot["reference"]["axis_deg"] = r["launch"]["axis_deg"].clone();
        shot["reference"]["carry_yd"] = json!(v[12].parse::<f64>().ok());
        cases.push((id.to_owned(), !flagged));
    }
    report["flagged"] = json!(warnings);
    report["weights_sha256"] = predictions["weights_sha256"].clone();
    report["predictions_sha256"] = json!(sha(&fs::read(pred)?));
    for lane in ["auto", "native", "marked"] {
        let mut pairs = BTreeMap::new();
        for (id, clean) in &cases {
            let p = &predictions["shots"][id][lane];
            let s = &mut report["shots"][id];
            let pair = lead::score::extra(p, &s["reference"], carry(&physics, p), *clean);
            s[lane]["additional"] = pair.clone();
            pairs.insert(id.clone(), pair);
        }
        report["summary"][lane]["additional"] = lead::score::extra_summary(&pairs);
    }
    println!("Scores {}", save(out, &report)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn group_isolation() {
        let a = json!({"id":"a","source_group":"g","motion":"m","split":"train","fold":2});
        let mut b = json!({"id":"b","source_group":"h","motion":"n","split":"dev","fold":14});
        assert!(check_groups(&[a.clone(), b.clone()]).is_ok());
        b["source_group"] = json!("g");
        assert!(check_groups(&[a.clone(), b.clone()]).is_err());
        b["fold"] = json!(-1);
        assert!(check_groups(&[b]).is_err());
    }
}
