//! Optional alternate support for the historic exchangeable mat lane.
//! A declared tee height always wins. The club's world motion is immutable.
use super::*;
use serde_json::json;
const HALF: f64 = 0.36;
fn steps(club: &str) -> impl Iterator<Item = f64> {
    let limit = if matches!(club, "3W" | "5W") {
        25
    } else if club.ends_with('i') {
        15
    } else {
        10
    };
    (5..=limit).step_by(5).map(|v| v as f64 * 0.001)
}
pub fn fit(
    row: &Value,
    volume: Option<f64>,
    pose: impl Fn(f64) -> (V, M),
) -> Result<(Value, Value)> {
    let scene = &row["scene"];
    let name = text(&row["club"])?;
    let original = contact::interaction(row, volume, false, &pose)?;
    let before = contact::interaction(row, volume, true, &pose)?;
    let support = tee_height(name, scene)?;
    let mut lie = json!({"variant":"original","recess_m":0.,"support_m":support,
        "original_overlap_m":original["overlap"],"profile_overlap_m":before["overlap"],
        "profile_exclusions":before["exclusions"],"original_exclusions":original["exclusions"]});
    if scene.get("tee_mm").is_some() || before["exclusions"] != json!(["mat_overlap"]) {
        return Ok((lie, before));
    }
    let overlap = value(&before["overlap"])?;
    let Some(depth) = steps(name).find(|v| overlap <= v + 0.00175) else {
        return Ok((lie, before));
    };
    let vertices = sole(name, volume, true, false)?;
    let pile = contact::pile("mat")?;
    let mut within = true;
    let after = contact::interaction(row, volume, true, |t| {
        let (head, face) = pose(t);
        if vertices.iter().any(|&p| {
            let v = face * p + head;
            v.z <= pile && (v.x.abs() >= 0.89 || v.y.abs() >= HALF - 0.005)
        }) {
            within = false
        }
        (head + V::Z * depth, face)
    })?;
    if within && after["training_ok"] == true {
        lie["variant"] = json!("recessed-tee");
        lie["support_m"] = json!(support + depth);
        lie["recess_m"] = json!(depth);
        return Ok((lie, after));
    }
    Ok((lie, before))
}
pub(super) fn depth(plan: &Value) -> Result<f64> {
    let lie = &plan["lie"];
    if lie.is_null() || lie["variant"] == "original" {
        return Ok(0.);
    }
    let d = value(&lie["recess_m"])?;
    if lie["variant"] != "recessed-tee"
        || plan.get("venue").is_none()
        || plan["scene"]["ground"] != "mat"
        || plan["scene"].get("tee_mm").is_some()
        || !steps(text(&plan["club"])?).any(|step| step == d)
        || (value(&lie["support_m"])? - value(&plan["tee"])? - d).abs() > 1e-8
    {
        return Err("incompatible mat insert".into());
    }
    Ok(d)
}
pub(super) fn mat(s: &mut Layer, d: f64) {
    let (bottom, top) = (-0.0395, -d - 0.0004);
    s.cuboid(
        "Backing",
        [0., 0., (top + bottom) / 2.],
        [1.84, 2.68, top - bottom],
        "Rubber",
    );
    let mut pts = Vec::new();
    let mut uv = Vec::new();
    let mut faces = Vec::new();
    for (i, (lo, hi, z)) in [(-1.31, -HALF, 0.), (-HALF, HALF, -d), (HALF, 1.31, 0.)]
        .into_iter()
        .enumerate()
    {
        for (x, y) in [(-0.895, lo), (0.895, lo), (0.895, hi), (-0.895, hi)] {
            pts.push(V::new(x, y, z));
            let shift = if i == 1 { [0.13, 0.32] } else { [0.; 2] };
            uv.push([x / 1.45 + shift[0], y / 1.45 + shift[1]])
        }
        faces.push((i * 4..i * 4 + 4).collect());
        if i != 1 {
            s.cuboid(
                &format!("StancePad{i}"),
                [0., (lo + hi) / 2., -d / 2. - 0.0004],
                [1.79, hi - lo, d],
                "Foam",
            )
        }
    }
    s.mesh("Mat", &pts, &faces, "Artificial", false, Some(&uv));
}
pub(super) fn tuft(p: V, d: f64) -> V {
    if p.y.abs() < HALF {
        p - d * V::Z
    } else {
        p
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn arc(d: f64, name: &str, ground: &str, y: f64, explicit: bool) -> Result<(Value, Value)> {
        let mut row = json!({"club":name,"scene":{"ground":ground,"seed":361}});
        if explicit {
            row["scene"]["tee_mm"] = json!(0)
        }
        let z = -sole(name, None, true, false)?
            .into_iter()
            .map(|v| v.z)
            .fold(f64::INFINITY, f64::min)
            - d;
        fit(&row, None, |t| {
            (V::new(22. * t, y, z + 200. * t * t), M::IDENTITY)
        })
    }
    #[test]
    fn smallest_insert_unless_explicit_tee_or_invalid_sweep() -> Result<()> {
        let (lie, report) = arc(0.006, "7i", "mat", 0., false)?;
        assert_eq!(lie["variant"], "recessed-tee");
        assert_eq!(lie["recess_m"], 0.005);
        assert_eq!(lie["profile_exclusions"], json!(["mat_overlap"]));
        assert!((value(&report["overlap"])? - 0.001).abs() < 1e-10);
        assert_eq!(report["training_ok"], true);
        assert!(
            (value(&arc(0.004, "Driver", "mat", 0., false)?.0["support_m"])? - 0.040).abs() < 1e-10
        );
        for (d, club, ground, y, fixed) in [
            (0.009, "7i", "mat", 0.34, false),
            (0.017, "7i", "mat", 0., false),
            (0.012, "SW", "mat", 0., false),
            (0.027, "3W", "mat", 0., false),
            (0.027, "7i", "fairway", 0., false),
            (0.006, "7i", "mat", 0., true),
        ] {
            let (l, report) = arc(d, club, ground, y, fixed)?;
            assert_eq!(l["variant"], "original");
            assert_eq!(report["training_ok"], false);
        }
        Ok(())
    }
    #[test]
    fn level_address_retains_width_and_face() -> Result<()> {
        for name in ["3W", "5W"] {
            let base = sole(name, None, false, false)?;
            let leveled = sole(name, None, true, false)?;
            let (s, c) = spec(name)?.loft_deg.to_radians().sin_cos();
            for i in 0..base.len() {
                assert_eq!(base[i].y, leveled[i].y);
                if i < 21 {
                    assert!(base[i].distance(leveled[i]) < 1e-12)
                }
            }
            for p in leveled.iter().step_by(21) {
                assert!((p.x * s + p.z * c).abs() < 1e-12)
            }
            let z = |i: usize| leveled[i * 21 + 10].x * s + leveled[i * 21 + 10].z * c;
            assert!(z(15) > z(6));
        }
        assert_eq!(
            sole("Driver", Some(460.), false, false)?,
            sole("Driver", Some(460.), true, false)?
        );
        Ok(())
    }
    #[test]
    fn detached_insert_and_support() -> Result<()> {
        let (lie, event) = arc(0.006, "7i", "mat", 0., false)?;
        let mut p = super::super::tests::scene();
        p["club"] = json!("7i");
        p["tee"] = json!(0.);
        p["venue"] = json!("photographic-v1");
        p["scene"] = json!({"environment":"range","ground":"mat","ball":"white","lighting":"sun","finish":"satin","seed":361});
        p["lie"] = lie;
        p["interaction"] = event;
        let layer = build_stage(&p)?;
        assert!(!layer.contains("RubberUnderlay"));
        for word in [
            "StancePad0",
            "StancePad2",
            "def Cylinder \"Tee\"",
            "double height = 0.005",
            "int[] faceVertexCounts = [4, 4, 4]",
        ] {
            assert!(layer.contains(word), "{word}")
        }
        p["lie"]["support_m"] = json!(0.007);
        assert!(build_stage(&p).is_err());
        Ok(())
    }
}
