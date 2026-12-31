//! Validate timing, projective geometry, labels and encoded transport before
//! consulting any training cache or comparing a held-out prediction.
use super::*;
use crate::venue::variants::{strike_heights, Tee, CLUBS};

pub const HORIZONTAL_FOV: f64 = 106.20069885253906;
pub const FOCAL: f64 = 360.38961669234845;
pub const COLORS: [&str; 6] = ["white", "yellow", "lime", "orange", "pink", "blue"];
pub const LEVELS: [&str; 5] = ["bright", "day", "dim", "dark", "twilight"];
fn points(clip: &Value, key: &str) -> Result<Vec<V>> {
    let values = list(&clip[key])?;
    if values.len() != N {
        return Err("invalid ground truth coordinates".into());
    }
    values.iter().map(|v| Ok(point(v)?)).collect()
}
fn times(c: &Value, k: &str) -> Result<Vec<f64>> {
    let times = list(&c[k])?;
    if times.len() != N {
        return Err("invalid row time count".into());
    }
    times.iter().map(number).collect()
}
pub fn check_geometry(clip: &Value) -> Result<Value> {
    let c = &clip["camera"];
    let camera = Camera::read(c)?;
    let m = camera.matrix;
    if !camera.eye.is_finite()
        || !(m * m.transpose()).abs_diff_eq(glam::DMat3::IDENTITY, 1e-6)
        || (camera.focal - FOCAL).abs() > FOCAL * 1e-9
        || (number(&c["horizontal_fov_deg"])? - HORIZONTAL_FOV).abs() > HORIZONTAL_FOV * 1e-9
        || (number(&c["pitch_deg"])? - (-m.z_axis.z).asin().to_degrees()).abs() > 1e-5
    {
        return Err("invalid camera pose or horizontal FOV".into());
    }
    let rest = address(clip)?;
    let labels = targets(clip)?;
    let ball = points(clip, "centers_m")?;
    let club = points(clip, "club_m")?;
    let bt = times(clip, "ball_row_ticks")?;
    let ct = times(clip, "club_row_ticks")?;
    let readout = number(&clip["readout_s"])?;
    for i in 0..N {
        for (p, xyz, when) in [
            (labels.ball[i].as_slice(), ball[i], bt[i]),
            (labels.club[i].as_slice(), club[i], ct[i]),
        ] {
            let visible = (m * (xyz - camera.eye)).z > 0.;
            let expected = if visible {
                project(&camera, xyz)
            } else {
                [-10000.; 3]
            };
            if p.iter().zip(expected).any(|(&u, v)| (u - v).abs() > 1e-5) {
                return Err("projection mismatch".into());
            }
            let row = ((p[1] + 0.5) / 540.).clamp(0., 1.);
            if visible && (when - (i as f64 - 12. + (row - 0.5) * 240. * readout)).abs() > 2e-6 {
                return Err("label time mismatch".into());
            }
        }
    }
    let impact = number(&clip["impact_tick"])?;
    let stationary = clip["stationary"] == true;
    let k = ct.partition_point(|&t| t < impact);
    if k == 0 || k == N || ct.windows(2).any(|s| s[1] <= s[0]) {
        return Err("invalid club time".into());
    }
    let hit = club[k - 1].lerp(club[k], (impact - ct[k - 1]) / (ct[k] - ct[k - 1]));
    let speed = club[13].distance(club[11]) * 240. / (ct[13] - ct[11]);
    let gap = hit.distance(rest);
    if (number(&clip["delivery"]["club_speed_mps"])? - speed).abs() >= 1.
        || (if stationary {
            gap <= 0.15 || gap >= 0.27
        } else {
            gap >= 0.04
        })
    {
        return Err("club position or speed disagrees with delivery".into());
    }
    if ball
        .iter()
        .zip(&bt)
        .any(|(v, &t)| (t <= impact || stationary) && !v.abs_diff_eq(rest, 1e-6))
    {
        return Err("ball moved before impact".into());
    }
    let wall = &clip["first_contact_tick"];
    let gt = &clip["launch"];
    if stationary {
        if !wall.is_null() || !gt.is_null() {
            return Err("invalid practice swing".into());
        }
    } else {
        if matches!(text(&clip["venue"])?, "Home" | "Bay") {
            if number(wall)? <= impact {
                return Err("missing indoor contact".into());
            }
        } else if !wall.is_null() {
            return Err("unexpected outdoor contact".into());
        }
        let speed = number(&gt["speed_mps"])?;
        let (el, az) = (
            number(&gt["elevation_deg"])?.to_radians(),
            number(&gt["direction_deg"])?.to_radians(),
        );
        let velocity = speed * V::new(el.cos() * az.cos(), el.cos() * az.sin(), el.sin());
        let i = bt
            .iter()
            .position(|&t| t - impact > 0.7)
            .ok_or("missing departure")?;
        let v = (ball[i] - rest) * 240. / (bt[i] - impact);
        if speed <= 0.
            || speed >= 100.
            || (speed - number(&gt["speed_mph"])? * 0.44704).abs() > speed * 1e-9
            || v.distance(velocity) >= 0.6
        {
            return Err("flight disagrees with launch".into());
        }
    }
    Ok(
        json!({"ball_rows":labels.moving.iter().filter(|&&b|b).count(),"club_rows":labels.approach.iter().filter(|&&b|b).count(),"diameter":labels.ball[0][2]}),
    )
}

struct Batch {
    offset: u32,
    transport: BTreeMap<String, Value>,
}
fn batch(folder: &Path, mp4: bool) -> Result<Batch> {
    let manifest = folder.join("manifest.json");
    let bytes = fs::read(&manifest)?;
    if bytes != fs::read(folder.join("complete.json"))? {
        return Err("incomplete batch".into());
    }
    let mut source: Value = serde_json::from_slice(&bytes)?;
    let offset = check::Collection::Lead
        .offset(text(&source["expansion_sha256"])?)
        .ok_or("unexpected trajectory package")?;
    let mut transport = BTreeMap::new();
    if mp4 {
        let raw = folder.join("source.json");
        let details = read(&folder.join("receipt.json"))?;
        if digest(&raw)? != details["source_sha256"] || sha(&bytes) != details["manifest_sha256"] {
            return Err("archive receipt mismatch".into());
        }
        source
            .as_object_mut()
            .ok_or("invalid batch")?
            .remove("codec")
            .ok_or("missing codec")?;
        for row in source["clips"].as_array_mut().ok_or("missing clips")? {
            let fields = row.as_object_mut().ok_or("invalid clip")?;
            for (k, old) in [("sha256", "source_sha256"), ("file", "source_file")] {
                let v = fields.remove(old).ok_or("missing source")?;
                fields.insert(k.into(), v);
            }
            fields
                .remove("decoded_luma_sha256")
                .ok_or("missing luma hash")?;
        }
        if read(&raw)? != source {
            return Err("compression changed capture metadata".into());
        }
        for item in list(&details["clips"])? {
            transport.insert(text(&item["file"])?.to_string(), item.clone());
        }
    }
    Ok(Batch { offset, transport })
}
fn interval(mut values: Vec<f64>) -> Value {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    json!({"min":values[0],"median":(values[(n-1)/2]+values[n/2])*0.5,"max":values[n-1]})
}
fn group(rows: &[&Value]) -> Result<Value> {
    let mut counts = json!({});
    let mut ranges = json!({});
    let strikes = rows.iter().filter(|r| r["stationary"] == false).count();
    let band = |n: f64, size: i32| {
        let start = (n / size as f64).floor() as i32 * size;
        format!("[{start}, {})", start + size)
    };
    for key in [
        "club",
        "light",
        "venue",
        "ball_color",
        "package",
        "tee_mm",
        "exposure_ms",
        "readout_ms",
        "shutter_samples",
        "launch_speed_mph",
        "pitch_deg",
    ] {
        let mut entries = BTreeMap::new();
        for r in rows {
            let name = match key {
                "tee_mm" | "exposure_ms" | "readout_ms" => {
                    let source = match key {
                        "tee_mm" => "tee_m",
                        "exposure_ms" => "exposure_s",
                        _ => "readout_s",
                    };
                    let n = number(&r[source])? * 1000.;
                    format!("{n:.6}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .to_string()
                }
                "shutter_samples" => r[key].to_string(),
                "pitch_deg" => band(number(&r["camera"][key])?, 5),
                "launch_speed_mph" => {
                    if r["stationary"] == true {
                        "practice".into()
                    } else {
                        band(number(&r["launch"]["speed_mph"])?, 25)
                    }
                }
                _ => text(&r[key])?.to_owned(),
            };
            *entries.entry(name).or_insert(0usize) += 1;
        }
        counts[key] = json!(entries);
    }
    for key in [
        "pitch_deg",
        "roll_deg",
        "downrange_m",
        "lateral_m",
        "height_m",
        "diameter",
        "club_rows",
        "mean_luma",
        "psnr_y_db",
        "speed_mph",
        "ball_rows",
    ] {
        let mut values = Vec::new();
        for row in rows {
            let v = match key {
                "pitch_deg" | "roll_deg" => &row["camera"][key],
                "downrange_m" => &row["camera"]["eye"][0],
                "lateral_m" => &row["camera"]["eye"][1],
                "height_m" => &row["camera"]["eye"][2],
                "speed_mph" => &row["launch"][key],
                "ball_rows" if row["stationary"] == true => continue,
                _ => &row[key],
            };
            if !v.is_null() {
                values.push(number(v)?);
            }
        }
        if !values.is_empty() {
            ranges[key] = interval(values);
        }
    }
    Ok(
        json!({"clips":rows.len(),"strikes":strikes,"practice":rows.len()-strikes,"frames":N*rows.len(),"families":rows.iter().filter_map(|v|v["id"].as_str()).collect::<BTreeSet<_>>().len(),"counts":counts,"range":ranges}),
    )
}

pub fn check_entries(data: &Inventory, verify_video: bool, home: bool) -> Result<Value> {
    let mut batches = BTreeMap::<PathBuf, Batch>::new();
    let mut seeds = BTreeSet::new();
    let mut rows = Vec::new();
    for entry in &data.entries {
        let c = &entry.clip;
        let folder = entry.path.parent().ok_or("missing batch")?;
        let mp4 = entry.path.extension().is_some_and(|s| s == "mp4");
        if !batches.contains_key(folder) {
            batches.insert(folder.into(), batch(folder, mp4)?);
        }
        let batch = &batches[folder];
        let seed = c["seed"].as_u64().ok_or("invalid camera seed")?;
        if !seeds.insert(seed)
            || c["venue"] != super::super::VENUES[(seed % 4) as usize]
            || !(batch.offset as u64..batch.offset as u64 + 10000).contains(&(seed / 4))
        {
            return Err("repeated or mismatched camera seed".into());
        }
        let family = text(&c["id"])?;
        let (id, phase) = family[1..].split_once('_').ok_or("invalid motion")?;
        let club = *CLUBS.get(id.parse::<usize>()?).ok_or("unknown club")?;
        let (name, tee) = match batch.offset {
            10000 => ("raised", Tee::Lead),
            20000 => ("high", Tee::High),
            30000 => ("driver", Tee::Driver),
            _ => ("base", Tee::Original),
        };
        let (height, _) = strike_heights(club, phase.parse()?, tee)?;
        let samples = c["shutter_samples"]
            .as_u64()
            .ok_or("invalid shutter sample count")?;
        let exposure = number(&c["exposure_s"])?;
        if c["club"] != club
            || c["tee_m"] != height
            || !COLORS.contains(&text(&c["ball_color"])?)
            || !LEVELS.contains(&text(&c["light"])?)
            || !c["stationary"].is_boolean()
            || !(3..=28).contains(&samples)
            || number(&c["readout_s"])?.abs() + exposure > samples as f64 * exposure + 1e-10
        {
            return Err("unexpected delivery or rendering conditions".into());
        }
        let mut row = c.clone();
        row["package"] = json!(name);
        row.as_object_mut()
            .ok_or("invalid clip")?
            .extend(check_geometry(c)?.as_object().unwrap().clone());
        if verify_video {
            let frames = entry.read()?;
            if frames
                .as_chunks::<NPIXELS>()
                .0
                .iter()
                .any(|frame| frame.iter().all(|&v| v == frame[0]))
            {
                return Err("blank frame".into());
            }
            row["mean_luma"] =
                json!(frames.iter().map(|&v| v as u64).sum::<u64>() as f64 / frames.len() as f64);
        } else {
            entry.verify()?;
        }
        if mp4 {
            let movie = batch
                .transport
                .get(text(&c["file"])?)
                .ok_or("missing transport receipt")?;
            if movie["sha256"] != c["sha256"]
                || movie["decoded_luma_sha256"] != c["decoded_luma_sha256"]
            {
                return Err("movie digest mismatch".into());
            }
            row["psnr_y_db"] = movie["psnr_y_db"].clone();
        }
        rows.push(row);
    }
    let mut by = json!({});
    for k in ["train", "dev", "test"] {
        by[k] = group(
            &rows
                .iter()
                .filter(|r| split(r).ok() == Some(k))
                .collect::<Vec<_>>(),
        )?;
    }
    Ok(
        json!({"receipt":data.receipt,"scope":if home{"home_diagnostic"}else{"model"},"decoded":verify_video,"batches":batches.len(),"all":group(&rows.iter().collect::<Vec<_>>())?,"by_split":by}),
    )
}

pub fn run(args: &[String]) -> Result<()> {
    let [root, out, flags @ ..] = args else {
        return Err("expected lead-rtx-audit ROOT OUTPUT [--verify-video] [--home]".into());
    };
    if flags
        .iter()
        .any(|f| !matches!(f.as_str(), "--verify-video" | "--home"))
    {
        return Err("unsupported audit option".into());
    }
    let home = flags.iter().any(|f| f == "--home");
    let verify = flags.iter().any(|f| f == "--verify-video");
    let data = inventory(Path::new(root), home)?;
    let report = check_entries(&data, verify, home)?;
    write(Path::new(out), &report)?;
    println!("{}", report["all"]);
    Ok(())
}
