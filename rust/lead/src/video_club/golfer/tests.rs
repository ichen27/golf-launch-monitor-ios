use super::*;
use crate::local::geometry::{numbers, prims};
#[test]
fn length_changes_preserve_radius_and_guide_faces_are_not_visible() -> Result<()> {
    let a = 0.2 * V::Y;
    let start = V::new(1., 0., 2.);
    for d in [2. * V::X, -2. * V::X, 2. * V::Z] {
        let map = anatomy::straighten(a, a + V::X, start, start + d, 0.1)?;
        assert!(map(a).abs_diff_eq(start, 1e-9));
        assert!(map(a + V::X).abs_diff_eq(start + d, 1e-9));
        let normal = map(a + V::new(0.5, 0., 1.)) - start - 0.5 * d;
        assert!((normal.length() - 0.1).abs() < 1e-9 && normal.dot(d).abs() < 1e-9);
    }
    assert!(anatomy::straighten(a, a, start, start + V::Z, 0.1).is_err());
    let m=anatomy::obj("v 0 0 0\nv 0 1 0\nv 1 0 0\nvt .2 .1\nvt .8 .5\ng body\nf 1/2 2/1 3/1\ng joint-elbow\nf 1/1 3/1 2/1\n",true)?;
    assert_eq!(m.faces, [vec![0, 1, 2]]);
    assert_eq!(m.uv[0], [[0.8, 0.5], [0.2, 0.1], [0.2, 0.1]]);
    assert_eq!(m.guides["elbow"], [0, 2, 1]);
    assert!(anatomy::obj("v 0 0 0\nf 1/1 2/1 3/1", true).is_err());
    Ok(())
}
#[test]
fn unverified_assets_fail_before_creating_output() -> Result<()> {
    let root = tempfile::tempdir().map_err(error)?;
    let folder = root.path().join("out");
    let pack = root.path().join("pack.zip");
    fs::write(&pack, b"unreviewed").map_err(error)?;
    assert!(build(root.path(), &pack, &folder)
        .unwrap_err()
        .contains("asset pack"));
    for name in ["blue", "coral", "pine"] {
        fs::write(root.path().join(format!("{name}.png")), b"altered").map_err(error)?;
    }
    assert!(build(root.path(), root.path(), &folder)
        .unwrap_err()
        .contains("skin texture"));
    assert!(!folder.exists());
    Ok(())
}
#[test]
fn planted_feet_and_rigid_sockets_both_sides() -> Result<()> {
    for lefty in [false, true] {
        let (body, world, center, axes) = address(&[-0.835 * V::Z], lefty)?;
        assert!(world.iter().all(|w| (w.determinant() - 1.).abs() < 1e-7));
        for (i, w) in assets::wrist_offsets(lefty).into_iter().enumerate() {
            assert!((body[15 + 4 * i].y - 0.07).abs() < 1e-7);
            assert!(body[8 + 4 * i].abs_diff_eq(center + axes * w, 1e-7));
        }
    }
    Ok(())
}
#[test]
fn all_outfits_have_unit_normals_sorted_weights_and_matching_cuffs() -> Result<()> {
    for look in ["blue", "coral", "pine"] {
        for lefty in [false, true] {
            let src = stage(look, lefty, Parts::new())?;
            let nodes = prims(&src)?;
            let sk = nodes
                .iter()
                .find(|p| p.kind == "Skeleton")
                .ok_or("skeleton")?;
            rig::bind::rest(sk)?;
            assert!(nodes.iter().any(|p| p.path == "/Golfer/White"));
            for mesh in nodes.iter().filter(|p| p.kind == "Mesh") {
                let normals = numbers::<f64>(mesh.get("normals")?)?;
                let vertices = numbers::<f64>(mesh.get("points")?)?;
                assert_eq!(vertices.len(), normals.len());
                for normal in normals.as_chunks::<3>().0 {
                    assert!((V::from_array(*normal).length() - 1.).abs() < 1e-6)
                }
                for b in mesh.skin(vertices.len() / 3)? {
                    assert!(
                        b.weights[0] >= b.weights[1]
                            && (b.weights.iter().sum::<f64>() - 1.).abs() < 1e-6
                    );
                    if mesh.path == "/Golfer/White" {
                        assert_eq!(b.ids, [if lefty { 11 } else { 7 }; 2]);
                    }
                }
            }
        }
    }
    Ok(())
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "private pinned graphic package and reference OpenUSD models"]
fn archived_golfers() -> Result<()> {
    use crate::local::geometry::flatten;
    let (_, labels) = rig::pose::archive()?;
    let root = labels.with_file_name("dimple-detail-1218").join("golfer");
    let source = root.join("assets-src");
    let pack = root.join("official.zip");
    let maps = root.join("assets");
    let tmp = tempfile::tempdir().map_err(error)?;
    let out = tmp.path().join("assets");
    sources::verify(&source, &maps)?;
    build(&source, &pack, &out)?;
    examples(&out, &root.join("pack/sources/grasp.npz"))?;
    for look in ["blue", "coral", "pine"] {
        for side in ["R", "L"] {
            let name = format!("{look}_{side}.usdc");
            let reference = flatten(&maps.join(&name))?;
            let rebuilt = flatten(&out.join(&name))?;
            let posed = flatten(&tmp.path().join("examples").join(&name))?;
            assert!(posed.contains("SkelAnimation"));
            let albedo = |layer: &str| -> Result<V> {
                let nodes = prims(layer)?;
                let shader = nodes
                    .iter()
                    .find(|p| p.path == "/Equipment/Looks/Skin/Surface")
                    .ok_or("missing trail hand")?;
                Ok(V::from_array(crate::local::geometry::vector(
                    shader.get("inputs:diffuseColor")?,
                )?))
            };
            let shared = albedo(&flatten(&out.join(format!("7i_{side}.usdc")))?)?;
            let hand = albedo(&posed)?;
            if look == "coral" {
                assert!(hand.abs_diff_eq(V::new(0.16137, 0.05684, 0.02547), 1e-5));
                assert!(!shared.abs_diff_eq(hand, 1e-4));
            } else {
                assert_eq!(hand, shared);
            }
            let actual = prims(&rebuilt)?;
            let expected = prims(&reference)?;
            let meshes = |p: &&crate::local::geometry::Prim<'_>| p.kind == "Mesh";
            assert_eq!(
                actual.iter().filter(meshes).count(),
                expected.iter().filter(meshes).count()
            );
            for prev in expected.iter().filter(meshes) {
                let new = actual
                    .iter()
                    .find(|m| m.path == prev.path)
                    .ok_or("missing mesh")?;
                for k in [
                    "faceVertexCounts",
                    "faceVertexIndices",
                    "primvars:skel:jointIndices",
                ] {
                    assert_eq!(
                        numbers::<usize>(prev.get(k)?)?,
                        numbers::<usize>(new.get(k)?)?,
                        "{name} {} {k}",
                        prev.path
                    )
                }
                for k in [
                    "points",
                    "normals",
                    "primvars:skel:jointWeights",
                    "primvars:st",
                ] {
                    if k == "primvars:st" && !prev.fields.contains_key(k) {
                        continue;
                    }
                    let a = numbers::<f64>(prev.get(k)?)?;
                    let b = numbers::<f64>(new.get(k)?)?;
                    assert_eq!(a.len(), b.len());
                    let err = a
                        .iter()
                        .zip(&b)
                        .map(|(u, v)| (u - v).abs())
                        .fold(0., f64::max);
                    assert!(err < 2e-6, "{name} {} {k} {err}", prev.path);
                }
            }
            eprintln!(
                "checked {name}, {} meshes",
                actual.iter().filter(meshes).count()
            );
        }
    }
    Ok(())
}
