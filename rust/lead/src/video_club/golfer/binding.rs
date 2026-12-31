//! A relocatable, non-destructive overlay on the bare skeleton. Weights
//! are authored on the glove meshes in the original grip-local frame.
use super::{
    skeleton::{matrix, prim, publish, vertices, Hands, Rig},
    *,
};
use crate::local::geometry::{flatten, numbers, prims, Prim};
use glam::DMat4 as Mat;
use std::fmt::Write;

type Influence = ([usize; 4], [f32; 4]);
fn influences(points: &[V], xyz: &[V], parents: &[i32], sigma: f64) -> Result<Vec<Influence>> {
    if points.is_empty()
        || xyz.len() != 25
        || parents.len() != 25
        || parents[0] != -1
        || !sigma.is_finite()
        || sigma <= 0.
        || points.iter().chain(xyz).any(|p| !p.is_finite())
    {
        return Err("invalid hand geometry".into());
    }
    let mut segments = [(0, V::ZERO, 0.); 24];
    for (j, segment) in segments.iter_mut().enumerate() {
        let p = parents[j + 1] as usize;
        if p > j {
            return Err("invalid hand parent".into());
        }
        let v = xyz[j + 1] - xyz[p];
        let d = v.length_squared();
        if d <= 1e-12 {
            return Err("collapsed finger".into());
        }
        *segment = (p, v, d);
    }
    Ok(points
        .iter()
        .map(|&point| {
            let dist = segments.map(|(p, v, d)| {
                let offset = point - xyz[p];
                let t = (offset.dot(v) / d).clamp(0., 1.);
                ((offset - t * v).length_squared(), t)
            });
            let least = dist.iter().map(|d| d.0).fold(f64::INFINITY, f64::min);
            let mut score = [0.; 25];
            for (j, (d, t)) in dist.into_iter().enumerate() {
                let a = (-(d - least) / (2. * sigma * sigma)).exp();
                let x = ((t - 0.55) / 0.45).clamp(0., 1.);
                let blend = x * x * (3. - 2. * x);
                score[j + 1] += a * blend;
                score[segments[j].0] += a * (1. - blend);
            }
            let mut order: [usize; 25] = std::array::from_fn(|i| i);
            order.sort_unstable_by(|&a, &b| score[b].total_cmp(&score[a]).then(a.cmp(&b)));
            let ids: [usize; 4] = std::array::from_fn(|i| order[i]);
            let sum = ids.iter().map(|&i| score[i]).sum::<f64>();
            (ids, ids.map(|j| (score[j] / sum) as f32))
        })
        .collect())
}
fn side(name: &str) -> Result<(&'static str, usize, usize)> {
    match name {
        "Lead" | "GloveTab" => Ok(("Lead", 0, 8)),
        "Trail" | "TrailNail" => Ok(("Trail", 25, 12)),
        _ => Err("unknown glove component".into()),
    }
}
fn compose(study: &Path, hand: &Hands) -> Result<String> {
    let s = flatten(&study.join("Rig.usdc"))?;
    let rig = Rig::read(&s, &prims(&s)?, true)?;
    let equipment = flatten(&study.join("assets/7i_R.usdc"))?;
    let mut out = rig.header();
    out.push_str(
        r#"def SkelRoot "Rig" (references = [@./Rig.usdc@, @./assets/blue_R.usdc@])
{
 over "BodyBones" (active = false) {}
 over "BodyJoints" (active = false) {}
 over "LeadBones" (active = false) {}
 over "LeadJoints" (active = false) {}
 over "TrailBones" (active = false) {}
 over "TrailJoints" (active = false) {}
 over "Equipment"
 {
  over "Grip" (active = false) {}
  over "Shaft" (active = false) {}
  over "Clubhead" (active = false) {}
  over "Landmarks" (active = false) {}
  over "Iron" (prepend references = @./assets/7i_R.usdc@)
  {
   over "Hands" (active = false) {}
  }
 }
 over "Gloves" (prepend references = @./assets/7i_R.usdc@)
 {
  over "Shaft" (active = false) {}
  over "Head" (active = false) {}
  def Scope "Hands"
  {
"#,
    );
    for p in prims(&equipment)? {
        let Some(name) = p.path.strip_prefix("/Equipment/Hands/") else {
            continue;
        };
        let (label, base, wrist) = side(name)?;
        let xyz = hand.frames[base..base + 25]
            .iter()
            .map(|m| m.w_axis.truncate())
            .collect::<Vec<_>>();
        let parents: Vec<_> = hand.parents[base..base + 25]
            .iter()
            .map(|&p| if p < 0 { -1 } else { p - base as i32 })
            .collect();
        let mut ids = vec![wrist];
        for n in &hand.names[base + 1..base + 25] {
            ids.push(
                rig.paths
                    .iter()
                    .position(|p| p.rsplit('/').next() == Some(n.as_str()))
                    .ok_or("unknown joint, rebuild Rig.usdc")?,
            )
        }
        let geom = rig.bind[wrist] * Mat::from_translation(-xyz[0]);
        if ids.iter().zip(&xyz).any(|(&i, &v)| {
            !geom
                .transform_point3(v)
                .abs_diff_eq(rig.bind[i].w_axis.truncate(), 1e-7)
        }) {
            return Err("finger definitions changed, rebuild Rig.usdc".into());
        }
        let mut indices = vec![];
        let mut weights = vec![];
        let mut hits = [false; 25];
        for (joints, mix) in influences(&vertices(&p)?, &xyz, &parents, 0.004)? {
            for (j, w) in joints.into_iter().zip(mix) {
                hits[j] |= w > 1e-4;
                indices.push(ids[j]);
                weights.push(w);
            }
        }
        if name == label && hits.contains(&false) {
            return Err("missing joint influences".into());
        }
        let transform = matrix(geom);
        writeln!(
            out,
            r#"over "{name}" (prepend apiSchemas = ["SkelBindingAPI"])
{{
 rel skel:skeleton = </Rig/Skeleton>
 matrix4d primvars:skel:geomBindTransform = {transform}
 int[] primvars:skel:jointIndices = {indices:?} (
  elementSize = 4
  interpolation = "vertex"
 )
 float[] primvars:skel:jointWeights = {weights:?} (
  elementSize = 4
  interpolation = "vertex"
 )
}}"#
        )
        .unwrap();
    }
    out.push_str("  }\n }\n}\n");
    Ok(out)
}
struct Skin {
    points: Vec<V>,
    bind: Mat,
    ids: Vec<usize>,
    weights: Vec<f32>,
    stride: usize,
}
impl Skin {
    fn read(p: &Prim, n: usize) -> Result<Self> {
        let expected = if n == 21 {
            "</Golfer/Skeleton>"
        } else {
            "</Rig/Skeleton>"
        };
        if p.get("skel:skeleton")? != expected {
            return Err(format!("missing skin binding at {}", p.path));
        }
        let points = vertices(p)?;
        let bind = Mat::from_cols_array(&crate::local::geometry::vector(
            p.get("primvars:skel:geomBindTransform")?,
        )?);
        let ids = numbers::<usize>(p.get("primvars:skel:jointIndices")?)?;
        let weights = numbers::<f32>(p.get("primvars:skel:jointWeights")?)?;
        let stride = ids.len() / points.len();
        if !matches!(stride, 1 | 2 | 4)
            || ids.len() != stride * points.len()
            || ids.len() != weights.len()
            || ids.iter().any(|&i| i >= n)
            || weights.iter().any(|&w| !w.is_finite() || w < 0.)
            || weights
                .chunks(stride)
                .any(|w| (w.iter().sum::<f32>() - 1.).abs() > 1e-5)
        {
            return Err("invalid skin influences".into());
        }
        Ok(Self {
            points,
            bind,
            ids,
            weights,
            stride,
        })
    }
    fn point(&self, i: usize, bones: &[Mat]) -> V {
        let p = self.bind.transform_point3(self.points[i]);
        let start = i * self.stride;
        (start..start + self.stride)
            .map(|j| bones[self.ids[j]].transform_point3(p) * f64::from(self.weights[j]))
            .sum()
    }
}
fn bones(rig: &Rig, t: usize, joint: Option<usize>) -> Vec<Mat> {
    rig.world(t, joint)
        .into_iter()
        .zip(&rig.bind)
        .map(|(m, b)| m * b.inverse())
        .collect()
}
fn validate(study: &Path, path: &Path, hand: &Hands) -> Result<Value> {
    let text = flatten(path)?;
    let source = flatten(&study.join("animated/Iron.usdc"))?;
    let nodes = prims(&text)?;
    let orig = prims(&source)?;
    let rig = Rig::read(&text, &nodes, true)?;
    let base = Rig::read(&source, &orig, false)?;
    if rig.keys.len() != base.keys.len()
        || nodes
            .iter()
            .any(|p| matches!(p.kind, "Points" | "BasisCurves"))
    {
        return Err("invalid fitted rig or clock".into());
    }
    let mut meshes = vec![];
    let mut samples = 0;
    let mut body = 0;
    let mut hands = 0;
    for p in &nodes {
        if p.kind != "Mesh" || p.path.starts_with("/Rig/Equipment/") {
            continue;
        }
        let name = p.path.rsplit('/').next().unwrap();
        let dst = Skin::read(p, 69)?;
        let is_hand = p.path.starts_with("/Rig/Gloves/");
        let root = if is_hand {
            "/Equipment/Hands"
        } else {
            "/Golfer"
        };
        let original = prim(&orig, &format!("{root}/{name}"))?;
        if vertices(original)? != dst.points {
            return Err(format!("changed mesh {name}"));
        }
        let src = if is_hand {
            hands += 1;
            None
        } else {
            body += 1;
            Some(Skin::read(original, 21)?)
        };
        let count = dst.points.len().min(160);
        let sample = (0..count)
            .map(|i| i * (dst.points.len() - 1) / (count - 1).max(1))
            .collect::<Vec<_>>();
        samples += count;
        meshes.push((name, dst, src, sample));
    }
    if body == 0
        || !["Lead", "Trail"]
            .iter()
            .all(|k| meshes.iter().any(|(name, ..)| name == k))
    {
        return Err("incomplete fitted scene".into());
    }
    let (mut body_gap, mut hand_gap) = (0_f64, 0_f64);
    for t in 0..rig.keys.len() {
        let posed = bones(&rig, t, None);
        let expected = bones(&base, t, None);
        for (_, mesh, src, ids) in &meshes {
            for &i in ids {
                let actual = mesh.point(i, &posed);
                if let Some(reference) = src {
                    body_gap = body_gap.max(actual.distance(reference.point(i, &expected)));
                } else {
                    hand_gap = hand_gap
                        .max(actual.distance(base.club[t].transform_point3(mesh.points[i])));
                }
            }
        }
    }
    if body_gap >= 2e-6 || hand_gap >= 4e-6 {
        return Err(format!(
            "skin does not reproduce source: body {body_gap}, hands {hand_gap}"
        ));
    }
    let before = bones(&rig, 0, None);
    let mut movement = json!({});
    for (edited, index) in [("Lead", 6), ("Trail", 31)] {
        let joint = rig
            .paths
            .iter()
            .position(|p| p.rsplit('/').next() == Some(&hand.names[index]))
            .ok_or("missing editable knuckle")?;
        let after = bones(&rig, 0, Some(joint));
        for (name, mesh, src, _) in &meshes {
            if src.is_some() {
                continue;
            }
            let shift = (0..mesh.points.len())
                .map(|i| mesh.point(i, &before).distance(mesh.point(i, &after)))
                .fold(0., f64::max);
            if edited == *name {
                if shift <= 0.001 {
                    return Err("unresponsive knuckle".into());
                }
                movement[edited] = json!(shift);
            } else if edited != side(name)?.0 && shift >= 1e-7 {
                return Err("cross-hand influence".into());
            }
        }
    }
    Ok(
        json!({"keys":rig.keys.len(),"body_meshes":body,"hand_meshes":hands,"sampled_vertices_per_key":samples,"max_body_gap_m":body_gap,"max_hand_gap_m":hand_gap,"test_knuckle_max_motion_m":movement}),
    )
}
pub fn export(study: &Path) -> Result<Value> {
    let hands = Hands::parse(&read(&study.join("hand_frame.json"))?)?;
    publish(study, "Fitted.usdc", &compose(study, &hands)?, |path| {
        validate(study, path, &hands)
    })
}
pub fn run(args: &[String]) -> Result<()> {
    let [study] = args else {
        return Err("swing-bind STUDY".into());
    };
    println!("{:#}", export(Path::new(study))?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_club::golfer::skeleton;
    fn hands() -> Value {
        let mut names = vec![];
        let mut parents = vec![];
        let mut roles = vec![];
        let mut pts = vec![];
        for (side, sign) in [("Left", 1.), ("Right", -1.)] {
            let root = names.len() as i32;
            let wrist = V::new(sign * 0.794, 0.52, 0.);
            names.push(format!("{side}Wrist"));
            parents.push(-1);
            roles.push("wrist");
            pts.push(wrist.to_array());
            for j in 0..5 {
                let n = if j == 0 { 4 } else { 5 };
                for k in 0..n {
                    parents.push(if k == 0 { root } else { names.len() as i32 - 1 });
                    names.push(format!("{side}Finger{j}_{k}"));
                    roles.push(if k + 1 == n { "tip" } else { "base" });
                    pts.push(
                        (wrist
                            + V::new(
                                sign * (k + 1) as f64 * 0.01,
                                if j > 0 { (k * k) as f64 * 0.002 } else { 0. },
                                0.01 * j as f64,
                            ))
                        .to_array(),
                    )
                }
            }
        }
        json!({"names":names,"xyz_m":pts,"parents":parents,"role":roles})
    }
    #[test]
    fn finger_frames_and_parent_validation() -> Result<()> {
        let data = hands();
        let h = Hands::parse(&data)?;
        for (i, &p) in h.parents.iter().enumerate() {
            let m = h.frames[i];
            assert!((m.determinant() - 1.).abs() < 1e-12);
            if !matches!(p, -1 | 0 | 25) {
                let prev = h.frames[p as usize];
                assert!(prev
                    .x_axis
                    .truncate()
                    .abs_diff_eq((m.w_axis - prev.w_axis).truncate().normalize(), 1e-12));
                if data["role"][i] == "tip" {
                    assert_eq!(M::from_mat4(m), M::from_mat4(prev))
                }
            }
        }
        for (k, i, value) in [
            ("parents", 26, json!(0)),
            ("parents", 4, json!(4)),
            ("xyz_m", 2, data["xyz_m"][1].clone()),
            ("names", 4, json!("Hips")),
            ("names", 10, json!("a/b")),
        ] {
            let mut bad = data.clone();
            bad[k][i] = value;
            assert!(Hands::parse(&bad).is_err())
        }
        Ok(())
    }
    #[test]
    fn joint_influence_blends_are_translation_invariant() -> Result<()> {
        let data = hands();
        let h = Hands::parse(&data)?;
        let mut parents = h.parents[..25].to_vec();
        let xyz: Vec<V> = h.frames[..25].iter().map(|p| p.w_axis.truncate()).collect();
        let mut points = xyz.clone();
        points.extend([xyz[3].lerp(xyz[4], 0.5), xyz[3].lerp(xyz[4], 0.49)]);
        let w = influences(&points, &xyz, &parents, 0.004)?;
        assert_eq!(w.len(), 27);
        for j in 0..25 {
            assert!(w
                .iter()
                .any(|(a, b)| a.iter().zip(b).any(|(&i, &b)| i == j && b > 0.001)))
        }
        assert!(w.iter().any(|v| v.1[1] > 0.05));
        assert_eq!(w[25].0[0], w[26].0[0]);
        assert!(w[25]
            .1
            .iter()
            .zip(w[26].1)
            .all(|(a, b)| (a - b).abs() < 0.015));
        let shifted = |p: &[V]| {
            p.iter()
                .map(|&v| v + V::new(2., 3., 4.))
                .collect::<Vec<_>>()
        };
        for ((a, b), (c, d)) in w.iter().zip(influences(
            &shifted(&points),
            &shifted(&xyz),
            &parents,
            0.004,
        )?) {
            assert!(b.iter().all(|v| *v >= 0.) && (b.iter().sum::<f32>() - 1.).abs() < 1e-6);
            assert_eq!(a[0], c[0]);
            assert!(b.iter().zip(d).all(|(x, y)| (x - y).abs() < 1e-7));
        }
        for bad in [&[V::NAN; 25][..], &xyz[..24], &[V::ZERO; 25]] {
            assert!(influences(&points, bad, &parents, 0.004).is_err())
        }
        parents[1] = 2;
        assert!(influences(&points, &xyz, &parents, 0.004).is_err());
        Ok(())
    }
    #[cfg(target_os = "macos")]
    fn fixture(dir: &Path) -> Result<()> {
        let character = dir.join("assets/blue_R.usdc");
        let gear = dir.join("assets/7i_R.usdc");
        assets::make_character(&character, "blue", false)?;
        let data = hands();
        fs::write(dir.join("hand_frame.json"), data.to_string()).map_err(error)?;
        let h = Hands::parse(&data)?;
        let mut layer = assets::layer("Equipment", "Xform", &[]);
        layer.push_str(r#"def Scope "Shaft"
{
 def Mesh "Butt" {
 point3f[] points = [(0,0,0.1)]
 }
 def Mesh "Grip" {
 point3f[] points = [(0,0,-0.15)]
 }
 def Mesh "Hosel" {
 point3f[] points = [(0,0,-0.8)]
 }
}
def Scope "Head" {
 def Mesh "Grooves" {
 point3f[] points = [(0,0,-0.8),(0.01,0,-0.8),(0.01,0.01,-0.8),(0,0.01,-0.8),(0,0,-0.82),(0.01,0,-0.82),(0.01,0.01,-0.82),(0,0.01,-0.82)]
 }
}
def Scope "Hands"
{
"#);
        for (name, r) in [
            ("Lead", 0..25),
            ("Trail", 25..50),
            ("GloveTab", 4..7),
            ("TrailNail", 27..30),
        ] {
            let pts = h.frames[r]
                .iter()
                .map(|f| export::vec3(f.w_axis.truncate()))
                .collect::<Vec<_>>()
                .join(", ");
            writeln!(
                layer,
                "def Mesh \"{name}\" {{\n point3f[] points = [{pts}]\n}}"
            )
            .unwrap();
        }
        layer.push_str("}\n}\n");
        export::save(&gear, &layer)?;
        let centers = [V::ZERO, V::Y * 0.1, V::Y * 0.2];
        let axes = [
            M::IDENTITY,
            M::from_rotation_y(0.8),
            M::from_rotation_y(1.6),
        ];
        export::write(
            &dir.join("animated/Iron.usdc"),
            &character,
            &gear,
            24.,
            &centers.map(|p| [p; 21]),
            &axes.map(|r| [r; 21]),
            &centers,
            &axes,
        )
    }
    #[test]
    #[cfg(target_os = "macos")]
    fn rotating_hands_relocatable_overlay_and_rejected_edits() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(error)?;
        let dir = tmp.path();
        fixture(dir)?;
        let a = skeleton::export(dir)?;
        assert_eq!(a["keys"], 3);
        assert_eq!(a["joints"], 69);
        assert_eq!(a["max_club_error"], 0.);
        assert_eq!(a["max_body_error"], 0.);
        assert!(number(&a["max_hand_gap_m"])? < 1e-6);
        let text = flatten(&dir.join("Rig.usdc"))?;
        let nodes = prims(&text)?;
        assert!(!text.contains('@'));
        let lengths = numbers::<f64>(prim(&nodes, "/Rig/Skeleton")?.get("rig:boneLengthsM")?)?;
        let rig = Rig::read(&text, &nodes, true)?;
        for (i, m) in rig.bind.iter().enumerate().skip(1) {
            let path = rig.paths[i].rsplit_once('/').unwrap().0;
            let j = rig.paths.iter().position(|p| p == path).unwrap();
            assert!((m.w_axis.distance(rig.bind[j].w_axis) - lengths[i]).abs() < 1e-10)
        }
        for (name, n) in [("Body", 21), ("Lead", 24), ("Trail", 24)] {
            let p = prim(&nodes, &format!("/Rig/{name}Joints"))?;
            assert_eq!(numbers::<f64>(p.get("points")?)?.len(), 3 * n);
            let keys: Vec<_> = p.samples["points.timeSamples"]
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            assert_eq!(keys.len(), 3);
            assert_ne!(
                keys[0].split_once(':').unwrap().1,
                keys[2].split_once(':').unwrap().1
            )
        }
        let b = export(dir)?;
        assert_eq!(b["hand_meshes"], 4);
        assert!(number(&b["max_body_gap_m"])? < 1e-6 && number(&b["max_hand_gap_m"])? < 1e-6);
        let handfile = dir.join("hand_frame.json");
        for (idx, amount) in [(25, 0.008), (6, 0.001)] {
            let mut bad = hands();
            bad["xyz_m"][idx][0] = json!(number(&bad["xyz_m"][idx][0])? + amount);
            fs::write(&handfile, bad.to_string()).map_err(error)?;
            let name = if idx == 25 { "Rig.usdc" } else { "Fitted.usdc" };
            let saved = fs::read(dir.join(name)).map_err(error)?;
            if idx == 25 {
                assert!(skeleton::export(dir)
                    .unwrap_err()
                    .contains("wrist attachment"))
            } else {
                assert!(export(dir).unwrap_err().contains("rebuild"))
            }
            assert_eq!(saved, fs::read(dir.join(name)).map_err(error)?)
        }
        let moved = dir.join("relocated");
        fs::create_dir(&moved).map_err(error)?;
        for path in ["Rig.usdc", "Fitted.usdc", "assets"] {
            fs::rename(dir.join(path), moved.join(path)).map_err(error)?
        }
        let combined = flatten(&moved.join("Fitted.usdc"))?;
        let fitted = prims(&combined)?;
        prim(&fitted, "/Rig/Equipment/Iron/Shaft/Butt")?;
        assert_eq!(
            prim(&fitted, "/Rig/Gloves/Hands/GloveTab")?.get("skel:skeleton")?,
            "</Rig/Skeleton>"
        );
        assert_eq!(rig.keys, Rig::read(&combined, &fitted, true)?.keys);
        Ok(())
    }

    #[test]
    #[ignore = "private seven-iron study and native OpenUSD"]
    #[cfg(unix)]
    fn archived_skeleton_and_overlay() -> Result<()> {
        use std::os::unix::fs::symlink;
        let study = rig::pose::archive()?
            .0
            .with_file_name("swing-axis-20261218")
            .join("Study");
        let tmp = tempfile::tempdir().map_err(error)?;
        let dir = tmp.path();
        for file in ["animated", "hand_frame.json", "assets"] {
            symlink(study.join(file), dir.join(file)).map_err(error)?
        }
        let a = skeleton::export(dir)?;
        let b = export(dir)?;
        eprintln!("rig {a} overlay {b}");
        let expected = read(&study.join("binding-check.json"))?;
        for key in [
            "keys",
            "body_meshes",
            "hand_meshes",
            "sampled_vertices_per_key",
        ] {
            assert_eq!(b[key], expected[key])
        }
        for s in ["Lead", "Trail"] {
            let key = "test_knuckle_max_motion_m";
            assert!((number(&b[key][s])? - number(&expected[key][s])?).abs() < 1e-6);
        }
        let orig = flatten(&study.join("Rig.usdc"))?;
        let ours = flatten(&dir.join("Rig.usdc"))?;
        let p = Rig::read(&orig, &prims(&orig)?, true)?;
        let q = Rig::read(&ours, &prims(&ours)?, true)?;
        assert_eq!(p.paths, q.paths);
        for k in 0..p.keys.len() {
            for (x, y) in p.world(k, None).iter().zip(q.world(k, None)) {
                assert!(x.abs_diff_eq(y, 2e-6))
            }
        }
        Ok(())
    }
}
