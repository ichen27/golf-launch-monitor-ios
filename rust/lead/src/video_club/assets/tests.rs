use super::*;
use crate::local::geometry::{numbers, prims, Prim};
use crate::{npz::Writer, pilot::tool::usdcat};
use std::collections::BTreeSet;

#[test]
fn anatomical_order_and_mirrored_datums() -> Result<()> {
    let right = wrist_offsets(false);
    assert_eq!(
        right,
        [V::new(0.035, 0.034, 0.064), V::new(-0.036, 0.039, -0.019)]
    );
    let mirror = V::new(1., -1., 1.);
    assert_eq!(wrist_offsets(true), [right[1] * mirror, right[0] * mirror]);
    for key in ["Driver", "3W", "7i", "PW"] {
        let p = sweet_spot(key, false)?;
        assert!(p.y < 0. && p.x > 0.);
        assert!(sweet_spot(key, true)?.abs_diff_eq(p * mirror, 1e-12));
    }
    assert!(spec("unknown").is_err());
    Ok(())
}
fn find<'a>(objects: &'a [Prim<'a>], id: &str) -> Result<&'a Prim<'a>> {
    objects
        .iter()
        .find(|v| v.path == id)
        .ok_or_else(|| format!("missing {id}"))
}
fn points(object: &Prim<'_>, key: &str) -> Result<Vec<V>> {
    Ok(numbers::<f64>(object.get(key)?)?
        .as_chunks::<3>()
        .0
        .iter()
        .copied()
        .map(V::from_array)
        .collect())
}
pub(crate) fn grip(path: &Path) -> Result<()> {
    let mut writer = Writer::create(path)?;
    for (name, p) in ["Lead", "Trail"]
        .into_iter()
        .zip(wrist_offsets(true).into_iter().rev())
    {
        writer.rows(
            &format!("{name}points"),
            &[p, p + 0.01 * V::X, p + 0.01 * V::Y].map(|v| v.to_array()),
        )?;
        writer.rows(&format!("{name}normals"), &[[0., 0., 1.]; 3])?;
        writer.int_array(&format!("{name}faces"), &[1, 3], &[0, 1, 2])?;
    }
    writer.finish()
}
#[test]
fn grip_normals_materials_loft_and_clearance() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let root = tmp.path();
    let archive = root.join("grasp.npz");
    grip(&archive)?;
    let before = fs::read(&archive).map_err(error)?;
    for club in ["Driver", "3W", "7i", "PW"] {
        let spec = spec(club)?;
        for lefty in [false, true] {
            let path = root.join("tool.usda");
            make_equipment(&path, club, lefty, &archive)?;
            let data = fs::read_to_string(&path).map_err(error)?;
            assert!(
                data.contains("defaultPrim = \"Equipment\"")
                    && data.contains("metersPerUnit = 1")
                    && data.contains("upAxis = \"Y\"")
            );
            let objects = prims(&data)?;
            for (name, paint, j) in [
                ("Lead", "Glove", usize::from(lefty)),
                ("Trail", "Skin", usize::from(!lefty)),
            ] {
                let hand = find(&objects, &format!("/Equipment/Hands/{name}"))?;
                assert_eq!(
                    hand.get("material:binding")?,
                    format!("</Equipment/Looks/{paint}>")
                );
                let vertices = points(hand, "points")?;
                assert!(vertices[0].abs_diff_eq(wrist_offsets(lefty)[j], 1e-7));
                let idx = numbers::<usize>(hand.get("faceVertexIndices")?)?;
                let [a, b, c] = [0, 1, 2].map(|i| vertices[idx[i]]);
                assert!((b - a).cross(c - a).dot(points(hand, "normals")?[0]) > 0.);
            }
            let get = |path: &str| points(find(&objects, &format!("/Equipment/{path}"))?, "points");
            let (s, c) = spec.lie_deg.to_radians().sin_cos();
            let up = V::new(0., if lefty { c } else { -c }, s);
            let (s, c) = spec.loft_deg.to_radians().sin_cos();
            let normal = V::X * c + s * up;
            let (hull, face) = if matches!(club, "Driver" | "3W") {
                (get("Head/Crown")?, get("Head/Face")?)
            } else {
                let blade = get("Head/Blade")?;
                assert_eq!(get("Head/Cavity").is_ok(), club == "7i");
                (blade.clone(), blade[..40].to_vec())
            };
            let spot = sweet_spot(club, lefty)?;
            assert!(face.iter().all(|v| (*v - spot).dot(normal).abs() < 1e-7));
            let span = face.iter().map(|v| v.y).fold(f64::NEG_INFINITY, f64::max)
                - face.iter().map(|v| v.y).fold(f64::INFINITY, f64::min);
            assert!(span > 0.055);
            let base = V::Z * (0.1 - spec.shaft_span_m);
            let clearance = hull
                .iter()
                .map(|v| (*v - base).dot(up))
                .fold(f64::INFINITY, f64::min)
                + spec.assumed_socket_height_m;
            assert!(
                (-0.0001..0.002).contains(&clearance),
                "{club} {lefty} {clearance}"
            );
            assert!(
                (get("Shaft/Butt")?.iter().map(|v| v.z).fold(0., f64::max) - 0.100).abs() < 1e-7
            );
            let wrap = get("Shaft/Winding")?;
            let radii: Vec<_> = wrap.iter().map(|p| p.truncate().length()).collect();
            assert!(radii[radii.len() - 2] > radii[1] && radii.iter().all(|x| *x < 0.0144));
        }
    }
    assert_eq!(before, fs::read(&archive).map_err(error)?);
    Ok(())
}
#[test]
fn clothing_uses_one_skeleton_without_old_hands() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let mut colors = BTreeSet::new();
    for (variant, lefty) in [("blue", false), ("coral", true), ("pine", false)] {
        let file = tmp.path().join("body.usda");
        make_character(&file, variant, lefty)?;
        let source = fs::read_to_string(file).map_err(error)?;
        let objects = prims(&source)?;
        let rest = numbers::<f64>(find(&objects, "/Golfer/Skeleton")?.get("restTransforms")?)?;
        for (row, target) in rest.as_chunks::<16>().0.iter().zip(offsets()).skip(1) {
            assert_eq!(V::from_slice(&row[12..]), target);
        }
        colors.insert(
            find(&objects, "/Golfer/Polo")?
                .get("primvars:displayColor")?
                .to_owned(),
        );
        for mesh in objects.iter().filter(|v| v.kind == "Mesh") {
            let positions = points(mesh, "points")?;
            let bones = numbers::<usize>(mesh.get("primvars:skel:jointIndices")?)?;
            let weights = numbers::<f64>(mesh.get("primvars:skel:jointWeights")?)?;
            assert_eq!(weights.len(), positions.len() * 2);
            assert!(positions.iter().all(|v| v.x.abs() < 0.803));
            assert!(bones.iter().all(|&i| i != 8 && i != 12));
            assert!(weights
                .as_chunks::<2>()
                .0
                .iter()
                .all(|w| (w[0] + w[1] - 1.).abs() < 1e-6));
        }
    }
    assert_eq!(colors.len(), 3);
    Ok(())
}

#[test]
#[ignore = "requires native OpenUSD and original NativeSweep package"]
fn archived_tools_and_overlay_round_trip() -> Result<()> {
    let package = std::path::PathBuf::from(std::env::var("LEAD_PACKAGE").map_err(error)?);
    let tmp = tempfile::tempdir().map_err(error)?;
    let root = tmp.path();
    let input = package.join("Release/Rig/assets/7i_R.usdc");
    let target = root.join("replaced.usdc");
    for name in [
        "Driver", "3W", "5W", "4i", "5i", "6i", "7i", "8i", "9i", "PW", "GW", "SW", "LW",
    ] {
        let expected =
            export::head_vertices(&package.join("Variants").join(format!("{name}_R.usdc")))?;
        replace_club(&input, &target, name)?;
        let actual = export::head_vertices(&target)?;
        assert_eq!(actual.len(), expected.len());
        let max = actual
            .iter()
            .zip(expected)
            .map(|(a, b)| a.distance(b))
            .fold(0., f64::max);
        assert!(max < 1e-6, "{name} maximum vertex distance {max}");
    }
    let model = root.join("character.usdc");
    make_character(&model, "blue", false)?;
    let (body, world) = export::read_body(&package.join("Variants/s00_0.usdc"))?;
    let output = root.join("animated/variant.usdc");
    export::write(
        &output,
        &model,
        &target,
        240.,
        &body[..5],
        &world[..5],
        &[V::Y; 5],
        &[M::IDENTITY; 5],
    )?;
    let stage = usdcat(&output, Some("/Golfer/Skeleton,/Equipment/Head"))?;
    assert!(stage.contains("skel:animationSource"));
    let (decoded, axes) = export::read_body(&output)?;
    assert_eq!(decoded.len(), 5);
    for i in 0..5 {
        for j in 0..21 {
            assert!(decoded[i][j].abs_diff_eq(body[i][j], 2e-6));
            assert!(axes[i][j].abs_diff_eq(world[i][j], 2e-6));
        }
    }
    Ok(())
}
