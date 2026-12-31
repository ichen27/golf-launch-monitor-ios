use super::*;
use std::{fmt::Write, path::PathBuf};
pub(super) const TIPS: [(usize, V); 5] = [
    (4, V::new(0., 0.115, 0.)),
    (8, V::new(0.09, 0., 0.)),
    (12, V::new(-0.09, 0., 0.)),
    (16, V::new(0., 0., 0.04)),
    (20, V::new(0., 0., 0.04)),
];

pub(super) fn bvh(roots: &[V], frames: &[World], fps: f64) -> String {
    fn offset(s: &mut String, indent: &str, v: V) {
        let [x, y, z] = (v * 100.).to_array();
        writeln!(s, "{indent}OFFSET {x:.5} {y:.5} {z:.5}").unwrap();
    }
    fn visit(s: &mut String, i: usize, depth: usize) {
        let tab = "  ".repeat(depth);
        let indent = format!("{tab}  ");
        let kind = if i == 0 { "ROOT" } else { "JOINT" };
        writeln!(s, "{tab}{kind} {}\n{tab}{{", NAMES[i]).unwrap();
        offset(s, &indent, offsets()[i]);
        let channels = if i == 0 {
            "6 Xposition Yposition Zposition"
        } else {
            "3"
        };
        writeln!(
            s,
            "{indent}CHANNELS {channels} Zrotation Xrotation Yrotation"
        )
        .unwrap();
        for (j, &parent) in PARENT.iter().enumerate().skip(1) {
            if parent == i {
                visit(s, j, depth + 1);
            }
        }
        if let Some((_, tip)) = TIPS.iter().find(|(id, _)| i == *id) {
            writeln!(s, "{indent}End Site\n{indent}{{").unwrap();
            offset(s, &format!("{indent}  "), *tip);
            writeln!(s, "{indent}}}").unwrap();
        }
        writeln!(s, "{tab}}}").unwrap();
    }
    let mut output = "HIERARCHY\n".to_owned();
    visit(&mut output, 0, 0);
    writeln!(
        output,
        "MOTION\nFrames: {}\nFrame Time: {:.12}",
        roots.len(),
        1. / fps
    )
    .unwrap();
    let mut previous = [V::ZERO; 21];
    for (i, (&root, w)) in roots.iter().zip(frames).enumerate() {
        let [x, y, z] = (root * 100.).to_array();
        write!(output, "{x:.6} {y:.6} {z:.6}").unwrap();
        for (m, prev) in w.iter().zip(&mut previous) {
            let (z, x, y) = m.to_euler(glam::EulerRot::ZXY);
            let mut chosen = V::new(z, x, y);
            if i > 0 {
                let nearest = |v: V| V::from_array(from_fn(|j| unwrap(prev[j], v[j])));
                let a = nearest(chosen);
                let b = nearest(V::new(z + PI, PI - x, y + PI));
                chosen = if a.distance_squared(*prev) <= b.distance_squared(*prev) {
                    a
                } else {
                    b
                };
            }
            *prev = chosen;
            for value in chosen.to_array() {
                write!(output, " {:.6}", value.to_degrees()).unwrap();
            }
        }
        output.push('\n');
    }
    output
}
pub(super) fn skeleton(rest: Body) -> String {
    let mut bind = rest;
    for i in 1..21 {
        bind[i] += bind[PARENT[i]];
    }
    let matrices = |row: Body| {
        row.map(|p| {
            format!(
                "((1,0,0,0),(0,1,0,0),(0,0,1,0),({},{},{},1))",
                p.x, p.y, p.z
            )
        })
        .join(", ")
    };
    format!("        uniform matrix4d[] bindTransforms = [{}]\n        uniform token[] joints = {:?}\n        uniform token[] jointNames = {NAMES:?}\n        uniform matrix4d[] restTransforms = [{}]",matrices(bind),joints(),matrices(rest))
}
pub(super) fn anim(label: &str, local: &[World], roots: &[V], mut rest: Body) -> Result<String> {
    let mut q = [Q::IDENTITY; 21];
    let mut rotations = String::new();
    let mut translations = String::new();
    for (i, (w, &p)) in local.iter().zip(roots).enumerate() {
        rest[0] = p;
        let values = w
            .iter()
            .zip(&mut q)
            .map(|(&r, prev)| export::orient(r, prev))
            .collect::<Result<Vec<_>>>()?;
        writeln!(rotations, "            {i}: [{}],", values.join(", ")).unwrap();
        writeln!(
            translations,
            "            {i}: [{}],",
            rest.map(export::vec3).join(", ")
        )
        .unwrap();
    }
    let names = joints();
    let scales = ["(1, 1, 1)"; 21].join(", ");
    Ok(format!(
        r#"    def SkelAnimation "{label}"
    {{
        uniform token[] joints = {names:?}
        quatf[] rotations.timeSamples = {{
{rotations}        }}
        half3[] scales = [{scales}]
        float3[] translations.timeSamples = {{
{translations}        }}
    }}
"#
    ))
}
pub(crate) fn stage(
    fps: f64,
    world: &[World],
    points: &[Body],
    local: &[World],
    roots: &[V],
) -> Result<String> {
    let n = world.len();
    let names = NAMES
        .iter()
        .skip(1)
        .copied()
        .chain(TIPS.map(|(id, _)| NAMES[id]));
    let colors = names
        .map(|name| {
            if name.starts_with("Left") {
                "(0.085, 0.63, 0.78)"
            } else if name.starts_with("Right") {
                "(0.98, 0.36, 0.11)"
            } else {
                "(0.55, 0.61, 0.68)"
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut preview = String::new();
    for (i, (p, w)) in points.iter().zip(world).enumerate() {
        let lines = (1..21)
            .map(|j| [p[PARENT[j]], p[j]])
            .chain(TIPS.map(|(j, v)| [p[j], p[j] + w[j] * v]));
        let xyz = lines
            .flatten()
            .map(export::vec3)
            .collect::<Vec<_>>()
            .join(", ");
        writeln!(preview, "            {i}: [{xyz}],").unwrap();
    }
    let last = n - 1;
    let rig = skeleton(offsets());
    let animation = anim("Animation", local, roots, offsets())?;
    let counts = [2; 25];
    Ok(format!(
        r#"#usda 1.0
(
    defaultPrim = "Swing"
    endTimeCode = {last}
    framesPerSecond = {fps}
    metersPerUnit = 1
    startTimeCode = 0
    timeCodesPerSecond = {fps}
    upAxis = "Y"
)
def SkelRoot "Swing"
{{
    def Skeleton "Skeleton" (
        prepend apiSchemas = ["SkelBindingAPI"]
    )
    {{
{rig}
        rel skel:animationSource = </Swing/Animation>
    }}
{animation}
    def BasisCurves "Preview"
    {{
        int[] curveVertexCounts = {counts:?}
        point3f[] points.timeSamples = {{
{preview}        }}
        color3f[] primvars:displayColor = [{colors}] (
            interpolation = "uniform"
        )
        uniform token type = "linear"
        float[] widths = [0.028] (
            interpolation = "constant"
        )
        uniform token wrap = "nonperiodic"
    }}
}}
"#
    ))
}

fn paths(stem: &Path) -> [PathBuf; 2] {
    [".usdc", ".bvh"].map(|suffix| {
        let mut name = stem.as_os_str().to_os_string();
        name.push(suffix);
        PathBuf::from(name)
    })
}
pub fn export_clip(points: &[Landmarks], fps: f64, stem: &Path) -> Result<Value> {
    evaluate(points, fps, Some(stem))
}
pub(super) fn evaluate(points: &[Landmarks], fps: f64, stem: Option<&Path>) -> Result<Value> {
    if points.len() < 2
        || points.iter().flatten().any(|p| !p.is_finite())
        || !fps.is_finite()
        || fps <= 0.
    {
        return Err("expected at least two finite 33-point samples and positive frame rate".into());
    }
    let (roots, world) = orientations(points)?;
    let xyz: Vec<_> = roots
        .iter()
        .zip(&world)
        .map(|(&p, r)| positions(p, r))
        .collect();
    let rotations: Vec<_> = world.iter().map(local).collect();
    if let Some(stem) = stem {
        let [usd_path, bvh_path] = paths(stem);
        let layer = stage(fps, &world, &xyz, &rotations, &roots)?;
        export::save(&usd_path, &layer)?;
        fs::write(bvh_path, bvh(&roots, &rotations, fps)).map_err(error)?;
    }
    let n = points.len();
    let mut peak = 0_f64;
    let mut pair = 0_f64;
    let mut wrist = 0_f64;
    let mut ankle = 0_f64;
    let mut travel = 0_f64;
    let mut root_travel = 0_f64;
    let mut step = 0_f64;
    let offsets = offsets();
    for (i, (p, x)) in xyz.iter().zip(points).enumerate() {
        for j in 1..21 {
            peak = peak.max((p[j].distance(p[PARENT[j]]) - offsets[j].length()).abs());
        }
        pair = pair.max((p[8] - p[12] - x[15] + x[16]).length());
        wrist += p[8].distance_squared(x[15]) + p[12].distance_squared(x[16]);
        ankle += p[15].distance_squared(x[27]) + p[19].distance_squared(x[28]);
        if i == 0 {
            continue;
        }
        let prev = xyz[i - 1];
        travel += (p[8] + p[12] - prev[8] - prev[12]).length() / 2.;
        root_travel += roots[i].distance(roots[i - 1]);
        for (a, b) in rotations[i].iter().zip(&rotations[i - 1]) {
            step = step.max(
                Q::from_mat3(a)
                    .angle_between(Q::from_mat3(b))
                    .abs()
                    .to_degrees(),
            );
        }
    }
    Ok(
        json!({"frames":n,"joints":21,"fps":fps,"duration_s":(n-1)as f64/fps,"max_bone_error_m":peak,
        "wrist_rmse_m":(wrist/(2*n)as f64).sqrt(),"ankle_rmse_m":(ankle/(2*n)as f64).sqrt(),"wrist_pair_error_m":pair,
        "wrist_travel_m":travel,"root_travel_m":root_travel,"max_joint_step_deg":step}),
    )
}
