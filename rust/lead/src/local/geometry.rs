//! Geometry subset of the reviewed four-venue package. Native usdcat resolves
//! references, sublayers, active opinions and time samples before this reader
//! sees a layer. Asset validation belongs to the pilot before composition.
use super::Result;
use crate::motion::{self, Body, Pose};
use glam::{DMat4, DQuat, DVec3, Vec3};
use std::{
    collections::BTreeMap,
    f64::consts::{FRAC_PI_2, PI, TAU},
    path::Path,
    process::Command,
};

const PLAYER: &str = "/World/PlayerClip";
const EQUIPMENT: &str = "/World/PlayerClip/Equipment";
const BALL: &str = "/World/ShotBall";
type Geometry = (Vec<[f32; 3]>, Vec<u32>);

pub enum Kind {
    Venue(DMat4),
    Ball,
    Tool,
    Skinned(Vec<Binding>),
}
pub struct Binding {
    pub ids: [usize; 2],
    pub weights: [f64; 2],
}
pub struct Mesh {
    pub points: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
    pub color: Vec3,
    pub tag: u8,
    pub kind: Kind,
}

pub struct World {
    pub models: Vec<Mesh>,
    pub mount: DMat4,
    bind_inverse: [DMat4; 21],
    keys: Vec<Body>,
}

pub fn numbers<T: std::str::FromStr>(data: &str) -> Result<Vec<T>> {
    data.trim_end_matches(" (")
        .split([',', '[', ']', '(', ')', ' '])
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.parse()
                .map_err(|_| "invalid USD numeric value".to_string())
        })
        .collect()
}
pub fn vector<const N: usize>(data: &str) -> Result<[f64; N]> {
    let v = numbers::<f64>(data)?;
    if !v.iter().all(|x| x.is_finite()) {
        return Err("nonfinite USD vector".into());
    }
    v.try_into().map_err(|_| format!("expected {N} USD values"))
}
pub fn quat(data: &str) -> Result<DQuat> {
    let [w, x, y, z] = vector(data)?;
    let q = DQuat::from_xyzw(x, y, z, w);
    if (q.length() - 1.).abs() > 1e-4 {
        return Err("invalid USD rotation".into());
    }
    Ok(q.normalize())
}

pub struct Prim<'a> {
    pub path: String,
    pub kind: &'a str,
    pub fields: BTreeMap<&'a str, &'a str>,
    pub samples: BTreeMap<&'a str, &'a str>,
    pub parent: Option<usize>,
}

impl<'a> Prim<'a> {
    pub fn get(&self, key: &str) -> Result<&'a str> {
        self.fields
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing {key} on {}", self.path))
    }

    pub fn transform(&self) -> Result<DMat4> {
        let mut m = DMat4::IDENTITY;
        if let Some(order) = self.fields.get("xformOpOrder") {
            for op in order.split('"').skip(1).step_by(2) {
                let value = self.get(op)?;
                m *= match op {
                    "xformOp:transform" => DMat4::from_cols_array(&vector(value)?),
                    "xformOp:translate" => {
                        DMat4::from_translation(DVec3::from_array(vector(value)?))
                    }
                    "xformOp:scale" => DMat4::from_scale(DVec3::from_array(vector(value)?)),
                    "xformOp:orient" => DMat4::from_quat(quat(value)?),
                    "xformOp:rotateZ" => {
                        DMat4::from_rotation_z(vector::<1>(value)?[0].to_radians())
                    }
                    _ => return Err(format!("unsupported transform {op} on {}", self.path)),
                };
            }
        }
        Ok(m)
    }

    pub fn shape(&self) -> Result<Geometry> {
        let size = |key| -> Result<f64> {
            let [x] = vector(self.get(key)?)?;
            if x <= 0. {
                return Err("invalid primitive size".into());
            }
            Ok(x)
        };
        match self.kind {
            "Mesh" => {
                let flat = numbers::<f32>(self.get("points")?)?;
                let (points, tail) = flat.as_chunks::<3>();
                if !tail.is_empty() || flat.iter().any(|v| !v.is_finite()) {
                    return Err("invalid USD points".into());
                }
                let counts = numbers(self.get("faceVertexCounts")?)?;
                let ids = numbers(self.get("faceVertexIndices")?)?;
                Ok((points.to_vec(), triangulate(&counts, &ids, points.len())?))
            }
            "Cube" => {
                let side = size("size")? as f32;
                let points = (0..8)
                    .map(|i| {
                        std::array::from_fn(|bit| {
                            if i & (1 << bit) == 0 {
                                -0.5 * side
                            } else {
                                0.5 * side
                            }
                        })
                    })
                    .collect();
                let faces = [
                    [0, 1, 3, 2],
                    [4, 5, 7, 6],
                    [0, 2, 6, 4],
                    [1, 3, 7, 5],
                    [0, 1, 5, 4],
                    [2, 3, 7, 6],
                ];
                Ok((
                    points,
                    faces
                        .into_iter()
                        .flat_map(|[a, b, c, d]| [a, b, c, a, c, d])
                        .collect(),
                ))
            }
            "Sphere" | "Cylinder" => {
                let radius = size("radius")?;
                let sphere = self.kind == "Sphere";
                let rows = if sphere { 17 } else { 4 };
                let height = if sphere { 0. } else { size("height")? };
                let axis = self.fields.get("axis").copied().unwrap_or("\"Z\"");
                let mut points = vec![];
                let mut indices = vec![];
                for i in 0..rows {
                    let (r, z) = if sphere {
                        let (s, c) = (-FRAC_PI_2 + PI * i as f64 / 16.).sin_cos();
                        (radius * c, radius * s)
                    } else {
                        (
                            if i == 0 || i == 3 { 0. } else { radius },
                            if i < 2 { -height / 2. } else { height / 2. },
                        )
                    };
                    for j in 0..=24 {
                        let (s, c) = (TAU * j as f64 / 24.).sin_cos();
                        let (x, y) = (r * c, r * s);
                        let xyz = match axis {
                            "\"X\"" => [z, x, y],
                            "\"Y\"" => [y, z, x],
                            "\"Z\"" => [x, y, z],
                            _ => return Err("unknown cylinder axis".into()),
                        };
                        points.push(xyz.map(|p| p as f32));
                        if i + 1 < rows && j < 24 {
                            let k = i * 25 + j;
                            indices.extend([k, k + 1, k + 25, k + 25, k + 1, k + 26]);
                        }
                    }
                }
                Ok((points, indices))
            }
            _ => Err("unsupported primitive".into()),
        }
    }

    pub fn skin(&self, n: usize) -> Result<Vec<Binding>> {
        if DMat4::from_cols_array(&vector(self.get("primvars:skel:geomBindTransform")?)?)
            != DMat4::IDENTITY
        {
            return Err("unexpected geometry bind transform".into());
        }
        let ids = numbers::<usize>(self.get("primvars:skel:jointIndices")?)?;
        let weights = numbers::<f32>(self.get("primvars:skel:jointWeights")?)?;
        if ids.len() != 2 * n
            || weights.len() != 2 * n
            || ids.iter().any(|&x| x >= 21)
            || weights.iter().any(|x| !(0.0..=1.0).contains(x))
        {
            return Err("invalid skin influences".into());
        }
        Ok(ids
            .as_chunks::<2>()
            .0
            .iter()
            .zip(weights.as_chunks::<2>().0)
            .map(|(&ids, &w)| Binding {
                ids,
                weights: w.map(f64::from),
            })
            .collect())
    }
}

fn triangulate(counts: &[usize], ids: &[u32], n: usize) -> Result<Vec<u32>> {
    if counts.is_empty()
        || counts.iter().any(|&v| v < 3)
        || counts.iter().try_fold(0usize, |a, b| a.checked_add(*b)) != Some(ids.len())
        || ids.iter().any(|&i| i as usize >= n)
    {
        return Err("invalid polygon sizes or vertex indices".into());
    }
    // Preserve draw order of the reference's vectorized triangle fans.
    let mut out = vec![];
    for i in 2..*counts.iter().max().unwrap() {
        let mut start = 0;
        for &count in counts {
            if i < count {
                out.extend([ids[start], ids[start + i - 1], ids[start + i]]);
            }
            start += count;
        }
    }
    Ok(out)
}

pub fn prims(flat: &str) -> Result<Vec<Prim<'_>>> {
    let mut nodes = Vec::<Prim>::new();
    let mut stack = Vec::<usize>::new();
    // Native usdcat writes each primitive definition at four spaces per
    // level and each authored array on a single line. Read only this form.
    let mut remaining = flat;
    while let Some((line, next)) = remaining
        .split_once('\n')
        .or_else(|| (!remaining.is_empty()).then_some((remaining, "")))
    {
        remaining = next;
        let s = line.trim_start();
        if let Some(def) = s.strip_prefix("def ") {
            let depth = (line.len() - s.len()) / 4;
            if depth > stack.len() {
                return Err("missing USD parent".into());
            }
            stack.truncate(depth);
            let parent = stack.last().copied();
            let mut tokens = def.split('"');
            let kind = tokens.next().unwrap().trim();
            let name = tokens.next().ok_or("missing USD name")?;
            let path = format!("{}/{}", parent.map_or("", |p| nodes[p].path.as_str()), name);
            stack.push(nodes.len());
            nodes.push(Prim {
                path,
                kind,
                parent,
                fields: BTreeMap::new(),
                samples: BTreeMap::new(),
            });
        } else if let Some(node) = nodes.last_mut() {
            if let Some((k, v)) = s.split_once(" = ") {
                if let Some(key) = k.split_whitespace().last() {
                    node.fields.insert(key, v);
                    if v == "{" && key.ends_with(".timeSamples") {
                        let (values, rest) = remaining
                            .split_once('}')
                            .ok_or("unterminated USD time samples")?;
                        node.samples.insert(key, values);
                        remaining = rest;
                    }
                }
            }
        }
    }
    Ok(nodes)
}

pub fn flatten(stage: &Path) -> Result<String> {
    let output = Command::new("/usr/bin/usdcat")
        .arg("--flatten")
        .arg(stage.canonicalize().map_err(|e| e.to_string())?)
        .output()
        .map_err(|e| format!("native USD reader failed: {e}"))?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err(format!(
            "USD composition failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}

impl World {
    pub fn parse(flat: &str) -> Result<Self> {
        let nodes = prims(flat)?;
        let mut colors = BTreeMap::new();
        for node in &nodes {
            if let (Some(name), Some(data)) = (
                node.path.strip_suffix("/Surface"),
                node.fields.get("inputs:diffuseColor"),
            ) {
                colors.insert(name, DVec3::from_array(vector(data)?).as_vec3());
            }
        }
        let mut models = Vec::new();
        let mut mount = None;
        let mut binds = None;
        for node in &nodes {
            if node.path == PLAYER {
                mount = Some(node.transform()?);
            }
            if node.kind == "Skeleton" {
                let values = vector::<336>(node.get("bindTransforms")?)?;
                let mut table = [DMat4::IDENTITY; 21];
                for (m, v) in table.iter_mut().zip(values.as_chunks::<16>().0) {
                    *m = DMat4::from_cols_array(v).inverse();
                    if !m.is_finite() {
                        return Err("singular bind pose".into());
                    }
                }
                binds = Some(table);
            }
            if !matches!(node.kind, "Mesh" | "Sphere" | "Cube" | "Cylinder") {
                continue;
            }
            let (points, indices) = node.shape()?;
            let kind = if node.path == BALL {
                Kind::Ball
            } else if node.path.starts_with(EQUIPMENT) {
                Kind::Tool
            } else if node.path.starts_with(PLAYER) {
                Kind::Skinned(node.skin(points.len())?)
            } else {
                let mut p = Some(node);
                let mut model = DMat4::IDENTITY;
                let mut hidden = false;
                while let Some(parent) = p {
                    hidden |= parent.fields.get("visibility") == Some(&"\"invisible\"");
                    model = parent.transform()? * model;
                    p = parent.parent.map(|i| &nodes[i]);
                }
                if hidden {
                    continue;
                }
                Kind::Venue(model)
            };
            let tag = if node.path == BALL {
                1
            } else if node.path.contains("/Equipment/Head/") {
                2
            } else {
                0
            };
            let material = node
                .fields
                .get("material:binding")
                .and_then(|s| colors.get(s.trim_matches(['<', '>'])));
            let color = if let Some(&color) = material {
                color
            } else if let Some(rgb) = node.fields.get("primvars:displayColor") {
                let v = numbers::<f32>(rgb)?;
                Vec3::from_slice(v.get(..3).ok_or("missing display color")?)
            } else {
                Vec3::splat(0.35)
            };
            models.push(Mesh {
                points,
                indices,
                color,
                tag,
                kind,
            });
        }
        if models.iter().filter(|m| m.tag == 1).count() != 1
            || !models.iter().any(|m| m.tag == 2)
            || !models.iter().any(|m| matches!(m.kind, Kind::Venue(_)))
            || models
                .iter()
                .filter(|m| matches!(m.kind, Kind::Skinned(_)))
                .count()
                != 10
        {
            return Err("missing Lead venue, ball, head or skinned meshes".into());
        }
        Ok(Self {
            models,
            mount: mount.ok_or("missing player mount")?,
            bind_inverse: binds.ok_or("missing skeleton")?,
            keys: motion::read_body(flat)?,
        })
    }

    pub fn skin(&self, tick: f64) -> Result<[DMat4; 21]> {
        if !(310.0..=350.0).contains(&tick) {
            return Err("outside pilot animation keys".into());
        }
        let lo = ((tick - 310.).floor() as usize).min(self.keys.len() - 2);
        let u = tick - 310. - lo as f64;
        let joints = motion::fk(&std::array::from_fn(|i| {
            let (a, b) = (self.keys[lo][i], self.keys[lo + 1][i]);
            Pose {
                p: a.p.lerp(b.p, u),
                q: a.q.slerp(b.q, u),
            }
        }));
        Ok(std::array::from_fn(|i| {
            DMat4::from_rotation_translation(joints[i].q, joints[i].p) * self.bind_inverse[i]
        }))
    }
}

pub fn deform(model: &Mesh, skin: &[DMat4; 21], dst: &mut Vec<[f32; 3]>) {
    let Kind::Skinned(influences) = &model.kind else {
        return;
    };
    dst.clear();
    dst.extend(model.points.iter().zip(influences).map(|(&point, v)| {
        let p = Vec3::from_array(point).as_dvec3();
        let a = skin[v.ids[0]].transform_point3(p) * v.weights[0];
        let b = skin[v.ids[1]].transform_point3(p) * v.weights[1];
        (a + b).as_vec3().to_array()
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn polygons_and_shape_bounds() -> Result<()> {
        assert_eq!(
            triangulate(&[4, 3], &[0, 1, 2, 3, 4, 5, 6], 7)?,
            [0, 1, 2, 4, 5, 6, 0, 2, 3]
        );
        assert!(triangulate(&[4], &[0, 1, 2], 3).is_err());
        assert!(triangulate(&[3], &[0, 1, 3], 3).is_err());
        let nodes=prims("def Cylinder \"Peg\"\n{\n    double radius = 2\n    double height = 6\n    uniform token axis = \"X\"\n}")?;
        let (xyz, ids) = nodes[0].shape()?;
        assert_eq!(xyz.len(), 100);
        assert_eq!(xyz[25], [-3., 2., 0.]);
        assert_eq!(ids.len(), 432);
        Ok(())
    }
}
