//! Morph the reviewed OBJ at its anatomical guides, independent of source pose.
use super::*;

#[derive(Default)]
pub(super) struct Obj {
    pub points: Vec<V>,
    pub faces: Vec<Vec<usize>>,
    pub uv: Vec<Vec<[f64; 2]>>,
    pub guides: BTreeMap<String, Vec<usize>>,
}
fn parse<const N: usize>(values: &[&str]) -> Result<[f64; N]> {
    let mut out = [0.; N];
    for (v, s) in out
        .iter_mut()
        .zip(values.get(..N).ok_or("truncated vertex")?)
    {
        *v = s.parse::<f64>().map_err(error)?;
        if !v.is_finite() {
            return Err("invalid vertex".into());
        }
    }
    Ok(out)
}
pub(super) fn obj(src: &str, base: bool) -> Result<Obj> {
    let mut obj = Obj::default();
    let mut coords = vec![];
    let mut group = "body";
    for line in src.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        let Some((&kind, items)) = fields.split_first() else {
            continue;
        };
        match kind {
            "g" => group = items.first().ok_or("missing model group")?,
            "v" => obj.points.push(V::from_array(parse(items)?)),
            "vt" => coords.push(parse::<2>(items)?),
            "f" => {
                if items.len() < 3 {
                    return Err("invalid polygon".into());
                }
                let mut face = vec![];
                let mut uv = vec![];
                for &item in items {
                    let mut parts = item.split('/');
                    let mut component = |limit| {
                        parts
                            .next()
                            .and_then(|s| s.parse::<usize>().ok())
                            .filter(|&i| i > 0 && i <= limit)
                            .map(|i| i - 1)
                            .ok_or("invalid OBJ index")
                    };
                    face.push(component(obj.points.len())?);
                    uv.push(coords[component(coords.len())?]);
                }
                if let Some(joint) = group.strip_prefix("joint-") {
                    obj.guides
                        .entry(joint.to_owned())
                        .or_default()
                        .extend_from_slice(&face);
                }
                if group == "body" || !base {
                    obj.faces.push(face);
                    obj.uv.push(uv);
                }
            }
            _ => (),
        }
    }
    Ok(obj)
}
/// Map both endpoints exactly. The radius factor only scales the component
/// normal to the bone, including in the antiparallel case.
pub(super) fn straighten(a: V, b: V, start: V, end: V, radius: f64) -> Result<impl Fn(V) -> V> {
    let v = b - a;
    let d = end - start;
    if v.length() < 1e-8 || d.length() < 1e-8 {
        return Err("a rig bone needs distinct endpoints".into());
    }
    let source = v.normalize();
    let dest = d.normalize();
    let mut axis = source.cross(dest);
    if axis.length() < 1e-9 {
        let i = (0..3)
            .min_by(|&i, &j| source[i].abs().total_cmp(&source[j].abs()))
            .unwrap();
        axis = source.cross([V::X, V::Y, V::Z][i]);
    }
    let rot = Q::from_axis_angle(axis.normalize(), source.dot(dest).clamp(-1., 1.).acos());
    Ok(move |point: V| {
        let u = (point - a).dot(v) / v.length_squared();
        start + u * d + radius * (rot * (point - a - u * v))
    })
}
fn scores(weights: &Value, stem: &str, side: &str, n: usize) -> Result<Vec<f64>> {
    let mut out = vec![0.; n];
    for i in 1..=2 {
        let key = format!("{stem}0{i}.{side}");
        for pair in weights[&key]
            .as_array()
            .ok_or_else(|| format!("missing weights {key}"))?
        {
            *out.get_mut(index(&pair[0])?)
                .ok_or("invalid weight index")? += number(&pair[1])?;
        }
    }
    Ok(out)
}
fn lines(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(error)
}
pub(super) fn fit(data: &Path, look: &str) -> Result<Parts> {
    let mut result = Parts::new();
    let female = look == "pine";
    let Obj {
        mut points,
        faces,
        uv,
        guides,
    } = obj(&lines(&data.join("3dobjs/base.obj"))?, true)?;
    let transforms = match look {
        "pine" => [
            ("caucasian-female-young", 0.85),
            ("asian-female-young", 0.15),
            ("universal-female-young-maxmuscle-averageweight", 0.18),
        ],
        "blue" => [
            ("asian-male-young", 0.85),
            ("caucasian-male-young", 0.15),
            ("universal-male-young-maxmuscle-averageweight", 0.35),
        ],
        "coral" => [
            ("african-male-young", 0.55),
            ("caucasian-male-young", 0.45),
            ("universal-male-young-maxmuscle-averageweight", 0.35),
        ],
        _ => return Err("unknown golfer".into()),
    };
    for (name, weight) in transforms {
        for line in lines(&data.join(format!("targets/macrodetails/{name}.target")))?.lines() {
            let words: Vec<_> = line.split_whitespace().collect();
            let Some((&key, rest)) = words.split_first() else {
                continue;
            };
            if key.starts_with('#') {
                continue;
            }
            let k = key.parse::<usize>().map_err(error)?;
            *points.get_mut(k).ok_or("invalid target index")? +=
                weight * V::from_array(parse(rest)?);
        }
    }
    let joint = |key: &str| -> Result<V> {
        let ids = guides
            .get(key)
            .ok_or_else(|| format!("missing guide {key}"))?;
        Ok(ids.iter().map(|&i| points[i]).sum::<V>() / ids.len() as f64)
    };
    let weights = read(&data.join("rigs/default_weights.mhw"))?;
    let eyes = (joint("l-eye")? + joint("r-eye")?) / 2.;
    let forehead =
        |p: V| (p - eyes) * if female { 0.099 } else { 0.104 } + V::new(0., 1.676, 0.066);
    let mut skin = Part::default();
    let mut keep = vec![];
    for &v in &points {
        let mut p = forehead(v);
        keep.push(p.y > 1.496 && p.x.abs() < 0.116);
        let lower = ((1.578 - p.y) / 0.064).clamp(0., 1.);
        let taper = 1. - lower * (1. - 0.05 / p.x.hypot(p.z).max(1e-6)).max(0.);
        p.x *= taper;
        p.z *= taper;
        skin.points.push(p);
        skin.bind.push(if p.y < 1.547 {
            (2, 3, ((p.y - 1.497) / 0.05).clamp(0., 1.))
        } else {
            (3, 4, ((p.y - 1.541) / 0.067).clamp(0., 1.))
        });
    }
    for (a, (s, label)) in [(1., "L"), (-1., "R")].into_iter().enumerate() {
        for arm in [true, false] {
            if !arm && look == "coral" {
                continue;
            }
            let (bone, names, targets, k) = if arm {
                (
                    "arm",
                    ["shoulder", "elbow", "hand"],
                    [0.195, 0.521, 0.794].map(|d| V::new(s * d, 1.46, 0.)),
                    6 + 4 * a,
                )
            } else {
                (
                    "leg",
                    ["upper-leg", "knee", "ankle"],
                    [0.94, 0.50, 0.07].map(|y| V::new(s * 0.098, y, 0.)),
                    13 + 4 * a,
                )
            };
            let score = |prefix: &str| {
                scores(
                    &weights["weights"],
                    &format!("{prefix}{bone}"),
                    label,
                    points.len(),
                )
            };
            let prox = score("upper")?;
            let distal = score("lower")?;
            let [p0, p1, p2] = names.map(|key| joint(&format!("{}-{key}", label.to_lowercase())));
            let middle = p1?;
            let radius = if female { 0.102 } else { 0.106 };
            let up = straighten(p0?, middle, targets[0], targets[1], radius)?;
            let lo = straighten(middle, p2?, targets[1], targets[2], radius)?;
            for (i, &v) in points.iter().enumerate() {
                let total = prox[i] + distal[i];
                if total <= 0.2 {
                    continue;
                }
                let mix = (distal[i] / total).clamp(0., 1.);
                let p = up(v) * (1. - mix) + lo(v) * mix;
                let use_point = if arm {
                    s * p.x > 0.288 && s * p.x < 0.791
                } else {
                    p.y > 0.065 && p.y < if female { 0.748 } else { 0.654 }
                };
                if use_point {
                    skin.points[i] = p;
                    skin.bind[i] = (k, k + 1, mix);
                    keep[i] = true;
                }
            }
        }
    }
    for (face, coords) in faces.into_iter().zip(uv) {
        if face.iter().all(|&i| keep[i]) {
            skin.faces.push(face);
            skin.uv.extend(coords);
        }
    }
    result.insert("Skin", skin);
    let eye = data.join("eyes/high-poly");
    let mesh = obj(&lines(&eye.join("high-poly.obj"))?, false)?;
    let links = lines(&eye.join("high-poly.mhclo"))?;
    let mut iris = Part {
        faces: mesh.faces,
        uv: mesh.uv.into_iter().flatten().collect(),
        ..Default::default()
    };
    for line in links
        .split_once("verts 0\n")
        .ok_or("missing iris mapping")?
        .1
        .lines()
    {
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.is_empty() || fields[0].starts_with('#') {
            continue;
        }
        let mut p = V::ZERO;
        let values = parse::<9>(&fields)?;
        for j in 0..3 {
            p += *points
                .get(values[j] as usize)
                .ok_or("invalid eye mapping")?
                * values[j + 3];
        }
        iris.points
            .push(forehead(p + V::new(values[6], values[7], values[8])));
        iris.bind.push((4, 4, 0.));
    }
    if iris.points.len() != mesh.points.len() {
        return Err("iris topology mismatch".into());
    }
    result.insert("Iris", iris);
    Ok(result)
}
