//! Evaluate the local skeletal hierarchy at the shutter time, deform
//! two-influence meshes in body space, and recompute smooth vertex normals.
//! The referenced layer supplies the original materials and indexed UV seams.
use super::*;
use crate::{
    local::geometry::Binding,
    motion::{fk, read_body_range, Body as Key, Pose},
    venue::omni_stage::geometry::{transform, vertices},
};
use glam::DMat4;
use std::{array::from_fn, fmt::Write, path::PathBuf};

struct Patch {
    name: String,
    data: Vec<([V; 2], Binding)>,
    triangles: Vec<u32>,
}
pub(super) struct Player {
    pub club: Club,
    pub file: PathBuf,
    local: Vec<Key>,
    patches: Vec<Patch>,
}
impl Player {
    pub fn open(folder: &Path, id: &str) -> Result<Self> {
        if !valid_id(id) {
            return Err("invalid clip identifier".into());
        }
        let file = folder
            .join(format!("animated/{id}.usdc"))
            .canonicalize()
            .map_err(error)?;
        let club = Club::open(&file)?;
        let src = usdcat(&file, Some("/Golfer"))?;
        let nodes = prims(&src)?;
        let skel = nodes
            .iter()
            .find(|v| v.path == "/Golfer/Skeleton")
            .ok_or("missing skeleton")?;
        if skel.get("skel:animationSource")? != "</Golfer/ClubAnimation>" {
            return Err("missing skeleton animation".into());
        }
        let mut bind = rig::bind::rest(skel)?;
        for j in 1..21 {
            bind[j] += bind[PARENT[j]];
        }
        let local = read_body_range(&src, 0, club.track.len())?;
        let mut patches = vec![];
        for node in nodes
            .iter()
            .filter(|p| p.kind == "Mesh" && p.path.starts_with("/Golfer/"))
        {
            let name = node.path.trim_start_matches("/Golfer/");
            if !valid_id(name)
                || node.get("skel:skeleton")? != "</Golfer/Skeleton>"
                || node.get("material:binding")?.is_empty()
            {
                return Err("invalid authored skin or material".into());
            }
            let (points, triangles) = node.shape()?;
            let weights = node.skin(points.len())?;
            if points.is_empty()
                || weights
                    .iter()
                    .any(|w| (w.weights.iter().sum::<f64>() - 1.).abs() > 1e-5)
            {
                return Err("invalid skin weights".into());
            }
            let data = points
                .into_iter()
                .zip(weights)
                .map(|(p, w)| {
                    let p = V::from_array(p.map(f64::from));
                    (w.ids.map(|j| p - bind[j]), w)
                })
                .collect();
            patches.push(Patch {
                name: name.to_owned(),
                data,
                triangles,
            });
        }
        if patches.is_empty() {
            return Err("no renderable skin".into());
        }
        Ok(Self {
            file,
            club,
            local,
            patches,
        })
    }
    pub fn pose(&self, time: f64) -> Result<Key> {
        if !(0.0..=(self.local.len() - 1) as f64).contains(&time) {
            return Err("invalid sampling time".into());
        }
        let i = time.floor() as usize;
        let j = (i + 1).min(self.local.len() - 1);
        let u = time.fract();
        Ok(fk(&from_fn(|k| {
            let (a, b) = (self.local[i][k], self.local[j][k]);
            Pose {
                p: a.p.lerp(b.p, u),
                q: a.q.slerp(b.q, u).normalize(),
            }
        })))
    }
    pub fn layer(&self, id: &str, dir: &Path, time: f64, delta: V) -> Result<String> {
        let path = export::relative(&self.file, dir)?;
        let pose = self.pose(time)?;
        let base = DMat4::from_rotation_translation(
            Q::from_rotation_x(std::f64::consts::FRAC_PI_2),
            delta,
        );
        let grip = course::matrix(self.club.at(time));
        // A reference offset maps each source sample to output key zero.
        // The outer Club transform owns the rigid motion, leaving point
        // samples in the nested equipment geometry free to flex.
        let mut out=format!("def Xform \"Player{id}\" {{\n{}\ndef Xform \"Club\" {{\n{}\ndef Xform \"Equipment\" (prepend references = @{path}@</Equipment> (offset = {})) {{\nuniform token[] xformOpOrder = []\n}}\n}}\ndef Xform \"Golfer\" (prepend references = @{path}@</Golfer>) {{\nover \"Skeleton\" (active = false) {{}}\nover \"ClubAnimation\" (active = false) {{}}\n",transform(base),transform(grip),-time);
        for patch in &self.patches {
            let points = patch
                .data
                .iter()
                .map(|(p, w)| {
                    let f = |k: usize| pose[w.ids[k]].point(p[k]) * w.weights[k];
                    (f(0) + f(1)).as_vec3().as_dvec3()
                })
                .collect::<Vec<_>>();
            let mut normal = vec![V::ZERO; points.len()];
            let mut lo = V::splat(f64::INFINITY);
            let mut hi = V::splat(f64::NEG_INFINITY);
            for p in &points {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            for tri in patch.triangles.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| points[i as usize]);
                let area = (b - a).cross(c - a);
                for &j in tri {
                    normal[j as usize] += area;
                }
            }
            for n in &mut normal {
                *n /= n.length().max(1e-9);
            }
            writeln!(out,"over \"{}\" {{\nuniform bool doubleSided = true\nuniform token subdivisionScheme = \"none\"\nrel skel:skeleton = None\npoint3f[] points = [{}]\nnormal3f[] normals = [{}] (interpolation = \"vertex\")\nfloat3[] extent = [{}]\n}}",patch.name,vertices(&points),vertices(&normal),vertices(&[lo,hi])).unwrap();
        }
        out.push_str("}\n}\n");
        Ok(out)
    }
}
