//! Development-only pose and packet window from reviewed recording markers.
use super::{
    field::{id, TIMEBASE},
    fs, json, list, number,
    optics::Camera,
    point, read,
    recorded::{self, median, pixel},
    string, write, BTreeSet, Path, Result, Value, P, RADIUS, V, VIEWS,
};
use glam::{DMat3, DMat4};

pub const BEFORE: usize = 128;
pub const AFTER: usize = 48;

pub fn sensor_pose(camera: &Value, anchor: V) -> Result<(DMat4, f64)> {
    let c = Camera::read(camera)?;
    if camera["width"] != 1920 || camera["height"] != 1080 || !anchor.is_finite() {
        return Err("expected native 1080p sensor".into());
    }
    let sign = V::new(1., -1., 1.);
    let r = DMat3::from_diagonal(sign)
        * c.matrix.transpose()
        * DMat3::from_diagonal(V::new(1., 1., -1.));
    let origin = c.eye * sign + anchor.with_z(0.);
    let mut world = DMat4::from_mat3(r);
    world.w_axis = origin.extend(1.);
    Ok((world, c.focal * 36. / 1920.))
}

pub fn projected(camera: &Value, world: V, anchor: V, allow_behind: bool) -> Result<Option<P>> {
    let (pose, mm) = sensor_pose(camera, anchor)?;
    let ray = pose.inverse().transform_point3(world);
    if !ray.is_finite() {
        return Err("nonfinite projection".into());
    }
    if ray.z >= 0. {
        return if allow_behind {
            Ok(None)
        } else {
            Err("position behind camera".into())
        };
    }
    Ok(Some(
        P::new(959.5, 539.5) + P::new(-ray.x, ray.y) * mm * (1920. / 36.) / ray.z,
    ))
}

/// Preserve the source packet intervals, using denser sharp samples near impact.
pub fn plan(profile: &Value, before: usize, after: usize, scale: usize) -> Result<Vec<Value>> {
    let pts: Vec<i64> = serde_json::from_value(profile["pts"].clone())?;
    let n = profile["last_rest"]
        .as_u64()
        .ok_or("invalid contact index")? as usize;
    let unit = profile["timescale"]
        .as_u64()
        .ok_or("invalid movie timescale")?;
    if before == 0
        || after == 0
        || scale == 0
        || unit == 0
        || n >= pts.len()
        || before > n + 1
        || after >= pts.len() - n
        || pts.windows(2).any(|v| v[1] <= v[0])
    {
        return Err("missing, nonmonotone or insufficient capture timing".into());
    }
    let exposure = number(&profile["exposure_s"])?;
    let readout = if profile["readout_s"].is_null() {
        0.
    } else {
        number(&profile["readout_s"])?
    };
    if exposure <= 0. || exposure > 1. / 240. || readout.abs() > 1. / 240. {
        return Err("invalid exposure or signed row scan duration".into());
    }
    let contact = (pts[n] as f64 + pts[n + 1] as f64) * 0.5;
    let start = n + 1 - before;
    let mut rows = Vec::new();
    for &p in &pts[start..=n + after] {
        let mid = 324. + 240. * (p as f64 - contact) / unit as f64;
        let nominal = if (-5.0..=13.).contains(&(mid - 324.)) {
            9
        } else {
            3
        };
        let samples = scale
            .checked_mul(nominal.max(((readout.abs() + exposure) / exposure).ceil() as usize))
            .ok_or("subframe count overflow")?;
        // The bin times are independent of raster height.
        let ticks = crate::local::schedule(1, exposure, readout, samples)?
            .iter()
            .map(|b| mid + 240. * b.offset)
            .collect::<Vec<_>>();
        if ticks.iter().any(|t| !(0.0..=592.).contains(t)) {
            return Err("clock outside the 240 Hz swing".into());
        }
        rows.push(json!({"pts":p.checked_sub(pts[start]).ok_or("clock overflow")?,"mid":mid,"ticks":ticks}));
    }
    Ok(rows)
}

pub fn profile(row: &Value, record: &Value, probe: &Value) -> Result<(Value, Value)> {
    let view = string(&row["view"])?;
    let name = match view {
        "behind" => "trailArm",
        "trail" => "rear",
        "lead" => "lead",
        _ => return Err("unknown camera position".into()),
    };
    let portrait = view == "behind";
    let c = &record["capture"];
    let (stream, rotation) = recorded::stream(view, c, probe)?;
    if record["viewpoint"] != name
        || record["mount"] != if portrait { "portrait" } else { "landscape" }
        || record["interrupted"] == true
        || !record["foam"].is_null()
        || number(&record["teeMM"])? != 0.
        || number(&row["teeMM"])? != 0.
        || number(&c["fps"])? != 240.
        || stream["time_base"] != "1/60000"
    {
        return Err("expected an unteed 1080p 240 Hz recording with matching camera".into());
    }
    let center = pixel(row)?;
    let pose = recorded::pose(view, record, (!portrait).then_some(center))?;
    let setup = P::from_array(serde_json::from_value(pose["setup_px"].clone())?);
    if portrait && (setup - (2. * center + 0.5)).abs().max_element() > 1e-5 {
        return Err("Behind marker disagrees with saved lock".into());
    }
    if list(&probe["packets"])?.iter().any(|p| !p["pts"].is_i64()) {
        return Err("expected integer presentation times".into());
    }
    let pts = recorded::timestamps(probe)?;
    let marker = number(&row["marker"])?;
    let diff = |i: usize| (pts[i] as f64 - marker * TIMEBASE).abs();
    let nearest = (0..pts.len())
        .min_by(|&i, &j| diff(i).total_cmp(&diff(j)))
        .ok_or("missing timestamps")?;
    if diff(nearest) > 1. || nearest < BEFORE || nearest + AFTER > pts.len() {
        return Err("need a matching PTS and full window".into());
    }
    let ticks = &pts[nearest - BEFORE..nearest + AFTER];
    let mut deltas = ticks
        .windows(2)
        .map(|w| (w[1] - w[0]) as f64)
        .collect::<Vec<_>>();
    if !(0.0039..=0.0046).contains(&(median(&mut deltas) / TIMEBASE)) {
        return Err("expected a 240 Hz packet cadence".into());
    }
    let gaps = deltas.iter().filter(|&&d| d > 375.).count();
    let moved = record["mountChanged"] == true
        || !record["continuous"]["lastProgressBeforeMountChange"].is_null();
    let up = point(&record["upRaw"])?;
    let eligible = match view {
        "lead" => {
            (45.0..=75.).contains(&-number(&pose["pitch_deg"])?)
                && number(&pose["roll_deg"])?.abs() <= 1.5
        }
        "behind" => up.x < -0.7 && up.y.abs() < 0.35,
        _ => up.y > 0.7,
    };
    let result = json!({"camera":pose["camera"],"pts":ticks.iter().map(|p|p-ticks[0]).collect::<Vec<_>>(),
        "timescale":60_000,"exposure_s":c["exposure"],"iso":c["iso"],"rotation_deg":rotation,"readout_s":null,
        "last_rest":BEFORE-1,"development_only":true,"mount_changed":moved,"initial_angle_in_range":eligible,
        "source_view":view,"clock_source":"original_mov_pts","heading_source":pose["heading_source"],"pose_verified":false});
    let clock = plan(&result, BEFORE, AFTER, 1)?;
    let rest = RADIUS * V::Z;
    let xy = projected(&pose["camera"], rest, rest, false)?.ok_or("no projection")?;
    if (xy - setup).abs().max_element() > 1e-5 {
        return Err("inconsistent camera projection".into());
    }
    let summary = json!({"setup_px":pose["setup_px"],"initial_pitch_deg":pose["pitch_deg"],"sensor_roll_deg":pose["roll_deg"],
        "initial_yaw_deg":pose["yaw_deg"],"height_cm":record["lensCM"],"mount_changed":moved,
        "initial_angle_in_range":eligible,"marker_s":row["marker"],"gaps":gaps,"frames":clock.len(),
        "subframes":clock.iter().map(|r|r["ticks"].as_array().unwrap().len()).sum::<usize>()});
    Ok((result, summary))
}

fn select(
    rows: &[Value],
    exclude: &BTreeSet<i64>,
    mut inputs: impl FnMut(&Value) -> Result<(Value, Value)>,
) -> Result<(Value, Value)> {
    let mut ids = BTreeSet::new();
    for row in rows {
        if !VIEWS.contains(&string(&row["view"])?) {
            return Err("unknown camera position".into());
        }
        if !ids.insert(id(row)?) {
            return Err("duplicate markers".into());
        }
    }
    if !exclude.is_subset(&ids) {
        return Err("unknown exclusions".into());
    }
    let mut profiles = json!({});
    let mut summary = json!({
        "scope":"Development framing only. Initial tilt, entered height, aim and exposure may differ at the event. No independent pose truth.",
        "selection":"Closest non-Driver unteed marker to each view's median rest pixel. Markers can share a mount. Different recordings supply each view.",
        "timing":"Actual packet intervals. Align the synthetic strike just before the reviewed marker. Run each view separately. Readout unknown.",
        "views":{}});
    for view in VIEWS {
        let mut markers = 0;
        let mut excluded = 0;
        let mut movies = BTreeSet::new();
        let mut candidates = Vec::new();
        for r in rows.iter().filter(|r| r["view"] == view) {
            markers += 1;
            movies.insert(string(&r["file"])?);
            if exclude.contains(&id(r)?) {
                excluded += 1;
                continue;
            }
            if !string(&r["club"])?.trim().eq_ignore_ascii_case("driver")
                && number(&r["teeMM"])? == 0.
            {
                candidates.push((r, pixel(r)?));
            }
        }
        if candidates.is_empty() {
            return Err(format!("missing unteed {view} marker").into());
        }
        let center = P::from_array(std::array::from_fn(|k| {
            median(&mut candidates.iter().map(|(_, p)| p[k]).collect::<Vec<_>>())
        }));
        let (row, _) = candidates
            .iter()
            .min_by(|a, b| a.1.distance(center).total_cmp(&b.1.distance(center)))
            .unwrap();
        let (record, probe) = inputs(row)?;
        let (p, mut detail) = profile(row, &record, &probe)?;
        detail["markers"] = json!(markers);
        detail["available"] = json!(candidates.len());
        detail["excluded_by_review"] = json!(excluded);
        detail["movies"] = json!(movies.len());
        profiles[view] = p;
        summary["views"][view] = detail;
    }
    Ok((profiles, summary))
}

pub fn derive(rows: &[Value], root: &Path, exclude: &BTreeSet<i64>) -> Result<(Value, Value)> {
    let root = root.canonicalize()?;
    select(rows, exclude, |row| {
        let movie = root.join(string(&row["file"])?).canonicalize()?;
        let sidecar = movie.with_file_name("capture.json").canonicalize()?;
        if !movie.starts_with(&root)
            || !sidecar.starts_with(&root)
            || !movie
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("mov"))
        {
            return Err("expected local MOV and sidecar inside study".into());
        }
        Ok((
            read(&sidecar)?,
            recorded::probe(&movie, Some(number(&row["marker"])?))?,
        ))
    })
}

pub fn run(args: &[String]) -> Result<()> {
    let [markers, root, out, opts @ ..] = args else {
        return Err(
            "expected continuous-camera MARKERS.json MOVIES NEW_OUTPUT [--exclude ID ...]".into(),
        );
    };
    let exclude = match opts {
        [] => BTreeSet::new(),
        [flag, ids @ ..] if flag == "--exclude" && !ids.is_empty() => ids
            .iter()
            .map(|s| s.parse::<i64>())
            .collect::<std::result::Result<BTreeSet<_>, _>>()?,
        _ => return Err("expected --exclude ID ...".into()),
    };
    let rows = read(Path::new(markers))?;
    let (profiles, summary) = derive(list(&rows)?, Path::new(root), &exclude)?;
    let dest = Path::new(out);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(dest)?;
    write(&dest.join("profiles.json"), &profiles)?;
    write(&dest.join("summary.json"), &summary)
}

#[cfg(test)]
mod tests;
