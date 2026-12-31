//! Source-image diagnostics. Matched pixels measure agreement with annotations,
//! with no independent evidence of absolute depth or physical strike accuracy.
use super::*;
use crate::{
    local::geometry::{numbers, prims},
    pilot::tool::{channel, usdcat},
};
use std::{collections::BTreeSet, fmt::Write};

pub fn project(points: &[V], view: &Value, pinhole: bool) -> Result<Vec<P>> {
    let right = vector(&view["right"])?;
    let up = vector(&view["up"])?;
    let scale = number(&view["scale"])?;
    let center = point(&view["center"])?;
    let uv = |v: V| P::new(v.dot(right), -v.dot(up));
    if !pinhole {
        return Ok(points.iter().map(|&p| center + scale * uv(p)).collect());
    }
    let toward = vector(&view["toward"])?;
    let distance = number(&view["distance_m"])?;
    let crop = point(&view["crop_center"])?;
    let side = number(&view["side_px"])?;
    let axes = M::from_cols(right, up, toward);
    if !(2.5..=80.).contains(&distance)
        || side <= 0.
        || scale <= 0.
        || axes.determinant() < 0.
        || !(axes.transpose() * axes).abs_diff_eq(M::IDENTITY, 1e-5)
    {
        return Err("invalid camera axes, field of view or distance".into());
    }
    let offset = (crop - center) / scale;
    let eye = offset.x * right - offset.y * up + distance * toward;
    points
        .iter()
        .map(|&p| {
            let delta = p - eye;
            let depth = -delta.dot(toward);
            if depth <= 0. {
                return Err("point on or behind camera plane".into());
            }
            Ok(crop + uv(delta) * (scale * distance / depth))
        })
        .collect()
}

pub fn errors(uv: &[P], mark: &Value) -> Result<Value> {
    let [grip, tip, groove, hull @ ..] = uv else {
        return Err("missing club markers".into());
    };
    if hull.is_empty() {
        return Err("missing head geometry".into());
    }
    let ray = *tip - *grip;
    let target = P::new(number(&mark["dx"])?, number(&mark["dy"])?);
    if ray.length() < 1e-6 || target.length() < 1e-6 {
        return Err("cannot measure direction from a point".into());
    }
    let angle = ray.perp_dot(target).atan2(ray.dot(target)).to_degrees();
    let hand = P::new(number(&mark["hand_x"])?, number(&mark["hand_y"])?);
    let mut row = json!({"shaft_deg":angle,"absolute_deg":angle.abs(),"grip_px":grip.distance(hand),"head_px":null,"groove_px":null});
    if mark.get("head_x").is_some() {
        let head = P::new(number(&mark["head_x"])?, number(&mark["head_y"])?);
        let bounds = hull
            .iter()
            .copied()
            .fold([hull[0]; 2], |[lo, hi], p| [lo.min(p), hi.max(p)]);
        row["head_px"] = json!(((bounds[0] + bounds[1]) * 0.5).distance(head));
        row["groove_px"] = json!(groove.distance(head));
    }
    Ok(row)
}
pub fn paired_marks(checks: &Value, inputs: &[Value]) -> Result<()> {
    for (id, marks) in checks
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or("missing observations")?
    {
        if id.is_empty() || !id.chars().all(char::is_alphanumeric) {
            return Err("invalid clip id".into());
        }
        let mut used = BTreeSet::new();
        for mark in list(marks)?.iter() {
            if !used.insert(parse::<usize>(&mark["key"])?) {
                return Err(format!("repeated check marks for {id}"));
            }
        }
        if used.is_empty() {
            return Err("missing check marks".into());
        }
        for input in inputs {
            for r in list(&input[id])? {
                if used.contains(&parse::<usize>(&r["key"])?) {
                    return Err(format!("fit and check keys overlap for {id}"));
                }
            }
        }
    }
    Ok(())
}

pub(super) fn transforms(path: &Path) -> Result<Vec<(V, M)>> {
    let src = usdcat(path, None)?;
    let pos = channel::<3>(&src, "translate")?;
    let rot = channel::<4>(&src, "orient")?;
    if pos.is_empty() || pos.len() != rot.len() {
        return Err("missing equipment samples".into());
    }
    pos.into_iter()
        .zip(rot)
        .enumerate()
        .map(|(i, ((time, xyz), (t, [w, x, y, z])))| {
            let [w, x, y, z] = [w, x, y, z].map(|v| v as f32 as f64);
            let q = Q::from_xyzw(x, y, z, w);
            if time != i as f64 || time != t || (q.length() - 1.).abs() > 1e-4 {
                return Err("invalid equipment key".into());
            }
            Ok((V::from_array(xyz), usd_orientation(q)))
        })
        .collect()
}
pub(super) fn usd_orientation(q: Q) -> M {
    // GfRotation takes its angle from the real component and independently
    // normalizes the imaginary part of the float-authored orientation.
    let Some(axis) = V::new(q.x, q.y, q.z).try_normalize() else {
        return M::IDENTITY;
    };
    M::from_axis_angle(axis, 2. * q.w.clamp(-1., 1.).acos())
}
pub(super) fn measure(
    folder: &Path,
    id: &str,
    marks: &[Value],
    weak: &Value,
    pinhole: &Value,
    version: &str,
) -> Result<Vec<Value>> {
    let path = folder.join("animated").join(format!("{id}.usdc"));
    let track = transforms(&path)?;
    let src = usdcat(&path, Some("/Equipment/Head/Grooves"))?;
    let objects = prims(&src)?;
    let grooves = objects
        .iter()
        .find(|v| v.path == "/Equipment/Head/Grooves")
        .ok_or("missing grooves")?;
    let vertices = numbers::<f64>(grooves.get("points")?)?;
    let raw = vertices.as_chunks::<3>().0;
    if raw.is_empty() {
        return Err("empty groove vertices".into());
    }
    let datum = raw.iter().copied().map(V::from_array).sum::<V>() / raw.len() as f64;
    let mut local = vec![V::ZERO, -V::Z, datum];
    local.extend(export::head_vertices(&path)?);
    let mut records = vec![];
    for mark in marks {
        let key = parse::<usize>(&mark["key"])?;
        let &(p, r) = track.get(key).ok_or("check outside animation")?;
        let world: Vec<_> = local.iter().map(|&v| r * v + p).collect();
        for (mode, view) in [("weak", weak), ("pinhole", pinhole)] {
            let perspective = mode == "pinhole";
            let mut row = errors(&project(&world, view, perspective)?, mark)?;
            let details = json!({"version":version,"id":id,"key":key,"confidence":mark["confidence"],"projection":mode,"distance_m":if perspective{view["distance_m"].clone()}else{Value::Null}});
            row.as_object_mut()
                .unwrap()
                .extend(details.as_object().unwrap().clone());
            records.push(row);
        }
    }
    Ok(records)
}
fn summarize(records: &[Value]) -> Result<String> {
    let mut output="Development marks in source pixels | median / p90 / max, with sample count\nShaft uses absolute angles. Grip uses the equipment origin. Head uses the\nprojected mesh bounding box centre. Groove uses the mean groove vertex.\nWeak uses a common camera. Pinhole includes the lens change.\nChanges in these image residuals cannot establish 3D accuracy.\n".to_string();
    let ids: BTreeSet<_> = records.iter().filter_map(|r| r["id"].as_str()).collect();
    for mode in ["weak", "pinhole"] {
        for id in ids.iter().copied().chain(["all"]) {
            writeln!(output, "\n{mode} {id}").unwrap();
            for key in ["absolute_deg", "grip_px", "head_px", "groove_px"] {
                write!(output, "{key:>16}").unwrap();
                for version in ["before", "after"] {
                    let data: Vec<_> = records
                        .iter()
                        .filter(|r| {
                            r["version"] == version
                                && r["projection"] == mode
                                && (id == "all" || r["id"] == id)
                        })
                        .filter_map(|r| r[key].as_f64())
                        .collect();
                    let stats = if data.is_empty() {
                        "n/a".into()
                    } else {
                        [0.5, 0.9, 1.]
                            .into_iter()
                            .map(|q| percentile(data.clone(), q).map(|x| format!("{x:.2}")))
                            .collect::<Result<Vec<_>>>()?
                            .join(" / ")
                    };
                    write!(output, "   {version} ({:2}) {stats}", data.len()).unwrap();
                }
                output.push('\n');
            }
        }
    }
    Ok(output)
}
pub fn run(args: &[String]) -> Result<()> {
    let [before, after, views, out, options @ ..] = args else {
        return Err("video-club-projection BEFORE AFTER VIEWS OUT [--fit FILE]".into());
    };
    let (before, after, out) = (Path::new(before), Path::new(after), Path::new(out));
    let fit = match options {
        [] => after.join("inputs/directions.json"),
        [flag, path] if flag == "--fit" => path.into(),
        _ => return Err("expected --fit FILE".into()),
    };
    let checks = read(&before.join("checks/extra-directions.json"))?;
    paired_marks(
        &checks,
        &[read(&before.join("inputs/directions.json"))?, read(&fit)?],
    )?;
    let weak = read(&before.join("views.json"))?;
    let current = read(Path::new(views))?;
    let mut records = vec![];
    for (id, marks) in checks.as_object().unwrap() {
        let mut prior = weak[id].clone();
        if !prior.is_object() {
            return Err("missing source view".into());
        }
        prior["distance_m"] = json!(48.);
        for (version, folder, view) in [("before", before, &prior), ("after", after, &current[id])]
        {
            records.extend(measure(folder, id, list(marks)?, &weak[id], view, version)?);
        }
    }
    fs::create_dir_all(out).map_err(error)?;
    write_csv(
        &out.join("projection.csv"),
        &records,
        &[
            "version",
            "id",
            "key",
            "confidence",
            "projection",
            "distance_m",
            "shaft_deg",
            "absolute_deg",
            "grip_px",
            "head_px",
            "groove_px",
        ],
    )?;
    let text = summarize(&records)?;
    fs::write(out.join("projection.txt"), &text).map_err(error)?;
    print!("{text}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn depth_and_off_axis_origin() -> Result<()> {
        let view = json!({"right":[1,0,0],"up":[0,1,0],"toward":[0,0,1],"scale":100,"center":[280,310],"crop_center":[320,300],"side_px":600,"distance_m":10});
        let points = [V::new(1., 1., 0.), V::new(1., 1., 5.)];
        assert_eq!(project(&points, &view, false)?, [P::new(380., 210.); 2]);
        assert_eq!(
            project(&points, &view, true)?,
            [P::new(380., 210.), P::new(440., 120.)]
        );
        assert!(project(&[V::Z * 11.], &view, true).is_err());
        Ok(())
    }
    #[test]
    fn head_and_direction_are_separate() -> Result<()> {
        let uv = [[0., 0.], [1., 0.], [5., 4.], [1., 2.], [5., 6.]].map(P::from_array);
        let mut mark = json!({"hand_x":3,"hand_y":4,"dx":0,"dy":-1});
        let line = errors(&uv, &mark)?;
        assert!(line["head_px"].is_null() && line["groove_px"].is_null());
        assert_eq!(line["grip_px"], json!(5.));
        assert_eq!(line["shaft_deg"], json!(-90.));
        mark["head_x"] = json!(3.);
        mark["head_y"] = json!(4.);
        let hit = errors(&uv, &mark)?;
        assert_eq!(hit["head_px"], json!(0.));
        assert_eq!(hit["groove_px"], json!(2.));
        assert!(errors(&[P::ZERO; 5], &mark).is_err());
        Ok(())
    }
    #[test]
    fn fit_cannot_reuse_checks() -> Result<()> {
        let check = json!({"G001":[{"key":7}]});
        let other = json!({"G001":[{"key":2}]});
        paired_marks(&check, &[other.clone(), other.clone()])?;
        assert!(paired_marks(&check, &[other.clone(), check.clone()])
            .unwrap_err()
            .contains("overlap"));
        assert!(
            paired_marks(&json!({"G001":[{"key":7},{"key":7}]}), &[other])
                .unwrap_err()
                .contains("repeated")
        );
        Ok(())
    }
}
