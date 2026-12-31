//! Rigged scan used only for visual placement comparisons. A labeled
//! acquisition must reject the plan before opening any licensed files.
use super::*;
use crate::npz::Reader;
use crate::venue::variants::grip::legacy::{forearm_offsets, wrist_targets, MIRROR};
pub mod export;

pub fn segment(a: V, b: V) -> Result<M> {
    let (original, target) = (a.length(), b.length());
    if original.min(target) < 1e-7 || !a.is_finite() || !b.is_finite() {
        return Err("collapsed bone".into());
    }
    let (u, v) = (a / original, b / target);
    let turn = if u.dot(v) < -0.999999 {
        let mut base = V::ZERO;
        base[(0..3)
            .min_by(|&i, &j| u[i].abs().total_cmp(&u[j].abs()))
            .unwrap()] = 1.;
        let axis = u.cross(base).normalize();
        outer(axis, axis) * 2. - M::IDENTITY
    } else {
        let d = u.cross(v);
        let skew = M::from_cols(d.cross(V::X), d.cross(V::Y), d.cross(V::Z));
        M::IDENTITY + skew + skew * skew * (1. / (1. + u.dot(v)))
    };
    Ok(turn + outer(v, u) * (target / original - 1.))
}
fn outer(a: V, b: V) -> M {
    M::from_cols(a * b.x, a * b.y, a * b.z)
}
fn polar(mut r: M) -> Result<M> {
    for _ in 0..24 {
        let candidate = (r + r.inverse().transpose()) * 0.5;
        if candidate.abs_diff_eq(r, 1e-13) {
            return Ok(candidate);
        }
        r = candidate;
    }
    Err("degenerate torso rotation".into())
}
pub fn normals(points: &[V], triangles: &[[usize; 3]]) -> Result<Vec<V>> {
    let mut result = vec![V::ZERO; points.len()];
    for &f in triangles {
        if f.iter().any(|&j| j >= points.len()) {
            return Err("triangle outside vertex array".into());
        }
        let [a, b, c] = f.map(|k| points[k]);
        let n = (b - a).cross(c - a);
        for i in f {
            result[i] += n;
        }
    }
    for n in &mut result {
        *n /= n.length().max(1e-13);
    }
    Ok(result)
}
pub struct Rig {
    pub triangles: Vec<[usize; 3]>,
    pub uv: Vec<[f64; 2]>,
    pub rest: Vec<V>,
    bones: BTreeMap<String, V>,
    groups: BTreeMap<String, Vec<(usize, f64)>>,
}
impl Rig {
    pub fn load(path: &Path, plan: &Value) -> Result<Self> {
        if plan["review_only"] != true {
            return Err("only visual comparisons may load a licensed rig".into());
        }
        let mut file = Reader::open(path)?;
        let names = file.strings("names")?;
        let joints = file.rows::<3>("joints")?;
        let points = file.rows::<3>("rest")?;
        let weights = file.matrix("weights")?;
        let st = file.rows::<2>("st")?;
        let (shape, faces) = file.int_array("triangles")?;
        if names.is_empty()
            || names.len() != joints.len()
            || weights.len() != points.len()
            || shape != [faces.len() / 3, 3]
            || faces.len() != st.len()
            || faces.iter().any(|&v| v < 0 || v as usize >= points.len())
            || points
                .iter()
                .chain(&joints)
                .flatten()
                .any(|n| !n.is_finite())
            || weights.iter().any(|w| {
                w.len() != names.len()
                    || (w.iter().sum::<f64>() - 1.).abs() > 1.001e-5
                    || w.iter().any(|v| !v.is_finite() || *v < 0.)
            })
        {
            return Err("expected complete scan topology and normalized skin weights".into());
        }
        let mut bones = BTreeMap::new();
        let mut groups = BTreeMap::new();
        for (j, (name, point)) in names.into_iter().zip(joints).enumerate() {
            if bones.insert(name.clone(), V::from_array(point)).is_some() {
                return Err("duplicated scan joint".into());
            }
            let ids = weights
                .iter()
                .enumerate()
                .filter(|(_, w)| w[j] > 0.)
                .map(|(k, w)| (k, w[j]))
                .collect::<Vec<_>>();
            if !ids.is_empty() {
                groups.insert(name, ids);
            }
        }
        let rest = points.into_iter().map(V::from_array).collect();
        let triangles = faces
            .as_chunks::<3>()
            .0
            .iter()
            .map(|f| f.map(|v| v as usize))
            .collect();
        Ok(Self {
            bones,
            groups,
            uv: st,
            triangles,
            rest,
        })
    }
    fn group(&self, name: &str) -> Result<&[(usize, f64)]> {
        self.groups
            .get(name)
            .map(Vec::as_slice)
            .ok_or_else(|| format!("missing scan weights for {name}").into())
    }
    fn put(&self, points: &mut [V], name: &str, pivot: V, target: V, rotate: M) -> Result<()> {
        for &(i, w) in self.group(name)? {
            points[i] += w * (rotate * (self.rest[i] - pivot) + target);
        }
        Ok(())
    }
    pub fn deform(&self, pose: &Value, length: f64) -> Result<Vec<V>> {
        let bone = |name: &str| -> Result<V> {
            self.bones
                .get(name)
                .copied()
                .ok_or_else(|| format!("missing scan bone {name}").into())
        };
        let joint =
            |name: &str| -> Result<V> { Ok(point(&pose["body"]["joints"][name])? * MIRROR) };
        let basis: Vec<[[f64; 3]; 3]> = serde_json::from_value(pose["body"]["axes"].clone())?;
        if basis.len() != 5 {
            return Err("expected pelvis, chest, head and shoe axes".into());
        }
        let mirror = M::from_diagonal(MIRROR);
        let axes = basis
            .into_iter()
            .map(|r| mirror * M::from_cols_array_2d(&r) * mirror)
            .collect::<Vec<_>>();
        let (waist, chest, head) = (axes[0], axes[1], axes[2]);
        let wrists = wrist_targets(pose, length)?.map(|w| w * MIRROR);
        let mut points = vec![V::ZERO; self.rest.len()];
        let shoulder = (bone("L_UpperArm")? + bone("R_UpperArm")?) / 2.;
        let pelvis = bone("Pelvis")?;
        self.put(&mut points, "Pelvis", pelvis, joint("pelvis")?, waist)?;
        for name in ["Spine", "Spine1", "Spine2"] {
            let f = (bone(name)?.z - pelvis.z) / (shoulder.z - pelvis.z);
            let target = joint("pelvis")?.lerp(joint("chest")?, f);
            self.put(
                &mut points,
                name,
                pelvis.lerp(shoulder, f),
                target,
                polar(waist * (1. - f) + chest * f)?,
            )?;
        }
        self.put(&mut points, "Neck", bone("Neck")?, joint("neck")?, chest)?;
        self.put(
            &mut points,
            "Head",
            bone("Head")? + 0.078 * V::Z,
            joint("head")?,
            head,
        )?;
        for (i, (side, prefix)) in [("left", "L_"), ("right", "R_")].into_iter().enumerate() {
            let key = |name: &str| format!("{prefix}{name}");
            let j = |suffix: &str| joint(&format!("{side}{suffix}"));
            self.put(
                &mut points,
                &key("Clavicle"),
                shoulder,
                joint("chest")?,
                chest,
            )?;
            let foot = key("Foot");
            let pivot = bone(&foot)?;
            let sole = self
                .group(&foot)?
                .iter()
                .filter(|&&(_, w)| w > 0.5)
                .map(|&(k, _)| (self.rest[k] - pivot).dot(axes[3 + i].row(2)))
                .reduce(f64::min)
                .ok_or("missing sole vertices")?;
            let ankle = j("Ankle")?.with_z(-0.006 - sole);
            self.put(&mut points, &foot, pivot, ankle, axes[3 + i])?;
            for (start, end, p, q) in [
                ("Thigh", "Calf", j("Hip")?, j("Knee")?),
                ("Calf", "Foot", j("Knee")?, ankle),
                ("UpperArm", "Forearm", j("Shoulder")?, j("Elbow")?),
                ("Forearm", "Hand", j("Elbow")?, wrists[i]),
            ] {
                let base = bone(&key(start))?;
                let rotation = segment(bone(&key(end))? - base, q - p)?;
                self.put(&mut points, &key(start), base, p, rotation)?;
            }
            let hand = bone(&key("Hand"))?;
            let axis = bone(&key("Forearm"))? - hand;
            let group = self.group(&key("Forearm"))?;
            let fractions = group
                .iter()
                .map(|&(k, _)| (self.rest[k] - hand).dot(axis) / axis.length_squared())
                .collect::<Vec<_>>();
            let correction = forearm_offsets(pose, length, i, &fractions)?;
            for (&(k, w), delta) in group.iter().zip(correction) {
                points[k] += w * delta;
            }
        }
        if points.iter().any(|v| !v.is_finite()) {
            return Err("non-finite deformed scan".into());
        }
        Ok(points)
    }
}

pub fn trouser_faces(rest: &[V], triangles: &[[usize; 3]], uv: &[[f64; 2]]) -> Result<Vec<usize>> {
    if uv.len() != triangles.len() * 3
        || triangles.iter().flatten().any(|&i| i >= rest.len())
        || uv.iter().flatten().any(|v| !v.is_finite())
    {
        return Err("invalid clothing atlas".into());
    }
    let mut seams = BTreeMap::<[u64; 2], Vec<usize>>::new();
    for (i, &p) in uv.iter().enumerate() {
        seams
            .entry(p.map(|v| if v == 0. { 0 } else { v.to_bits() }))
            .or_default()
            .push(i / 3);
    }
    let z = triangles
        .iter()
        .map(|f| f.iter().map(|&i| rest[i].z).sum::<f64>() / 3.)
        .collect::<Vec<_>>();
    let mut selected = z.iter().map(|&v| v > 0.43 && v < 0.61).collect::<Vec<_>>();
    let mut todo = selected
        .iter()
        .enumerate()
        .filter(|(_, b)| **b)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    while let Some(i) = todo.pop() {
        for &p in &uv[3 * i..3 * i + 3] {
            if let Some(links) = seams.remove(&p.map(|v| if v == 0. { 0 } else { v.to_bits() })) {
                for k in links {
                    if !selected[k] {
                        selected[k] = true;
                        todo.push(k);
                    }
                }
            }
        }
    }
    let faces = (0..z.len()).filter(|&i| selected[i]).collect::<Vec<_>>();
    if faces.is_empty() || faces.iter().any(|&k| !(0.085..=0.9).contains(&z[k])) {
        return Err("expected separate clothing atlas".into());
    }
    Ok(faces)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotations_preserve_section_and_normals_follow_winding() -> Result<()> {
        let a = V::Z * 0.31;
        for b in [V::Z * 0.32, -V::Z * 0.35, V::new(0.1, -0.19, 0.21)] {
            let r = segment(a, b)?;
            assert!((r * a).abs_diff_eq(b, 1e-12));
            assert!(r.determinant() > 0.);
            for v in [V::X, V::Y] {
                assert!(((r * v).length() - 1.).abs() < 1e-12);
            }
            assert!(r.x_axis.dot(r.y_axis).abs() < 1e-12);
        }
        assert!(segment(a, V::ZERO).is_err());
        let n = normals(&[V::ZERO, V::X, V::X + V::Y, V::Y], &[[0, 1, 2], [2, 3, 0]])?;
        assert_eq!(n, vec![V::Z; 4]);
        Ok(())
    }
    #[test]
    fn atlas_seams_and_license_gate() -> Result<()> {
        let z = [0.5, 0.2, 1.].map(|v| v * V::Z);
        let tris = [[0; 3], [1; 3], [2; 3]];
        let mut uv = [[0., 0.]; 9];
        uv[6..].fill([1., 0.]);
        assert_eq!(trouser_faces(&z, &tris, &uv)?, [0, 1]);
        uv[6] = uv[0];
        assert!(trouser_faces(&z, &tris, &uv).is_err());
        assert!(Rig::load(Path::new("missing"), &json!({"scan":true}))
            .err()
            .unwrap()
            .to_string()
            .contains("visual comparisons"));
        Ok(())
    }
}
