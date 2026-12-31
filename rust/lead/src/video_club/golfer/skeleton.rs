//! Append a closed hand pose to the 21 authored body channels. Matrices
//! here use column vectors. OpenUSD stores their transpose as row vectors.
use super::*;
use crate::local::geometry::{flatten, numbers, prims, Prim};
use glam::DMat4 as Mat;
use std::{collections::BTreeSet, fmt::Write};

pub(super) struct Hands {
    pub names: Vec<String>,
    pub parents: Vec<i32>,
    pub frames: Vec<Mat>,
}
impl Hands {
    pub fn parse(data: &Value) -> Result<Self> {
        let names: Vec<String> = parse(&data["names"])?;
        let parents: Vec<i32> = parse(&data["parents"])?;
        let roles: Vec<String> = parse(&data["role"])?;
        let xyz = list(&data["xyz_m"])?
            .iter()
            .map(vector)
            .collect::<Result<Vec<_>>>()?;
        if [names.len(), parents.len(), roles.len(), xyz.len()]
            .iter()
            .any(|&n| n != 50)
            || names.iter().collect::<BTreeSet<_>>().len() != 50
            || names.iter().any(|s| {
                s.is_empty()
                    || NAMES.contains(&s.as_str())
                    || s.bytes().enumerate().any(|(i, c)| {
                        c != b'_' && !c.is_ascii_alphabetic() && (i == 0 || !c.is_ascii_digit())
                    })
            })
            || xyz.iter().any(|p| !p.is_finite())
        {
            return Err("invalid hand positions or joint names".into());
        }
        let mut children = vec![vec![]; 50];
        for (i, &p) in parents.iter().enumerate() {
            let root = i / 25 * 25;
            if i == root && p == -1 && roles[i] == "wrist" {
                continue;
            }
            if p < root as i32 || p >= i as i32 || roles[i] == "wrist" {
                return Err("expected topologically ordered hand parents".into());
            }
            children[p as usize].push(i);
        }
        let mut frames: Vec<_> = xyz.iter().copied().map(Mat::from_translation).collect();
        for root in [0, 25] {
            let mut lengths = vec![];
            for &base in &children[root] {
                let mut chain = vec![base];
                loop {
                    match children[*chain.last().unwrap()].as_slice() {
                        [] => break,
                        [i] => chain.push(*i),
                        _ => return Err("branched finger".into()),
                    }
                }
                if chain.len() < 3
                    || roles[*chain.last().unwrap()] != "tip"
                    || xyz[root].distance(xyz[base]) <= 1e-6
                {
                    return Err("incomplete finger".into());
                }
                lengths.push(chain.len());
                let axes = chain
                    .windows(2)
                    .map(|w| {
                        let v = xyz[w[1]] - xyz[w[0]];
                        if v.length() <= 1e-6 {
                            Err("zero length bone".to_string())
                        } else {
                            Ok(v.normalize())
                        }
                    })
                    .collect::<Result<Vec<_>>>()?;
                let mut z = axes
                    .windows(2)
                    .map(|w| w[0].cross(w[1]))
                    .reduce(|a, b| {
                        if a.length_squared() >= b.length_squared() {
                            a
                        } else {
                            b
                        }
                    })
                    .unwrap();
                for (&i, x) in chain.iter().zip(axes) {
                    let mut y = z.cross(x);
                    if y.length() < 1e-6 {
                        let j = (0..3)
                            .min_by(|&a, &b| x[a].abs().total_cmp(&x[b].abs()))
                            .unwrap();
                        y = V::AXES[j].cross(x);
                    }
                    y = y.normalize();
                    z = x.cross(y);
                    frames[i] =
                        Mat::from_cols(x.extend(0.), y.extend(0.), z.extend(0.), xyz[i].extend(1.));
                }
                let n = chain.len();
                frames[chain[n - 1]] = frames[chain[n - 2]];
                frames[chain[n - 1]].w_axis = xyz[chain[n - 1]].extend(1.);
            }
            lengths.sort_unstable();
            if lengths != [4, 5, 5, 5, 5] {
                return Err("expected a thumb and four fingers".into());
            }
        }
        Ok(Self {
            names,
            parents,
            frames,
        })
    }
    fn extend(&self, rig: &mut Rig) -> [usize; 50] {
        let mut ids = [0; 50];
        for (i, &p) in self.parents.iter().enumerate() {
            if p < 0 {
                ids[i] = if i == 0 { 8 } else { 12 };
                continue;
            }
            let parent = ids[p as usize];
            let local = self.frames[p as usize].inverse() * self.frames[i];
            ids[i] = rig.paths.len();
            rig.paths
                .push(format!("{}/{}", rig.paths[parent], self.names[i]));
            rig.parents.push(parent);
            rig.rest.push(local);
            rig.bind.push(rig.bind[parent] * local);
            for key in &mut rig.keys {
                key.push(local)
            }
        }
        ids
    }
}
fn matrices(data: &str, n: usize) -> Result<Vec<Mat>> {
    let v = numbers::<f64>(data)?;
    if v.len() != 16 * n {
        return Err("wrong number of rig matrices".into());
    }
    let mut out = vec![];
    for row in v.as_chunks::<16>().0 {
        let m = Mat::from_cols_array(row);
        let rot = M::from_mat4(m);
        if !m.is_finite()
            || !m.row(3).abs_diff_eq(glam::DVec4::W, 1e-10)
            || (rot.determinant() - 1.).abs() > 1e-6
            || !(rot.transpose() * rot).abs_diff_eq(M::IDENTITY, 1e-6)
        {
            return Err("nonrigid skeleton transform".into());
        }
        out.push(m);
    }
    Ok(out)
}
pub(super) fn matrix(m: Mat) -> String {
    format!(
        "({})",
        m.to_cols_array_2d()
            .map(|[a, b, c, d]| format!("({a}, {b}, {c}, {d})"))
            .join(", ")
    )
}
fn samples<'a>(p: &Prim<'a>, name: &str, n: usize) -> Result<Vec<&'a str>> {
    let s = p
        .samples
        .get(format!("{name}.timeSamples").as_str())
        .ok_or_else(|| format!("missing {name} samples"))?;
    let mut result = vec![];
    for l in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (tick, val) = l.split_once(':').ok_or("invalid time sample")?;
        if tick.parse::<usize>().ok() != Some(result.len()) {
            return Err("body and club clocks differ".into());
        }
        result.push(val.trim().trim_end_matches(','));
    }
    if result.len() != n {
        return Err("missing keys".into());
    }
    Ok(result)
}
fn poses(tr: &str, rot: &str, n: usize) -> Result<Vec<Mat>> {
    let p = numbers::<f32>(tr)?;
    let q = numbers::<f32>(rot)?;
    if p.len() != n * 3 || q.len() != n * 4 || p.iter().chain(&q).any(|s| !s.is_finite()) {
        return Err("unexpected rig key".into());
    }
    p.as_chunks::<3>()
        .0
        .iter()
        .zip(q.as_chunks::<4>().0)
        .map(|(xyz, &[w, x, y, z])| {
            let q = glam::Quat::from_xyzw(x, y, z, w).as_dquat();
            if (q.length() - 1.).abs() > 1e-5 {
                return Err("invalid joint orientation".into());
            }
            Ok(Mat::from_rotation_translation(
                q.normalize(),
                glam::Vec3::from_array(*xyz).as_dvec3(),
            ))
        })
        .collect()
}
pub(super) fn prim<'a, 'b>(nodes: &'b [Prim<'a>], path: &str) -> Result<&'b Prim<'a>> {
    nodes
        .iter()
        .find(|p| p.path == path)
        .ok_or_else(|| format!("missing prim {path}"))
}
pub(super) fn vertices(p: &Prim) -> Result<Vec<V>> {
    let xyz = numbers::<f32>(p.get("points")?)?;
    if xyz.is_empty()
        || !xyz.len().is_multiple_of(3)
        || xyz.iter().any(|x| !x.is_finite())
        || p.samples.contains_key("points.timeSamples")
    {
        return Err("expected fixed mesh vertices".into());
    }
    Ok(xyz
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&p| glam::Vec3::from_array(p).as_dvec3())
        .collect())
}
pub(super) struct Rig {
    pub fps: f64,
    pub paths: Vec<String>,
    parents: Vec<usize>,
    rest: Vec<Mat>,
    pub bind: Vec<Mat>,
    pub keys: Vec<Vec<Mat>>,
    pub club: Vec<Mat>,
    club_channels: Vec<(String, String)>,
}
impl Rig {
    pub fn read(s: &str, nodes: &[Prim], bare: bool) -> Result<Self> {
        let meta = |k: &str| {
            s.lines()
                .find_map(|l| l.trim().strip_prefix(&format!("{k} = ")))
        };
        let value = |k: &str| meta(k).and_then(|v| v.parse::<f64>().ok());
        let fps = value("timeCodesPerSecond").unwrap_or(24.);
        let end = meta("endTimeCode")
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|n| n.checked_add(1))
            .ok_or("invalid body clock")?;
        if fps <= 0.
            || !fps.is_finite()
            || value("framesPerSecond").unwrap_or(24.) != fps
            || value("startTimeCode") != Some(0.)
            || value("metersPerUnit") != Some(1.)
            || meta("upAxis") != Some("\"Y\"")
        {
            return Err("expected Y-up metres and a single body clock".into());
        }
        let (root, animation, equipment, n) = if bare {
            ("/Rig", "Animation", "/Rig/Equipment", 69)
        } else {
            ("/Golfer", "ClubAnimation", "/Equipment", 21)
        };
        let sk = prim(nodes, &format!("{root}/Skeleton"))?;
        let path = format!("{root}/{animation}");
        let anim = prim(nodes, &path)?;
        let paths: Vec<_> = sk
            .get("joints")?
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
        if paths.len() != n
            || paths[..21] != joints()
            || sk.get("skel:animationSource")? != format!("<{path}>")
            || sk.get("joints")? != anim.get("joints")?
        {
            return Err("unexpected skeleton or animation".into());
        }
        let rest = matrices(sk.get("restTransforms")?, n)?;
        let bind = matrices(sk.get("bindTransforms")?, n)?;
        let mut parents = vec![0];
        for (i, p) in paths.iter().enumerate().skip(1) {
            let parent = p.rsplit_once('/').ok_or("disconnected skeleton")?.0;
            let j = paths[..i]
                .iter()
                .position(|s| s == parent)
                .ok_or("invalid joint ordering")?;
            if !(bind[j] * rest[i]).abs_diff_eq(bind[i], 1e-8) {
                return Err("invalid bind pose".into());
            }
            parents.push(j);
        }
        let keys = samples(anim, "translations", end)?
            .into_iter()
            .zip(samples(anim, "rotations", end)?)
            .map(|(p, q)| poses(p, q, n))
            .collect::<Result<Vec<_>>>()?;
        let eq = prim(nodes, equipment)?;
        if eq.get("xformOpOrder")? != r#"["xformOp:translate", "xformOp:orient"]"# {
            return Err("unexpected club motion".into());
        }
        let mut club_channels = vec![];
        let mut club = vec![];
        for (p, q) in samples(eq, "xformOp:translate", end)?
            .into_iter()
            .zip(samples(eq, "xformOp:orient", end)?)
        {
            let pos = V::from_array(crate::local::geometry::vector(p)?);
            let angle = crate::local::geometry::quat(q)?;
            club.push(Mat::from_rotation_translation(angle, pos));
            club_channels.push((p.to_string(), q.to_string()));
        }
        Ok(Self {
            fps,
            paths,
            parents,
            rest,
            bind,
            keys,
            club,
            club_channels,
        })
    }
    pub fn world(&self, k: usize, edit: Option<usize>) -> Vec<Mat> {
        let mut m = self.keys[k].clone();
        if let Some(j) = edit {
            m[j] *= Mat::from_rotation_z(15_f64.to_radians())
        }
        for (i, &p) in self.parents.iter().enumerate().skip(1) {
            m[i] = m[p] * m[i]
        }
        m
    }
    pub fn header(&self) -> String {
        format!("#usda 1.0\n(\n defaultPrim = \"Rig\"\n startTimeCode = 0\n endTimeCode = {}\n framesPerSecond = {}\n timeCodesPerSecond = {}\n metersPerUnit = 1\n upAxis = \"Y\"\n)\n",self.keys.len()-1,self.fps,self.fps)
    }
}
fn sampled(out: &mut String, kind: &str, rows: &[String]) {
    writeln!(out, "{kind} = {}", rows[0]).unwrap();
    if rows.len() > 1 {
        writeln!(out, "{kind}.timeSamples = {{").unwrap();
        for (i, row) in rows.iter().enumerate() {
            writeln!(out, " {i}: {row},").unwrap()
        }
        out.push_str("}\n")
    }
}
fn guides(out: &mut String, name: &str, rows: &[Vec<V>], color: V, width: f64, curves: bool) {
    let kind = if curves { "BasisCurves" } else { "Points" };
    writeln!(out, "def {kind} \"{name}\"\n{{").unwrap();
    if curves {
        writeln!(out,"uniform token type = \"linear\"\nuniform token wrap = \"nonperiodic\"\nint[] curveVertexCounts = {:?}",vec![2;rows[0].len()/2]).unwrap()
    }
    if name == "Landmarks" {
        out.push_str("custom token[] rig:labels = [\"Butt\", \"GripOrigin\", \"GripEnd\", \"Hosel\", \"ToeLow\", \"HeelLow\", \"HeelHigh\", \"ToeHigh\", \"FaceCenter\"]\n")
    }
    writeln!(out,"float[] widths = [{width}] (interpolation = \"constant\")\ncolor3f[] primvars:displayColor = [{}]",export::vec3(color)).unwrap();
    let points = rows
        .iter()
        .map(|row| {
            format!(
                "[{}]",
                row.iter()
                    .copied()
                    .map(export::vec3)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
        .collect::<Vec<_>>();
    sampled(out, "point3f[] points", &points);
    out.push_str("}\n");
}
fn equipment(out: &mut String, rig: &Rig, nodes: &[Prim]) -> Result<()> {
    out.push_str("def Xform \"Equipment\"\n{\nuniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:orient\"]\n");
    let (tr, q): (Vec<_>, Vec<_>) = rig.club_channels.iter().cloned().unzip();
    sampled(out, "double3 xformOp:translate", &tr);
    sampled(out, "quatf xformOp:orient", &q);
    let points = |s: &str| vertices(prim(nodes, &format!("/Equipment/{s}"))?);
    let end = |s: &str, op: fn(f64, f64) -> f64| {
        Ok::<_, String>(
            V::Z * points(s)?
                .iter()
                .map(|v| v.z)
                .reduce(op)
                .ok_or("empty shaft")?,
        )
    };
    let butt = end("Shaft/Butt", f64::max)?;
    let grip = end("Shaft/Grip", f64::min)?;
    let hosel = end("Shaft/Hosel", f64::min)?;
    let g = points("Head/Grooves")?;
    if g.len() < 8 || !g.len().is_multiple_of(4) {
        return Err("missing iron score lines".into());
    }
    let [a, b, c, d] = [g[0], g[1], g[g.len() - 3], g[g.len() - 4]];
    let face = g.iter().sum::<V>() / g.len() as f64;
    guides(
        out,
        "Grip",
        &[vec![butt, grip]],
        V::new(0.17, 0.35, 0.43),
        0.020,
        true,
    );
    guides(
        out,
        "Shaft",
        &[vec![grip, hosel]],
        V::new(0.76, 0.82, 0.92),
        0.009,
        true,
    );
    guides(
        out,
        "Clubhead",
        &[vec![hosel, b, b, a, a, d, d, c, c, b]],
        V::new(1., 0.56, 0.13),
        0.007,
        true,
    );
    guides(
        out,
        "Landmarks",
        &[vec![butt, V::ZERO, grip, hosel, a, b, c, d, face]],
        V::new(1., 0.67, 0.12),
        0.012,
        false,
    );
    out.push_str("}\n");
    Ok(())
}
fn layer(rig: &Rig, hand: &Hands, nodes: &[Prim]) -> Result<String> {
    let mut out = rig.header();
    let paths = &rig.paths;
    let names: Vec<_> = paths
        .iter()
        .map(|s| s.rsplit('/').next().unwrap())
        .collect();
    let mut lengths: Vec<_> = rig
        .rest
        .iter()
        .map(|m| m.w_axis.truncate().length())
        .collect();
    lengths[0] = 0.;
    let listing = |rows: &[Mat]| {
        rows.iter()
            .copied()
            .map(matrix)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (rest, bind) = (listing(&rig.rest), listing(&rig.bind));
    let scales = vec!["(1, 1, 1)"; 69].join(", ");
    writeln!(
        out,
        r#"def SkelRoot "Rig"
{{
def Skeleton "Skeleton" (prepend apiSchemas = ["SkelBindingAPI"])
{{
 uniform token[] joints = {paths:?}
 uniform token[] jointNames = {names:?}
 uniform matrix4d[] restTransforms = [{rest}]
 uniform matrix4d[] bindTransforms = [{bind}]
 custom double[] rig:boneLengthsM = {lengths:?}
 token visibility = "invisible"
 rel skel:animationSource = </Rig/Animation>
}}
def SkelAnimation "Animation"
{{
 uniform token[] joints = {paths:?}
 half3[] scales = [{scales}]"#
    )
    .unwrap();
    // Copy the original 21 float channels literally, preserving quaternion signs.
    let anim = prim(nodes, "/Golfer/ClubAnimation")?;
    for (kind, name) in [("float3[]", "translations"), ("quatf[]", "rotations")] {
        let extra = rig.rest[21..]
            .iter()
            .map(|m| {
                if name == "translations" {
                    Ok(export::vec3(m.w_axis.truncate()))
                } else {
                    let mut q = Q::IDENTITY;
                    export::orient(M::from_mat4(*m), &mut q)
                }
            })
            .collect::<Result<Vec<_>>>()?
            .join(", ");
        let rows = samples(anim, name, rig.keys.len())?
            .iter()
            .map(|s| format!("{}, {extra}]", s.trim_end_matches(']')))
            .collect::<Vec<_>>();
        sampled(&mut out, &format!("{kind} {name}"), &rows);
    }
    out.push_str("}\n");
    equipment(&mut out, rig, nodes)?;
    let rows: Vec<_> = rig
        .club
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let mut pos: Vec<_> = rig.world(i, None)[..21]
                .iter()
                .map(|x| x.w_axis.truncate())
                .collect();
            pos.extend(
                hand.frames
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| hand.parents[*i] >= 0)
                    .map(|(_, f)| m.transform_point3(f.w_axis.truncate())),
            );
            pos
        })
        .collect();
    for (name, ids, c, w) in [
        ("Body", 0..21, V::new(0.27, 0.81, 0.91), 0.014),
        ("Lead", 21..45, V::new(0.45, 0.92, 0.65), 0.0035),
        ("Trail", 45..69, V::new(1., 0.56, 0.28), 0.0035),
    ] {
        let bones: Vec<_> = rows
            .iter()
            .map(|r| {
                ids.clone()
                    .filter(|&j| j > 0)
                    .flat_map(|j| [r[rig.parents[j]], r[j]])
                    .collect()
            })
            .collect();
        let dots: Vec<_> = rows.iter().map(|r| r[ids.clone()].to_vec()).collect();
        guides(&mut out, &format!("{name}Bones"), &bones, c, w, true);
        guides(
            &mut out,
            &format!("{name}Joints"),
            &dots,
            c.map(f64::sqrt),
            w * 2.,
            false,
        );
    }
    out.push_str("}\n");
    Ok(out)
}
fn validate(path: &Path, rig: &Rig, hand: &Hands, ids: [usize; 50]) -> Result<Value> {
    let text = flatten(path)?;
    let nodes = prims(&text)?;
    let actual = Rig::read(&text, &nodes, true)?;
    if actual.paths != rig.paths
        || actual.keys.len() != rig.keys.len()
        || nodes.iter().any(|p| p.kind == "Mesh")
    {
        return Err("invalid bare skeleton".into());
    }
    let max = |m: Mat| {
        m.to_cols_array()
            .into_iter()
            .map(f64::abs)
            .fold(0., f64::max)
    };
    let (mut body, mut club, mut gap, mut axes) = (0_f64, 0_f64, 0_f64, 0_f64);
    for (i, &m) in rig.club.iter().enumerate() {
        let world = actual.world(i, None);
        club = club.max(max(actual.club[i] - m));
        for (a, b) in world.iter().zip(rig.world(i, None)).take(21) {
            body = body.max(max(*a - b))
        }
        for (j, f) in ids.iter().zip(&hand.frames) {
            let delta = world[*j] - m * *f;
            gap = gap.max(delta.w_axis.truncate().length());
            axes = axes.max(max(
                Mat::from_mat3(M::from_mat4(delta)) - Mat::from_mat3(M::ZERO)
            ));
        }
    }
    if club >= 1e-9 || body >= 1e-7 {
        return Err("body or club motion changed".into());
    }
    if gap >= 3e-6 || axes >= 4e-6 {
        return Err(format!(
            "finger FK or wrist attachment mismatch {gap}, {axes}"
        ));
    }
    Ok(
        json!({"keys":rig.keys.len(),"joints":rig.paths.len(),"max_body_error":body,"max_club_error":club,"max_hand_gap_m":gap,"max_hand_axis_error":axes}),
    )
}
pub(super) fn publish(
    study: &Path,
    name: &str,
    layer: &str,
    check: impl FnOnce(&Path) -> Result<Value>,
) -> Result<Value> {
    let tmp = tempfile::Builder::new()
        .prefix(".swing-")
        .suffix(".usdc")
        .tempfile_in(study)
        .map_err(error)?;
    export::save(tmp.path(), layer)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o600)).map_err(error)?;
    }
    let report = check(tmp.path())?;
    tmp.persist(study.join(name)).map_err(error)?;
    Ok(report)
}
pub fn export(study: &Path) -> Result<Value> {
    let hand = Hands::parse(&read(&study.join("hand_frame.json"))?)?;
    let source = flatten(&study.join("animated/Iron.usdc"))?;
    let nodes = prims(&source)?;
    let mut rig = Rig::read(&source, &nodes, false)?;
    let ids = hand.extend(&mut rig);
    publish(study, "Rig.usdc", &layer(&rig, &hand, &nodes)?, |p| {
        validate(p, &rig, &hand, ids)
    })
}
pub fn run(args: &[String]) -> Result<()> {
    let [study] = args else {
        return Err("swing-skeleton STUDY".into());
    };
    println!("{:#}", export(Path::new(study))?);
    Ok(())
}
