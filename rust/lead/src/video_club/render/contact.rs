//! Diagnostic surface clearance. Neither a closed-volume containment
//! classifier nor a claim of continuous-time contact between samples.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
pub(crate) const TOLERANCE: f64 = 0.05;

pub fn triangle_gap_mm(faces: &[[V; 3]], center: V) -> Result<f64> {
    if !center.is_finite() {
        return Err("nonfinite ball position".into());
    }
    let mut best = f64::INFINITY;
    for &[a, b, c] in faces {
        if !a.is_finite() || !b.is_finite() || !c.is_finite() {
            return Err("nonfinite clubhead face".into());
        }
        let n = (b - a).cross(c - a);
        let scale = n.length_squared();
        if scale <= 1e-18 {
            continue;
        }
        let height = n.dot(center - a);
        let perpendicular = height * height / scale;
        if perpendicular >= best {
            continue;
        }
        let mut inside = true;
        for (start, end) in [(a, b), (b, c), (c, a)] {
            let edge = end - start;
            let delta = center - start;
            inside &= edge.cross(delta).dot(n) >= 0.;
            let t = (edge.dot(delta) / edge.length_squared()).clamp(0., 1.);
            best = best.min((delta - edge * t).length_squared());
        }
        if inside {
            best = best.min(perpendicular);
        }
    }
    if !best.is_finite() {
        return Err("no nondegenerate clubhead faces".into());
    }
    Ok((best.sqrt() - RADIUS) * 1000.)
}

impl Club {
    pub(crate) fn screen(&self, hit: usize, home: V, velocity: V) -> Result<Value> {
        if hit == 0 || self.track.len().saturating_sub(hit) < 3 {
            return Err("expected a strike with two follow-through keys".into());
        }
        let time = hit as f64;
        let mut before = f64::INFINITY;
        let mut after = f64::INFINITY;
        let mut previous = f64::INFINITY;
        let mut gap = 0.;
        let mut nearest = (0., f64::INFINITY);
        let mut overlaps = vec![];
        let end = (hit + 2) * 4;
        for key in (0..=end)
            .map(|i| i as f64 / 4.)
            .chain([time - TAP, time + TAP])
        {
            let ball = TO_STAGE.transpose() * flight(home, (key - time) / self.fps, velocity);
            let (shift, basis) = self.at(key);
            let d = triangle_gap_mm(&self.triangles, basis.transpose() * (ball - shift))?;
            if d < nearest.1 {
                nearest = (key, d);
            }
            if key <= time - 1. {
                previous = previous.min(d);
            }
            if key < time {
                before = before.min(d);
            } else if key > time {
                after = after.min(d);
            } else {
                gap = d;
            }
            if d < -TOLERANCE {
                overlaps.push(key);
            }
        }
        overlaps.sort_by(f64::total_cmp);
        let mut flags = vec![];
        for (condition, flag) in [
            (before < -TOLERANCE, "early_overlap"),
            (gap.abs() > TOLERANCE, "strike_clearance"),
            (after < -TOLERANCE, "late_overlap"),
            (nearest.0 != time, "minimum_off_key"),
        ] {
            if condition {
                flags.push(flag);
            }
        }
        if flags.is_empty() {
            flags.push("clear");
        }
        let keys = overlaps
            .iter()
            .map(|v| {
                format!("{v:.5}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join(" ");
        Ok(
            json!({"strike_key":hit,"closest_key":nearest.0,"strike_gap_mm":gap,"sample_count":end+3,
            "before_min_mm":before,"after_min_mm":after,"through_previous_key_min_mm":previous,
            "overlap_count":overlaps.len(),"overlap_keys":keys,"flags":flags.join("|"),
            "ball_x_m":home.x,"ball_y_m":home.y,"ball_z_m":home.z,"vx_mps":velocity.x,"vy_mps":velocity.y,"vz_mps":velocity.z}),
        )
    }
}
fn one(folder: &Path, row: &Value, views: &serde_json::Map<String, Value>) -> Result<Value> {
    let id = text(&row["id"])?;
    let file = folder.join(format!("animated/{id}.usdc"));
    let club = Club::open(&file)?;
    let top = index(&row["top_key"])?;
    let hit = index(&row["impact_key"])?;
    if index(&row["frames"])? != club.track.len()
        || (number(&row["fps"])? - club.fps).abs() > 1e-5
        || top == 0
        || top >= hit
    {
        return Err(format!("stale animation index for {id}"));
    }
    let view = if let Some(v) = views.get(id) {
        if index(&v["impact"])? != hit
            || index(&v["top"])? != top
            || (number(&v["fps"])? - club.fps).abs() > 1e-5
        {
            return Err(format!("stale staged timing for {id}"));
        }
        v.clone()
    } else {
        let (speed, launch) = match text(&row["model"])? {
            "Driver" => (66, 11),
            "3W" => (59, 14),
            "7i" => (51, 16),
            "PW" => (37, 26),
            _ => return Err("unknown club".into()),
        };
        let mut camera = views.values().next().unwrap().clone();
        camera["top"] = json!(top);
        camera["impact"] = json!(hit);
        club.course(&camera,&json!({"setting":if row["model"]=="Driver"{"tee"}else{"practice"},"seed":1,"distance":10.,"azimuth":0.,"light":1.,"tint":[1,1,1],"speed":speed,"launch":launch}))?
    };
    let mut data = club.screen(
        hit,
        vector(&view["ball_m"])?,
        vector(&view["velocity_mps"])?,
    )?;
    data["id"] = json!(id);
    data["use"] = json!("diagnostic_only");
    data["model"] = row["model"].clone();
    data["hand"] = row["hand"].clone();
    data["fps"] = json!(club.fps);
    data["placement"] = json!(if views.contains_key(id) {
        "staged"
    } else {
        "hypothetical"
    });
    data["stage_sha256"] = json!(format!(
        "{:x}",
        Sha256::digest(fs::read(file).map_err(error)?)
    ));
    Ok(data)
}
pub fn library_contact(folder: &Path, views: &Value, out: &Path) -> Result<String> {
    let rows = read_csv(&folder.join("index.csv"))?;
    let views = views.as_object().ok_or("missing indexed views")?;
    let ids = rows
        .iter()
        .map(|v| text(&v["id"]))
        .collect::<Result<BTreeSet<_>>>()?;
    if views.is_empty()
        || ids.len() != rows.len()
        || !views.keys().all(|id| ids.contains(id.as_str()))
        || !ids.iter().all(|id| valid_id(id))
    {
        return Err("expected unique clip identifiers and at least one indexed view".into());
    }
    let records = rows
        .iter()
        .map(|row| one(folder, row, views))
        .collect::<Result<Vec<_>>>()?;
    let count = |flag: &str| {
        records
            .iter()
            .filter(|r| r["flags"].as_str().unwrap().split('|').any(|f| f == flag))
            .count()
    };
    let total = records
        .iter()
        .map(|r| r["sample_count"].as_u64().unwrap())
        .sum::<u64>()
        .to_string();
    let mut samples = String::new();
    for (i, c) in total.chars().enumerate() {
        if i > 0 && (total.len() - i).is_multiple_of(3) {
            samples.push(',');
        }
        samples.push(c);
    }
    let max = records
        .iter()
        .map(|v| v["strike_gap_mm"].as_f64().unwrap())
        .fold(f64::NEG_INFINITY, f64::max);
    let staged = records
        .iter()
        .filter(|r| r["placement"] == "staged" && r["flags"] == "clear")
        .count();
    let n = records.len();
    let report = format!(
        "Clubhead and ball clearance | Diagnostic only

{n} animations and {samples} sampled poses
{} passed all sampled checks, including {staged} of {} staged views.
{} need review under these placement assumptions.

Flags by animation, with possible overlap between categories

- Surface overlap before the estimated strike in {}.
- Absolute gap above {TOLERANCE} mm at the indexed strike in {}.
- Surface overlap after the estimated strike in {}.
- Minimum signed clearance outside the indexed strike in {}.
- The largest signed gap at the indexed strike is {max:.3} mm.

Staged views use the supplied course positions and velocities. For the other
{} takes the screen places a hypothetical ball tangent to the
score-line plane at the indexed strike. Driver shots use a 48 mm ball center
height. For other clubs, the ball rests on flat ground. Illustrative launch profiles follow.
Driver 66 m/s at 11°, 3W 59 m/s at 14°, 7i 51 m/s at 16°, PW 37 m/s at 26°.

The sphere diameter is 42.67 mm. Distances are to triangulated head surfaces.
Negative clearance below -{TOLERANCE} mm flags an overlap. Sampling uses quarter
keys from setup through two keys after the strike, plus ±{TAP} keys around
it. Ball motion follows the specified initial velocity and vertical gravity.
CSV positions and velocities are in the Z-up course frame.

This screen leaves every source key intact. It cannot establish continuous
clearance, real impact timing, launch physics, or agreement with a recording.
Every row is diagnostic only, including those marked clear.
",
        count("clear"),
        views.len(),
        n - count("clear"),
        count("early_overlap"),
        count("strike_clearance"),
        count("late_overlap"),
        count("minimum_off_key"),
        n - views.len()
    );
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.recursive(true).create(out).map_err(error)?;
    let fields="id use model hand placement flags fps strike_key closest_key strike_gap_mm sample_count before_min_mm after_min_mm through_previous_key_min_mm overlap_count overlap_keys ball_x_m ball_y_m ball_z_m vx_mps vy_mps vz_mps stage_sha256";
    write_csv(
        &out.join("contact.csv"),
        &records,
        &fields.split_ascii_whitespace().collect::<Vec<_>>(),
    )?;
    fs::write(out.join("contact.txt"), &report).map_err(error)?;
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn face_edge_vertex_and_interpolated_sweep() -> Result<()> {
        for tri in [[V::ZERO, V::X, V::Y], [V::Y, V::X, V::ZERO]] {
            for (center, d) in [
                (V::new(0.2, 0.4, 0.03), 0.03),
                (V::new(-0.01, 0.5, 0.), 0.01),
                (V::new(-0.03, -0.04, 0.), 0.05),
            ] {
                assert!((triangle_gap_mm(&[tri], center)? - (d - RADIUS) * 1000.).abs() < 1e-10);
            }
        }
        assert!(triangle_gap_mm(&[[V::ZERO; 3]], V::ZERO).is_err());
        let points = [
            V::new(0., -0.02, -0.8),
            V::new(0., 0.02, -0.8),
            V::new(0., -0.02, -0.84),
            V::new(0., 0.02, -0.84),
        ];
        let club = Club {
            fps: 30.,
            track: [-0.08, 0.08, -0.09, -0.06, -RADIUS, 0.02, 0.1]
                .map(|x| (V::new(x, RADIUS, 0.82), M::IDENTITY))
                .to_vec(),
            grooves: points.to_vec(),
            triangles: vec![
                [points[0], points[1], points[3]],
                [points[0], points[3], points[2]],
            ],
        };
        let r = club.screen(4, V::Z * RADIUS, V::new(25., 0., 8.))?;
        assert_eq!(r["closest_key"], 0.5);
        assert!(r["overlap_keys"].as_str().unwrap().contains("0.5"));
        assert!(number(&r["strike_gap_mm"])?.abs() < 0.0001 && number(&r["after_min_mm"])? > 0.);
        assert!(face_origin(&[V::ZERO; 4], club.track[0]).is_err());
        assert!(face_origin(&points, (V::ZERO, M::from_rotation_z(std::f64::consts::PI))).is_err());
        assert!(
            face_origin(&points, (V::new(0.1, 0.04, 0.81), M::IDENTITY))?
                .abs_diff_eq(V::new(-0.1 - RADIUS, -0.01, 0.), 1e-10)
        );
        Ok(())
    }
    #[test]
    fn rejects_ambiguous_external_or_missing_identifiers() -> Result<()> {
        let d = tempfile::tempdir().map_err(error)?;
        let dest = d.path().join("checks");
        for (ids, key) in [
            ("take", "absent"),
            ("take\ntake", "take"),
            ("../take", "../take"),
        ] {
            fs::write(d.path().join("index.csv"), format!("id\n{ids}\n")).map_err(error)?;
            assert!(library_contact(d.path(), &json!({key:{}}), &dest).is_err());
        }
        assert!(!dest.exists());
        Ok(())
    }
    #[test]
    #[ignore = "private detailed swing archive and usdcat"]
    fn archived_contact() -> Result<()> {
        let dir = rig::pose::archive()?
            .0
            .join("../video-detail-20261218/course");
        let d = tempfile::tempdir().map_err(error)?;
        let mut views = read(&dir.join("views.json"))?;
        let report = library_contact(&dir, &views, d.path())?;
        assert_eq!(
            report,
            fs::read_to_string(dir.join("checks/contact.txt")).map_err(error)?
        );
        let expected = read_csv(&dir.join("checks/contact.csv"))?;
        let found = read_csv(&d.path().join("contact.csv"))?;
        assert_eq!((expected.len(), found.len()), (142, 142));
        for (e, f) in expected.iter().zip(found) {
            for (k, v) in e.as_object().unwrap() {
                if let Ok(x) = number(v) {
                    assert!(
                        (x - number(&f[k])?).abs() < 0.0005,
                        "{} {k}: {x} vs {}",
                        e["id"],
                        f[k]
                    );
                } else {
                    assert_eq!(v, &f[k], "{} {k}", e["id"]);
                }
            }
        }
        views["H069"]["impact"] = json!(4);
        assert!(library_contact(&dir, &views, d.path())
            .unwrap_err()
            .contains("stale staged timing"));
        assert_eq!(
            report,
            fs::read_to_string(d.path().join("contact.txt")).map_err(error)?
        );
        Ok(())
    }
}
