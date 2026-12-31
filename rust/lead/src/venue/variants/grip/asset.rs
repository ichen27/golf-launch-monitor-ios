use super::*;
use crate::{
    npz::Writer,
    pilot::tool::usdcat,
    video_club::assets::{layer, Mesh, Paint},
};
use std::collections::HashMap;
const PAINTS: [Paint; 8] = [
    ("Glove", [0.84, 0.86, 0.85], 0.66, 0.),
    ("Skin", [0.52, 0.275, 0.145], 0.66, 0.),
    ("GloveTab", [0.018, 0.036, 0.063], 0.66, 0.),
    ("Nail", [0.64, 0.39, 0.27], 0.43, 0.),
    ("StudioLead", [0.79, 0.80, 0.80], 0.72, 0.),
    ("StudioTrail", [0.55, 0.60, 0.64], 0.72, 0.),
    ("StudioTrailNail", [0.55, 0.60, 0.64], 0.72, 0.),
    ("StudioGloveTab", [0.40, 0.47, 0.53], 0.72, 0.),
];
// The first release's 64-sample ring grid has one rear-facing intersection
// on the glove tab, at angle 57π/32 of ring 16 (zero-based). Preserve that
// branch of the ray for reproductions. V2 uses the outer surface throughout.
const REAR_HIT: usize = 16 * 64 + 57;
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    ArchivedV1,
    OuterV2,
}

fn patch(
    mesh: &Surface,
    n: V,
    along: V,
    center: V,
    size: [f64; 2],
    round: f64,
    mode: Tab,
) -> Result<(Vec<V>, Vec<Vec<usize>>)> {
    let n = n.normalize();
    let v = (along - n * n.dot(along)).normalize();
    let basis = M::from_cols(v.cross(n), v, n);
    let local = mesh
        .points
        .iter()
        .map(|p| basis.transpose() * (*p * 1000. - center))
        .collect::<Vec<_>>();
    // The original sampler finds the 52 closest projected centroids. A
    // grid lets each query stop as soon as all closer bins are exhausted.
    let mut bins = HashMap::<(i32, i32), Vec<(V, [V; 3])>>::new();
    for face in &mesh.faces {
        let [a, b, c] = face.map(|i| local[i]);
        let p = ((a + b + c) / 3.).with_z(0.);
        bins.entry((p.x.floor() as i32, p.y.floor() as i32))
            .or_default()
            .push((p, [a, b, c]));
    }
    let mut points = Vec::with_capacity(20 * 64);
    let mut faces = Vec::with_capacity(19 * 64);
    let cross = |a: V, b: V| a.x * b.y - a.y * b.x;
    let rounded = |v: f64| v.signum() * v.abs().powf(round);
    for ring in 0..20 {
        let t = 0.003 + (1. - 0.003) * ring as f64 / 19.;
        for i in 0..64 {
            let (s, c) = (i as f64 * TAU / 64.).sin_cos();
            let pos = V::new(rounded(c) * size[0], rounded(s) * size[1], 0.) * (t * 0.5);
            let bin = (pos.x.floor() as i32, pos.y.floor() as i32);
            let mut depth = f64::NEG_INFINITY;
            let mut rear = f64::NEG_INFINITY;
            let mut near = Vec::new();
            for radius in 0_i32..=8 {
                for dx in -radius..=radius {
                    for dy in -radius..=radius {
                        if dx.abs().max(dy.abs()) != radius {
                            continue;
                        }
                        if let Some(entries) = bins.get(&(bin.0 + dx, bin.1 + dy)) {
                            near.extend(
                                entries
                                    .iter()
                                    .map(|(p, face)| (p.distance_squared(pos), face)),
                            );
                        }
                    }
                }
                if near.len() >= 52 {
                    let (_, pivot, _) = near.select_nth_unstable_by(51, |a, b| a.0.total_cmp(&b.0));
                    if pivot.0 <= f64::from(radius * radius) {
                        break;
                    }
                }
            }
            for (_, face) in near.into_iter().take(52) {
                let [a, b, c] = face.map(|v| v - pos);
                let w = V::new(cross(b, c), cross(c, a), cross(a, b));
                let den = w.element_sum();
                if den.abs() < 1e-12 {
                    continue;
                }
                let ratios = w / den;
                if ratios.min_element() > -1e-6 {
                    let distance = ratios.dot(V::new(a.z, b.z, c.z));
                    depth = depth.max(distance);
                    if distance < 0. {
                        rear = rear.max(distance);
                    }
                }
            }
            if mode == Tab::ArchivedV1 && points.len() == REAR_HIT {
                depth = rear;
            }
            if !depth.is_finite() {
                return Err("patch must sit entirely on hand".into());
            }
            depth += 1.08 - 0.45 * t * t - if ring == 19 { 1.12 } else { 0. };
            points.push((basis * pos.with_z(depth) + center) * 0.001);
            if ring < 19 {
                let a = ring * 64 + i;
                let b = ring * 64 + (i + 1) % 64;
                faces.push(vec![a, a + 64, b + 64, b]);
            }
        }
    }
    Ok((points, faces))
}

pub(super) fn write_archive(path: &Path, hands: &[Surface; 2]) -> Result<()> {
    let mut file = Writer::create(path)?;
    for (side, mesh) in ["Lead", "Trail"].into_iter().zip(hands) {
        file.rows(
            &format!("{side}points"),
            &mesh.points.iter().map(V::to_array).collect::<Vec<_>>(),
        )?;
        file.array_f32(
            &format!("{side}normals"),
            &[mesh.normals.len(), 3],
            &mesh
                .normals
                .iter()
                .flat_map(|v| v.as_vec3().to_array())
                .collect::<Vec<_>>(),
        )?;
        file.int_array(
            &format!("{side}faces"),
            &[mesh.faces.len(), 3],
            &mesh
                .faces
                .iter()
                .flatten()
                .map(|&i| i as i64)
                .collect::<Vec<_>>(),
        )?;
    }
    file.finish()?;
    Ok(())
}
fn fit(template: &Path, out: &Path, hands: &[Surface; 2], gloves: bool, mode: Tab) -> Result<()> {
    if out.exists() || template == out {
        return Err("write the study to a new asset".into());
    }
    let mut source = usdcat(template, None)?;
    let start = source
        .find("    def \"Hands\"")
        .or_else(|| source.find("    def Xform \"Hands\""))
        .ok_or("missing template hands")?;
    let end = start
        + source[start..]
            .find("\n    }")
            .ok_or("missing Hands scope")?
        + 6;
    let mut group = String::from("    def \"Hands\"\n    {\n");
    if mode == Tab::OuterV2 {
        group.push_str("        custom token dimple:gloveTabPlacement = \"outer-v2\"\n");
    }
    for (i, name) in ["Lead", "Trail"].into_iter().enumerate() {
        let h = &hands[i];
        let mut mesh = Mesh::new(
            name,
            h.points.clone(),
            h.faces.iter().map(|f| f.to_vec()).collect(),
            PAINTS[i + if gloves { 4 } else { 0 }].0,
        );
        mesh.normals = h.normals.clone();
        mesh.emit(&mut group, "Equipment", &PAINTS, None);
    }
    let tab = patch(
        &hands[0],
        V::new(0.74, -0.67, 0.),
        V::new(0.24, 0.38, 1.),
        V::new(40., -21., 33.),
        [30., 21.],
        0.48,
        mode,
    )?;
    let nail = patch(
        &hands[1],
        V::new(0.49, -0.87, 0.),
        V::new(-0.44, -0.18, 1.),
        V::new(12., -25., -76.),
        [11.5, 13.],
        0.69,
        Tab::OuterV2,
    )?;
    for (name, (points, faces), color) in [
        ("GloveTab", tab, if gloves { 7 } else { 2 }),
        ("TrailNail", nail, if gloves { 6 } else { 3 }),
    ] {
        Mesh::new(name, points, faces, PAINTS[color].0).emit(
            &mut group,
            "Equipment",
            &PAINTS,
            None,
        );
    }
    group.push_str("    }");
    source.replace_range(start..end, &group);
    let materials = layer("Equipment", "Xform", &PAINTS[2..if gloves { 8 } else { 4 }]);
    let begin = materials
        .find("        def Material")
        .ok_or("missing material data")?;
    let extra = &materials[begin..materials.len() - 6];
    let scope = source
        .find("    def Scope \"Looks\"")
        .ok_or("missing template paint library")?;
    let insert = scope
        + source[scope..]
            .find("\n    }")
            .ok_or("missing Looks scope")?;
    source.insert_str(insert, &format!("\n{extra}"));
    export::save(out, &source)?;
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [src, output, flags @ ..] = args else {
        return Err(
            "expected swing-grip TEMPLATE OUTPUT [--archive FILE] [--gloves] [--outer-tab-v2]"
                .into(),
        );
    };
    let mut rest = flags;
    let mut archive = None;
    let mut gloves = false;
    let mut mode = Tab::ArchivedV1;
    while !rest.is_empty() {
        match rest {
            [key, file, tail @ ..] if key == "--archive" && archive.is_none() => {
                archive = Some(Path::new(file));
                rest = tail;
            }
            [key, tail @ ..] if key == "--gloves" && !gloves => {
                gloves = true;
                rest = tail;
            }
            [key, tail @ ..] if key == "--outer-tab-v2" && mode == Tab::ArchivedV1 => {
                mode = Tab::OuterV2;
                rest = tail;
            }
            _ => return Err("expected --gloves, --archive FILE or --outer-tab-v2".into()),
        }
    }
    if Path::new(output).exists() || archive.is_some_and(|p| p.exists() || p == Path::new(output)) {
        return Err("expected fresh output paths".into());
    }
    let result = sculpt()?;
    fit(Path::new(src), Path::new(output), &result, gloves, mode)?;
    if let Some(path) = archive {
        write_archive(path, &result)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::geometry::{numbers, prims};
    #[test]
    #[ignore = "requires DIMPLE_TOOL, DIMPLE_IRON, native OpenUSD and release build"]
    fn fitted_grip_reproduces_archived_skin_and_seats_both_patches() -> Result<()> {
        let input =
            std::path::PathBuf::from(std::env::var_os("DIMPLE_TOOL").ok_or("missing DIMPLE_TOOL")?);
        let expected =
            std::path::PathBuf::from(std::env::var_os("DIMPLE_IRON").ok_or("missing DIMPLE_IRON")?)
                .join("assets/7i_R.usdc");
        let tmp = tempfile::tempdir()?;
        let output = tmp.path().join("grip.usdc");
        let hands = sculpt()?;
        for surface in &hands {
            surface::closed(surface);
        }
        run(&[
            input.to_string_lossy().into_owned(),
            output.to_string_lossy().into_owned(),
            "--gloves".into(),
        ])?;
        assert!(fit(&input, &input, &hands, true, Tab::ArchivedV1).is_err());
        let corrected = tmp.path().join("glove-v2.usdc");
        run(&[
            input.to_string_lossy().into_owned(),
            corrected.to_string_lossy().into_owned(),
            "--gloves".into(),
            "--outer-tab-v2".into(),
        ])?;
        for (path, revised) in [(&output, false), (&expected, false), (&corrected, true)] {
            let text = usdcat(path, Some("/Equipment/Hands"))?;
            assert_eq!(
                text.contains("dimple:gloveTabPlacement = \"outer-v2\""),
                revised
            );
        }
        let skin = |path: &Path| -> Result<Vec<Vec<V>>> {
            let layer = usdcat(path, None)?;
            let nodes = prims(&layer)?;
            let mut result = vec![];
            for name in ["Lead", "Trail", "GloveTab", "TrailNail"] {
                let prim = nodes
                    .iter()
                    .find(|n| n.path == format!("/Equipment/Hands/{name}"))
                    .ok_or("missing hand part")?;
                if !prim.get("material:binding")?.contains("Studio") {
                    return Err("expected studio material".into());
                }
                let data = numbers::<f64>(prim.get("points")?)?;
                result.push(
                    data.as_chunks::<3>()
                        .0
                        .iter()
                        .copied()
                        .map(V::from_array)
                        .collect(),
                );
            }
            Ok(result)
        };
        let old = skin(&expected)?;
        let new = skin(&output)?;
        let outer = skin(&corrected)?;
        for (part, (a, b)) in old.iter().zip(&new).enumerate() {
            assert_eq!(b.len(), outer[part].len());
            for (i, p) in b.iter().enumerate() {
                if part != 2 || i != REAR_HIT {
                    assert_eq!(*p, outer[part][i]);
                }
            }
            if part < 2 {
                // Vertex order is a mesher detail. Check the physical
                // locations to one hundredth of a millimetre.
                let mut bins = HashMap::<[i32; 3], Vec<V>>::new();
                let key = |v: V| (v * 1e5).floor().as_ivec3().to_array();
                for &p in a {
                    bins.entry(key(p)).or_default().push(p);
                }
                let mut misses = 0;
                for &p in b {
                    let [x, y, z] = key(p);
                    let hit = (-1..=1).any(|i| {
                        (-1..=1).any(|j| {
                            (-1..=1).any(|k| {
                                bins.get(&[x + i, y + j, z + k]).is_some_and(|points| {
                                    points.iter().any(|q| q.distance(p) < 1e-5)
                                })
                            })
                        })
                    });
                    if !hit {
                        misses += 1;
                    }
                }
                eprintln!(
                    "glove {part}: archived {} / generated {}, {misses} outside 0.01 mm",
                    a.len(),
                    b.len()
                );
                assert!(misses == 0 && a.len() == b.len());
            } else {
                assert_eq!(a.len(), b.len());
                for (index, (&p, &q)) in a.iter().zip(b).enumerate() {
                    assert!(
                        p.distance(q) < 0.0002,
                        "archived patch {part} point {index} differs by {} mm",
                        p.distance(q) * 1000.
                    );
                    if part == 2 && index == REAR_HIT {
                        // The archived ray landed on the *back* of the hand.
                        // Preserve the archived asset as evidence, and check
                        // the replacement against its four surface neighbours.
                        for i in [index - 64, index + 64, index - 1, index + 1] {
                            assert!(p.distance(a[i]) > 0.05);
                            assert!(outer[part][index].distance(outer[part][i]) < 0.0015);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
