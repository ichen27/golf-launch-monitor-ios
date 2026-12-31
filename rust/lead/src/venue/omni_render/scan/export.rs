//! Standalone FBX rest-pose extraction for the licensed visual comparison.
//! The source, textures, and exported arrays stay outside the repository.
use super::{Result, V};
use crate::npz::Writer;
use std::path::Path;

const NAMES: [&str; 20] = [
    "Pelvis",
    "Spine",
    "Spine1",
    "Spine2",
    "Neck",
    "Head",
    "L_Clavicle",
    "L_UpperArm",
    "L_Forearm",
    "L_Hand",
    "L_Thigh",
    "L_Calf",
    "L_Foot",
    "R_Clavicle",
    "R_UpperArm",
    "R_Forearm",
    "R_Hand",
    "R_Thigh",
    "R_Calf",
    "R_Foot",
];
type Weights = [f64; NAMES.len()];

fn slot(name: &str) -> Result<usize> {
    let mut mapped = name.replace("Toe0", "Foot");
    if ["Bn_", "Be_", "PtCns_"].iter().any(|k| name.starts_with(k)) {
        mapped = "Head".into();
    } else if let Some((side, bone)) = name.split_once('_') {
        if ["Thumb", "Index", "Middle", "Ring", "Pinky"]
            .iter()
            .any(|k| bone.starts_with(k))
        {
            mapped = format!("{side}_Hand");
        }
    }
    NAMES
        .iter()
        .position(|k| *k == mapped)
        .ok_or_else(|| format!("unsupported skin group {name}").into())
}

fn world(matrix: &ufbx::Matrix, p: ufbx::Vec3) -> Result<V> {
    let q = ufbx::transform_position(matrix, p);
    let value = V::new(q.x, q.y, q.z);
    if !value.is_finite() {
        return Err("nonfinite world position in FBX".into());
    }
    Ok(value)
}

fn joints(scene: &ufbx::Scene) -> Result<[V; NAMES.len()]> {
    let mut points = [V::ZERO; NAMES.len()];
    for (name, p) in NAMES.iter().zip(&mut points) {
        let mut bone = scene
            .nodes
            .iter()
            .filter(|n| n.element.name.as_ref() == *name && n.bone.is_some());
        let node = bone
            .next()
            .ok_or_else(|| format!("missing skeleton joint {name}"))?;
        if bone.next().is_some() {
            return Err(format!("multiple skeletons contain {name}").into());
        }
        *p = world(&node.node_to_world, ufbx::Vec3::default())?;
    }
    let height = points[slot("Head")?].z;
    if !(1.45 < height && height < 1.85) {
        return Err(format!("expected standing Z-up rest pose in metres, head z={height}").into());
    }
    Ok(points)
}

fn skin(mesh: &ufbx::Mesh) -> Result<Vec<Weights>> {
    let mut weights = vec![[0.; NAMES.len()]; mesh.num_vertices];
    for skin in &mesh.skin_deformers {
        for cluster in &skin.clusters {
            let bone = cluster.bone_node.as_ref().ok_or("missing cluster bone")?;
            let j = slot(bone.element.name.as_ref())?;
            for (&v, &w) in cluster.vertices.iter().zip(cluster.weights.iter()) {
                if !w.is_finite() || w < 0. {
                    return Err("invalid weight in FBX".into());
                }
                weights.get_mut(v as usize).ok_or("invalid skin vertex")?[j] += w;
            }
        }
    }
    for row in &mut weights {
        let sum = row.iter().sum::<f64>();
        if sum <= 0. || !sum.is_finite() {
            return Err("missing skin weights on mesh".into());
        }
        for w in row {
            *w /= sum;
        }
    }
    Ok(weights)
}

#[derive(Default)]
struct RestMesh {
    points: Vec<V>,
    weights: Vec<Weights>,
    faces: Vec<[usize; 3]>,
    uv: Vec<[[f32; 2]; 3]>,
}
impl RestMesh {
    fn append(&mut self, node: &ufbx::Node, mesh: &ufbx::Mesh) -> Result<()> {
        if !mesh.vertex_uv.exists {
            return Err("expected face-varying UV map".into());
        }
        let start = self.points.len();
        self.weights.extend(skin(mesh)?);
        for &v in mesh.vertices.iter() {
            self.points.push(world(&node.geometry_to_world, v)?);
        }
        let mut indices = Vec::new();
        for &face in mesh.faces.iter() {
            let n = ufbx::triangulate_face_vec(&mut indices, mesh, face) as usize;
            for tri in indices[..n * 3].as_chunks::<3>().0 {
                let mut ids = [0; 3];
                let mut uv = [[0.; 2]; 3];
                for (i, &index) in tri.iter().enumerate() {
                    let k = index as usize;
                    let id = *mesh.vertex_indices.get(k).ok_or("invalid face corner")? as usize;
                    if id >= mesh.num_vertices {
                        return Err("FBX vertex index out of bounds".into());
                    }
                    ids[i] = start + id;
                    let uv_id = *mesh
                        .vertex_uv
                        .indices
                        .get(k)
                        .ok_or("missing face corner UV")?;
                    let t = mesh
                        .vertex_uv
                        .values
                        .get(uv_id as usize)
                        .ok_or("missing UV coordinate")?;
                    uv[i] = [t.x as f32, t.y as f32];
                    if !uv[i].iter().all(|v| v.is_finite()) {
                        return Err("nonfinite UV in FBX".into());
                    }
                }
                self.faces.push(ids);
                self.uv.push(uv);
            }
        }
        Ok(())
    }
    fn save(mut self, joints: &[V; NAMES.len()], path: &Path) -> Result<(usize, usize)> {
        // Remove hand triangles distal to each cuff and fold proximal hand
        // influence into the forearm. Retain per-corner atlas coordinates.
        let mut keep = vec![true; self.points.len()];
        for side in ["L", "R"] {
            let a = slot(&format!("{side}_Forearm"))?;
            let h = slot(&format!("{side}_Hand"))?;
            let axis = (joints[h] - joints[a])
                .try_normalize()
                .ok_or("collapsed forearm")?;
            for ((valid, &p), w) in keep.iter_mut().zip(&self.points).zip(&mut self.weights) {
                if (p - joints[h]).dot(axis) > -0.003 && w[h] + w[a] > 0.5 {
                    *valid = false;
                }
                w[a] += w[h];
                w[h] = 0.;
            }
        }
        let mut used = vec![false; self.points.len()];
        let mut corners = Vec::new();
        let mut st = Vec::new();
        for (face, uv) in self.faces.into_iter().zip(self.uv) {
            if face.iter().all(|&k| keep[k]) {
                for id in face {
                    used[id] = true;
                    corners.push(id);
                }
                st.extend(uv);
            }
        }
        if corners.is_empty() {
            return Err("no complete skin triangles after wrist trim".into());
        }
        let mut compact = vec![0i32; used.len()];
        let mut rest = Vec::new();
        let mut weights = Vec::new();
        for (id, used) in used.into_iter().enumerate() {
            if !used {
                continue;
            }
            compact[id] = i32::try_from(rest.len())?;
            rest.push(self.points[id].to_array());
            weights.push(self.weights[id].map(|x| x as f32));
        }
        let triangles = corners.into_iter().map(|i| compact[i]).collect::<Vec<_>>();
        let n = triangles.len() / 3;
        let mut out = Writer::create(path)?;
        out.rows("rest", &rest)?;
        out.int32_array("triangles", &[n, 3], &triangles)?;
        out.rows_f32("st", &st)?;
        out.rows("joints", &joints.map(|v| v.to_array()))?;
        out.strings("names", &NAMES.map(str::to_owned))?;
        out.rows_f32("weights", &weights)?;
        out.finish()?;
        Ok((rest.len(), n))
    }
}

pub fn export(path: &Path, output: &Path) -> Result<(usize, usize)> {
    let opts = ufbx::LoadOpts {
        target_axes: ufbx::axes_right_handed_z_up(),
        target_unit_meters: 1.,
        file_format: ufbx::FileFormat::Fbx,
        ignore_animation: true,
        ignore_embedded: true,
        load_external_files: false,
        ..Default::default()
    };
    let scene = ufbx::load_file(path.to_str().ok_or("FBX path must be UTF-8")?, opts)
        .map_err(|err| format!("FBX import failed: {} {}", err.description, err.info()))?;
    let joints = joints(&scene)?;
    let mut data = RestMesh::default();
    for node in &scene.nodes {
        if let Some(mesh) = &node.mesh {
            data.append(node, mesh)?;
        }
    }
    data.save(&joints, output)
}

pub fn run(args: &[String]) -> Result<()> {
    let [fbx, output] = args else {
        return Err("usage: lead omni-scan-export SOURCE.fbx NEW_RIG.npz".into());
    };
    let (vertices, faces) = export(Path::new(fbx), Path::new(output))?;
    println!("Exported {vertices} vertices and {faces} faces");
    Ok(())
}

#[cfg(test)]
mod tests;
