//! Validate keyed skeletons and a rigid tool before reporting geometric
//! review flags. Contact and physical realism remain separate questions.
use super::*;
use crate::pilot::tool::usdcat;
use std::collections::{BTreeMap, BTreeSet};
pub(super) mod stage;
const WRISTS: [V; 2] = [V::new(0.035, -0.034, 0.064), V::new(-0.036, -0.039, -0.019)];
const GROUPS: [&str; 3] = ["torso", "head", "arm"];
const FIELDS: &[&str] = &[
    "id",
    "hand",
    "model",
    "frames",
    "fps",
    "status",
    "left_wrist_mm",
    "right_wrist_mm",
    "wrist_rotation_entry",
    "joint_fk_mm",
    "rigid_error",
    "shaft_mm",
    "butt_to_grooves_mm",
    "shaft_drift_mm",
    "head_reach_drift_mm",
    "head_span_drift_mm",
    "min_sole_mm",
    "min_sole_key",
    "impact_sole_mm",
    "min_shoe_mm",
    "torso_keys",
    "torso_first",
    "torso_exposed_keys",
    "torso_handle_keys",
    "head_keys",
    "head_first",
    "head_exposed_keys",
    "head_handle_keys",
    "arm_keys",
    "arm_first",
    "arm_exposed_keys",
    "arm_handle_keys",
    "handle_keys",
    "handle_indices",
    "exposed_keys",
    "exposed_indices",
    "distal_keys",
    "distal_indices",
    "handle_distal_keys",
    "crossing_keys",
    "review",
];

pub fn manifest(folder: &Path) -> Result<Vec<Value>> {
    let records = read_csv(&folder.join("index.csv"))?;
    let ids: BTreeSet<_> = records
        .iter()
        .filter_map(|v| v["id"].as_str().map(str::to_owned))
        .collect();
    let mut files = BTreeSet::new();
    for f in fs::read_dir(folder.join("animated")).map_err(error)? {
        let p = f.map_err(error)?.path();
        if p.extension().is_some_and(|v| v == "usdc") {
            files.insert(
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or("invalid filename")?
                    .to_owned(),
            );
        }
    }
    if records.is_empty() || records.len() != ids.len() || ids != files {
        return Err("invalid animated ID set".into());
    }
    Ok(records)
}
#[derive(Default)]
struct Crossings {
    region: [BTreeSet<usize>; 3],
    handle: [BTreeSet<usize>; 3],
    shaft: [BTreeSet<usize>; 3],
    distal: BTreeSet<usize>,
    distal_handle: BTreeSet<usize>,
}
impl Crossings {
    fn observe(
        &mut self,
        key: usize,
        points: &[V],
        triangles: &[([usize; 3], usize)],
        (center, axes): (V, M),
        lo: f64,
        hi: f64,
    ) {
        let local: Vec<_> = points
            .iter()
            .map(|p| axes.transpose() * (*p - center))
            .collect();
        for &(ids, group) in triangles {
            let Some(z) = skin::crossing(ids.map(|i| local[i]), lo, hi) else {
                continue;
            };
            self.region[group].insert(key);
            if z >= -0.15 {
                self.handle[group].insert(key);
            } else {
                self.shaft[group].insert(key);
            }
            if group != 2 || WRISTS.iter().all(|v| v.distance(z * V::Z) > 0.08) {
                self.distal.insert(key);
                if z >= -0.15 {
                    self.distal_handle.insert(key);
                }
            }
        }
    }
    fn report(&self) -> Value {
        let union = |keys: &[BTreeSet<usize>]| -> BTreeSet<usize> {
            keys.iter().flatten().copied().collect()
        };
        let mut out = json!({"crossing_keys":union(&self.region).len(),"handle_distal_keys":self.distal_handle.len()});
        for (i, name) in GROUPS.iter().enumerate() {
            let region = &self.region[i];
            out[format!("{name}_keys")] = json!(region.len());
            out[format!("{name}_first")] = region.first().map_or(json!(""), |v| json!(v));
            out[format!("{name}_exposed_keys")] = json!(self.shaft[i].len());
            out[format!("{name}_handle_keys")] = json!(self.handle[i].len());
        }
        for (name, keys) in [
            ("handle", &union(&self.handle)),
            ("exposed", &union(&self.shaft)),
            ("distal", &self.distal),
        ] {
            out[format!("{name}_keys")] = json!(keys.len());
            out[format!("{name}_indices")] = json!(keys
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(" "));
        }
        out
    }
}
struct Dimensions {
    lo: f64,
    hi: f64,
    length: f64,
    wrists: [V; 2],
    landmarks: [V; 5],
}
fn dimensions(tool: &stage::Tool, r: &Value) -> Result<Dimensions> {
    let sign = if r["hand"] == "L" { -1. } else { 1. };
    let length = match text(&r["model"])? {
        "Driver" => 1.1355609,
        "3W" => 1.0670167,
        "7i" => 0.92627146,
        "PW" => 0.8946988,
        _ => return Err("unknown club".into()),
    };
    let mesh = &tool.meshes;
    let hi = mesh["Shaft/Butt"]
        .iter()
        .map(|v| v.z)
        .fold(f64::NEG_INFINITY, f64::max);
    let lo = mesh["Shaft/Hosel"]
        .iter()
        .map(|v| v.z)
        .fold(f64::INFINITY, f64::min);
    let grip = mesh["Shaft/Grip"]
        .iter()
        .map(|v| v.z)
        .fold(f64::INFINITY, f64::min);
    if (hi - 0.1).abs() >= 1e-6
        || (hi - lo - 0.003 - length).abs() >= 1e-6
        || (grip + 0.15).abs() >= 1e-6
    {
        return Err("shaft dimensions or grip extent".into());
    }
    if number(&r["estimated_direction"])? != sign || tool.face.y * sign >= -0.025 {
        return Err("head or hand mirror".into());
    }
    let mut wrists = WRISTS.map(|v| v * V::new(1., -sign, 1.));
    for (name, at) in ["Hands/Lead", "Hands/Trail"].into_iter().zip(wrists) {
        let mut nearest = f64::INFINITY;
        let mut far = 0_f64;
        for v in &mesh[name] {
            nearest = nearest.min(v.distance(at));
            far = far.max(v.distance(at));
        }
        if !(0.010..0.022).contains(&nearest) || far >= 0.115 {
            return Err("hand and wrist anchor mismatch".into());
        }
    }
    if sign < 0. {
        wrists.reverse();
    }
    let low = *tool
        .head
        .iter()
        .min_by(|a, b| a.y.total_cmp(&b.y))
        .ok_or("missing head")?;
    let high = *tool.head.iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    Ok(Dimensions {
        lo,
        hi,
        length,
        wrists,
        landmarks: [hi * V::Z, (lo + 0.003) * V::Z, tool.face, low, high],
    })
}
#[derive(Default)]
struct Assets {
    models: BTreeMap<String, skin::Garment>,
    tools: BTreeMap<String, stage::Tool>,
}
impl Assets {
    fn verify(&mut self, row: &Value, folder: &Path, base: &Path) -> Result<Value> {
        let id = text(&row["id"])?;
        let data = stage::read(folder, row)?;
        let original = stage::decode(
            &usdcat(&base.join(format!("motions/{id}.usdc")), None)?,
            row,
            false,
        )?;
        let side = text(&row["hand"])?;
        let model = format!("{}_{side}", text(&row["variant"])?);
        let club = format!("{}_{side}", text(&row["model"])?);
        if !self.models.contains_key(&model) {
            self.models.insert(
                model.clone(),
                skin::Garment::open(
                    &folder.join(format!("assets/{model}.usdc")),
                    Some(side == "L"),
                )?,
            );
        }
        if !self.tools.contains_key(&club) {
            self.tools
                .insert(club.clone(), stage::Tool::open(folder, row)?);
        }
        let g = &self.models[&model];
        let tool = &self.tools[&club];
        let dims = dimensions(tool, row)?;
        let mut crossing = Crossings::default();
        let mut gap = [0_f64; 2];
        let mut rot = 0_f64;
        let mut drift = [0_f64; 3];
        let mut shoe = f64::INFINITY;
        let mut soles = vec![];
        let mut residual = original.residual.max(data.rig.residual);
        for (i, &(center, axes)) in data.tool.iter().enumerate() {
            let p = &data.rig.points[i];
            let w = &data.rig.world[i];
            let diff = p[0] - original.points[i][0];
            if diff.x.abs().max(diff.z.abs()) >= 1e-6
                || w[..5]
                    .iter()
                    .zip(&original.world[i][..5])
                    .any(|(a, b)| !a.abs_diff_eq(*b, 4e-6))
            {
                return Err("horizontal root drift or trunk orientation changed".into());
            }
            residual = residual.max(stage::rigid(axes)?);
            for (j, k) in [8, 12].into_iter().enumerate() {
                gap[j] = gap[j].max(1000. * p[k].distance(center + axes * dims.wrists[j]));
                rot = rot.max(
                    (w[k] - axes)
                        .to_cols_array()
                        .iter()
                        .map(|v| v.abs())
                        .fold(0., f64::max),
                );
            }
            let marks = dims.landmarks.map(|v| center + axes * v);
            for (j, (a, b)) in [(0, 1), (0, 2), (3, 4)].into_iter().enumerate() {
                drift[j] = drift[j].max(
                    (marks[a].distance(marks[b]) - dims.landmarks[a].distance(dims.landmarks[b]))
                        .abs(),
                );
            }
            let up = axes.transpose().y_axis;
            soles.push(
                center.y
                    + tool
                        .head
                        .iter()
                        .map(|v| v.dot(up))
                        .fold(f64::INFINITY, f64::min),
            );
            let points = g.pose(p, w);
            if points.iter().any(|v| !v.is_finite()) {
                return Err("nonfinite skinned vertex".into());
            }
            for &j in &g.shoes {
                shoe = shoe.min(points[j].y);
            }
            crossing.observe(i, &points, &g.triangles, (center, axes), dims.lo, dims.hi);
        }
        if drift.iter().any(|&v| v >= 2e-6) || gap.iter().any(|&v| v > 0.1) || rot >= 5e-6 {
            return Err("length change or wrist attachment".into());
        }
        let (lowest, &sole) = soles
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        let hit = index(&row["impact_key"])?;
        if (sole * 1000. - number(&row["min_head_height_mm"])?).abs() >= 0.01
            || (soles[hit] * 1000. - number(&row["impact_sole_height_mm"])?).abs() >= 0.01
        {
            return Err("manifest clearance".into());
        }
        let mut flags = vec![];
        for (i, name) in GROUPS.iter().enumerate() {
            if !crossing.region[i].is_empty() {
                flags.push(format!("{name}_crossing"));
            }
        }
        if sole < -0.001 {
            flags.push("head_below_floor".into());
        }
        if shoe < -0.001 {
            flags.push("shoe_below_floor".into());
        }
        let mut value = json!({"id":id,"hand":side,"model":row["model"],"frames":data.tool.len(),"fps":number(&row["fps"])?,"status":"pass","left_wrist_mm":gap[0],"right_wrist_mm":gap[1],"wrist_rotation_entry":rot,"joint_fk_mm":1000.*data.rig.error.max(original.error),"rigid_error":residual,"shaft_mm":1000.*dims.length,"butt_to_grooves_mm":1000.*dims.landmarks[0].distance(tool.face),"shaft_drift_mm":drift[0]*1000.,"head_reach_drift_mm":drift[1]*1000.,"head_span_drift_mm":drift[2]*1000.,"min_sole_mm":1000.*sole,"min_sole_key":lowest,"impact_sole_mm":1000.*soles[hit],"min_shoe_mm":1000.*shoe,"review":if flags.is_empty(){"none".into()}else{flags.join("|")}});
        value
            .as_object_mut()
            .unwrap()
            .extend(crossing.report().as_object().unwrap().clone());
        Ok(value)
    }
}
fn summary(rows: &[Value], labels: &BTreeMap<String, Value>) -> Result<String> {
    use std::fmt::Write;
    let col = |k: &str| -> Vec<f64> {
        rows.iter()
            .map(|r| number(&r[k]).expect("validated numeric field"))
            .collect()
    };
    let hi = |k: &str| col(k).into_iter().fold(f64::NEG_INFINITY, f64::max);
    let lo = |k: &str| col(k).into_iter().fold(f64::INFINITY, f64::min);
    let qty = |k: &str| {
        let values = col(k);
        format!(
            "{} clips, {} keys",
            values.iter().filter(|&&v| v > 0.).count(),
            values.iter().sum::<f64>() as usize
        )
    };
    let mut report = "Animated golf clubs | File validation and geometry review\n\n".to_owned();
    let right = rows.iter().filter(|r| r["hand"] == "R").count();
    let frames = col("frames").iter().sum::<f64>() as usize;
    writeln!(report,"Checked {} fitted clips at {frames} authored keys ({right} right, {} left). Every ID matched the source shortlist, frame range, rate, events and referenced assets.",rows.len(),rows.len()-right).unwrap();
    writeln!(report,"The 21-joint reconstruction compared normalized quaternion composition with a matrix hierarchy built from the native USD channels. Maximum joint difference {:.6} mm. Maximum wrist gaps {:.6} mm left and {:.6} mm right across {} comparisons.",hi("joint_fk_mm"),hi("left_wrist_mm"),hi("right_wrist_mm"),2*frames).unwrap();
    writeln!(report,"Maximum length drift {:.8} mm across shaft, head reach and head span. Minimum sole {:.3} mm and shoe {:.3} mm above Y = 0. Sole range at indexed strike {:.3} to {:.3} mm. These geometric heights do not verify ball contact.",hi("shaft_drift_mm").max(hi("head_reach_drift_mm")).max(hi("head_span_drift_mm")),lo("min_sole_mm"),lo("min_shoe_mm"),lo("impact_sole_mm"),hi("impact_sole_mm")).unwrap();
    writeln!(
        report,
        "\nRegion                 Handle                      Exposed shaft"
    )
    .unwrap();
    for (title, name) in [
        ("Torso and neck", "torso_"),
        ("Head and cap", "head_"),
        ("Arms and cuffs", "arm_"),
        ("Any screened region", ""),
    ] {
        writeln!(
            report,
            "{title:<23}{:<28}{}",
            qty(&format!("{name}handle_keys")),
            qty(&format!("{name}exposed_keys"))
        )
        .unwrap();
    }
    let mut counts = [0; 2];
    for row in rows {
        let id = text(&row["id"])?;
        let key = index(&labels[id]["impact_key"])?.to_string();
        for (i, name) in ["handle_indices", "exposed_indices"]
            .into_iter()
            .enumerate()
        {
            if text(&row[name])?.split_whitespace().any(|x| x == key) {
                counts[i] += 1;
            }
        }
    }
    writeln!(report,"\n{} have centreline crossings. At indexed strike {} clips flagged the handle and {} flagged exposed shaft. Priority review includes {} with torso or head crossings or arm crossings beyond 80 mm from both wrist anchors.",qty("crossing_keys"),counts[0],counts[1],qty("distal_keys")).unwrap();
    report+="The handle covers 250 mm below the butt. The exposed shaft continues to the hosel. Counts overlap across categories. Indices are zero-based. This screen excludes surface grazes, the clubhead, hand surfaces, legs and motion between keys. It cannot certify a collision-free pose or real-world accuracy.\n";
    Ok(report)
}
pub fn validate(folder: &Path, base: &Path, out: &Path) -> Result<String> {
    let rows = manifest(folder)?;
    let mut labels = BTreeMap::new();
    for entry in read_csv(&base.join("shortlist.csv"))?
        .into_iter()
        .filter(|r| r["speed"] == "Real-time")
    {
        if labels
            .insert(text(&entry["id"])?.to_owned(), entry)
            .is_some()
        {
            return Err("duplicate real-time ID".into());
        }
    }
    if rows.len() != labels.len() {
        return Err("real-time ID set mismatch".into());
    }
    let mut assets = Assets::default();
    let mut checked = vec![];
    for r in &rows {
        let id = text(&r["id"])?;
        let reference = labels.get(id).ok_or("unexpected motion ID")?;
        for key in [
            "frames",
            "source_start",
            "source_end",
            "impact_key",
            "top_key",
        ] {
            if r[key] != reference[key] {
                return Err("base manifest mismatch".into());
            }
        }
        checked.push(
            assets
                .verify(r, folder, base)
                .map_err(|e| format!("{id}: {e}"))?,
        );
    }
    let report = summary(&checked, &labels)?;
    for v in checked
        .iter_mut()
        .flat_map(|v| v.as_object_mut().unwrap().values_mut())
    {
        if v.is_f64() {
            *v = json!((number(v)? * 1e8).round_ties_even() / 1e8 + 0.);
        }
    }
    fs::create_dir_all(out).map_err(error)?;
    write_csv(&out.join("validation.csv"), &checked, FIELDS)?;
    fs::write(out.join("validation.txt"), &report).map_err(error)?;
    Ok(report)
}
pub fn run(args: &[String]) -> Result<()> {
    let opts = flags(args, &["--folder", "--base", "--out"])?;
    let get = |name: &str| {
        opts.get(name)
            .map(Path::new)
            .ok_or_else(|| format!("missing {name}"))
    };
    print!(
        "{}",
        validate(get("--folder")?, get("--base")?, get("--out")?)?
    );
    Ok(())
}

pub mod dynamics;

#[cfg(test)]
mod tests;
