//! Three private review outfits on the 21-joint Y-up rig. Base shapes,
//! weights, eyes and UV maps are accepted only at their pinned hashes.
use super::*;
use std::collections::BTreeMap;
mod anatomy;
mod clothes;
mod sources;
type Bind = (usize, usize, f64);
type Parts = BTreeMap<&'static str, Part>;
#[derive(Clone, Default)]
struct Part {
    points: Vec<V>,
    faces: Vec<Vec<usize>>,
    bind: Vec<Bind>,
    uv: Vec<[f64; 2]>,
}
impl Part {
    fn publish(self, name: &'static str, src: &mut String, paints: &[assets::Paint]) -> Result<()> {
        let mut kept = vec![false; self.points.len()];
        for &index in self.faces.iter().flatten() {
            *kept.get_mut(index).ok_or("invalid surface index")? = true;
        }
        if self.bind.len() != kept.len() || self.faces.is_empty() {
            return Err("missing skin bindings".into());
        }
        let mut remap = vec![0; kept.len()];
        let mut points = vec![];
        let mut ids = vec![];
        let mut weights = vec![];
        for (i, used) in kept.into_iter().enumerate() {
            if !used {
                continue;
            }
            remap[i] = points.len();
            points.push(self.points[i]);
            let (a, b, mix) = self.bind[i];
            if a >= 21 || b >= 21 || !(0.0..=1.0).contains(&mix) {
                return Err("invalid joint weights".into());
            }
            let (a, b, mix) = if mix > 0.5 {
                (b, a, 1. - mix)
            } else {
                (a, b, mix)
            };
            ids.extend([a, b]);
            weights.extend([(1. - mix) as f32, mix as f32]);
        }
        let mut faces = self.faces;
        for idx in faces.iter_mut().flatten() {
            *idx = remap[*idx];
        }
        let mut mesh = assets::Mesh::new(name, points, faces, name);
        let mut normals = vec![V::ZERO; mesh.points.len()];
        for face in &mesh.faces {
            let a = face[0];
            for pair in face[1..].windows(2) {
                let (b, c) = (pair[0], pair[1]);
                let n = (mesh.points[b] - mesh.points[a]).cross(mesh.points[c] - mesh.points[a]);
                for id in [a, b, c] {
                    normals[id] += n;
                }
            }
        }
        mesh.normals = normals
            .into_iter()
            .map(|n| n / n.length().max(1e-10))
            .collect();
        let mut attrs = format!(
            r#"        matrix4d primvars:skel:geomBindTransform = ((1,0,0,0),(0,1,0,0),(0,0,1,0),(0,0,0,1))
        int[] primvars:skel:jointIndices = {ids:?} (
            elementSize = 2
            interpolation = "vertex"
        )
        float[] primvars:skel:jointWeights = {weights:?} (
            elementSize = 2
            interpolation = "vertex"
        )
        rel skel:skeleton = </Golfer/Skeleton>
"#
        );
        if !self.uv.is_empty() {
            if self.uv.len() != mesh.faces.iter().map(Vec::len).sum::<usize>() {
                return Err("invalid face-varying texture coordinates".into());
            }
            let coords = self
                .uv
                .into_iter()
                .map(|[u, v]| format!("({u},{v})"))
                .collect::<Vec<_>>()
                .join(",");
            attrs.push_str(&format!("        texCoord2f[] primvars:st = [{coords}] (\n            interpolation = \"faceVarying\"\n        )\n"));
        }
        mesh.emit(src, "Golfer", paints, Some(&attrs));
        Ok(())
    }
}
fn stage(look: &str, lefty: bool, mut skin: Parts) -> Result<String> {
    let mut paints = clothes::palette(look);
    skin.extend(clothes::make(look, lefty));
    paints.retain(|p| skin.contains_key(p.0));
    let scale = if look == "coral" {
        [1.24, 1.18, 1.10]
    } else {
        [1., 0.93, 0.83]
    };
    let mut src = assets::layer_with_maps(
        "Golfer",
        "SkelRoot",
        &paints,
        &[
            ("Skin", &format!("{look}.png"), scale),
            ("Iris", "eyes.png", [1.; 3]),
        ],
    );
    assets::character::skeleton(&mut src);
    for (name, part) in skin {
        part.publish(name, &mut src, &paints)?;
    }
    src.push_str("}\n");
    Ok(src)
}
pub fn build(source: &Path, pack: &Path, folder: &Path) -> Result<()> {
    let sources = sources::verify(source, pack)?;
    fs::create_dir_all(folder).map_err(error)?;
    fs::copy(
        sources.data.join("eyes/materials/brown_eye.png"),
        folder.join("eyes.png"),
    )
    .map_err(error)?;
    for (look, bytes) in sources.maps {
        fs::write(folder.join(format!("{look}.png")), bytes).map_err(error)?;
        let skin = anatomy::fit(&sources.data, look)?;
        for (side, lefty) in [("R", false), ("L", true)] {
            export::save(
                &folder.join(format!("{look}_{side}.usdc")),
                &stage(look, lefty, skin.clone())?,
            )?;
        }
    }
    Ok(())
}
/// Address examples use a fitted 7-iron and two-link IK, with no recorded motion.
pub fn address(head: &[V], lefty: bool) -> Result<(Body, World, V, M)> {
    let dir = if lefty { -1. } else { 1. };
    let root = V::new(0., 0.907, 0.);
    let mut world = [M::IDENTITY; 21];
    for (j, pitch) in [35f64, 44., 44., 49., 58.].into_iter().enumerate() {
        let tilt = if j == 0 { 0f64 } else { 10. * dir };
        world[j] = M::from_rotation_z(tilt.to_radians()) * M::from_rotation_x(pitch.to_radians());
    }
    world[5] = world[2];
    world[9] = world[2];
    let xyz = rig::positions(root, &world);
    let (s, c) = assets::spec("7i")?.lie_deg.to_radians().sin_cos();
    let axes = motion::axes(V::new(0., -s, c), dir * V::X, 0.)?;
    let sole = head
        .iter()
        .map(|&v| (axes * v).y)
        .reduce(f64::min)
        .ok_or("missing head")?;
    let center = V::new(0., 0.004 - sole, 0.438);
    let wrists = assets::wrist_offsets(lefty).map(|v| center + axes * v);
    for (i, sign) in [1., -1.].into_iter().enumerate() {
        let arm = 6 + 4 * i;
        let [up, lo, hinge] = rig::limb(
            &[xyz[arm]],
            &[V::new(sign * 0.207, 1., 0.275)],
            &[wrists[i]],
            rig::UPPER,
            rig::LOWER,
            &[-V::Z],
        )?[0];
        for (j, v) in [(arm, up), (arm + 1, lo)] {
            let x = sign * unit(v)?;
            let y = sign * hinge;
            world[j] = M::from_cols(x, y, x.cross(y));
        }
        world[arm + 2] = axes;
        let leg = 13 + 4 * i;
        let [up, lo, hinge] = rig::limb(
            &[xyz[leg]],
            &[V::new(0.167 * sign, 0.501, 0.22)],
            &[V::new(0.204 * sign, 0.07, 0.116)],
            rig::THIGH,
            rig::CALF,
            &[V::Z],
        )?[0];
        for (j, v) in [(leg, up), (leg + 1, lo)] {
            let x = -hinge;
            let y = -unit(v)?;
            world[j] = M::from_cols(x, y, x.cross(y));
        }
        world[leg + 2..leg + 4].fill(M::from_rotation_y((sign * 9.).to_radians()));
    }
    let body = rig::positions(root, &world);
    if [8, 12]
        .into_iter()
        .zip(wrists)
        .any(|(j, v)| (body[j] - v).abs().max_element() > 1e-6)
    {
        return Err("hand socket outside reach".into());
    }
    Ok((body, world, center, axes))
}
pub fn examples(folder: &Path, grasp: &Path) -> Result<()> {
    let out = folder
        .parent()
        .ok_or("missing asset parent")?
        .join("examples");
    fs::create_dir_all(&out).map_err(error)?;
    for (side, lefty) in [("R", false), ("L", true)] {
        let tool = folder.join(format!("7i_{side}.usdc"));
        assets::make_equipment(&tool, "7i", lefty, grasp)?;
        let (body, world, center, axes) = address(&export::head_vertices(&tool)?, lefty)?;
        for look in ["blue", "coral", "pine"] {
            let model = format!("{look}_{side}.usdc");
            export::write(
                &out.join(&model),
                &folder.join(&model),
                &tool,
                30.,
                &[body],
                &[world],
                &[center],
                &[axes],
            )?;
        }
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [source, pack, folder, tail @ ..] = args else {
        return Err("video-detail-golfer SOURCE PACK FOLDER [--grasp FILE]".into());
    };
    let opts = flags(tail, &["--grasp"])?;
    let folder = Path::new(folder);
    build(Path::new(source), Path::new(pack), folder)?;
    if let Some(file) = opts.get("--grasp") {
        examples(folder, Path::new(file))?
    }
    Ok(())
}
pub mod binding;
pub mod mannequin;
pub mod skeleton;
#[cfg(test)]
mod tests;
