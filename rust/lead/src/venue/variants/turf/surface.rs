//! Animate an extracted region of the original fairway in local metres.
//! Only complete source faces move. Existing UVs and bindings are untouched.
use super::*;
use crate::{
    local::geometry::{numbers, prims, Prim},
    venue::omni_stage::geometry::{vertices, Layer},
};
use cut::{Cut, Debris, DX};
use std::{collections::BTreeSet, fmt::Write, ops::Range};
mod clumps;

#[derive(Default)]
struct Mesh {
    source: String,
    points: String,
    extent: String,
    count: usize,
}
impl Mesh {
    fn new<const N: usize>(
        name: &str,
        mat: &str,
        points: &[V],
        faces: &[[usize; N]],
        uv: &[[f64; 2]],
    ) -> Result<Self> {
        let mut m = Self {
            count: points.len(),
            ..Self::default()
        };
        if !uv.is_empty() && uv.len() != points.len() {
            return Err("incomplete turf UV map".into());
        }
        writeln!(m.source,"def Mesh \"{name}\" (prepend apiSchemas = [\"MaterialBindingAPI\"]) {{\nuniform token subdivisionScheme = \"none\"\nuniform bool doubleSided = true\nrel material:binding = </Fairway/Looks/{mat}>\nint[] faceVertexCounts = {:?}\nint[] faceVertexIndices = {:?}\npoint3f[] points = [{}]",vec![N;faces.len()],faces.as_flattened(),vertices(points))?;
        if !uv.is_empty() {
            m.source.push_str("texCoord2f[] primvars:st = [");
            for &[u, v] in uv {
                write!(m.source, "({},{}),", u as f32, v as f32)?;
            }
            m.source.push_str("] (interpolation = \"vertex\")\n");
        }
        Ok(m)
    }
    fn sample(&mut self, tick: f64, points: &[V]) -> Result<()> {
        if points.len() != self.count || points.is_empty() || points.iter().any(|v| !v.is_finite())
        {
            return Err("unexpected turf sample".into());
        }
        let min = points.iter().copied().fold(V::splat(f64::INFINITY), V::min);
        let max = points
            .iter()
            .copied()
            .fold(V::splat(f64::NEG_INFINITY), V::max);
        writeln!(self.points, "{tick}: [{}],", vertices(points))?;
        writeln!(self.extent, "{tick}: [{}],", vertices(&[min, max]))?;
        Ok(())
    }
    fn emit(self, out: &mut String) -> Result<()> {
        writeln!(out,"{}\npoint3f[] points.timeSamples = {{\n{}}}\nfloat3[] extent.timeSamples = {{\n{}}}\n}}",self.source,self.points,self.extent)?;
        Ok(())
    }
}
struct Replacement(Range<usize>, String);
fn extract<const N: usize>(
    source: &str,
    mesh: &Prim<'_>,
    changes: &mut Vec<Replacement>,
) -> Result<Vec<[V; N]>> {
    let raw = numbers::<f32>(mesh.get("points")?)?;
    let (points, tail) = raw.as_chunks::<3>();
    let index = mesh.get("faceVertexIndices")?;
    let counts = mesh.get("faceVertexCounts")?;
    let ids = numbers::<usize>(index)?;
    let (faces, rest) = ids.as_chunks::<N>();
    if !tail.is_empty()
        || !rest.is_empty()
        || numbers::<usize>(counts)? != vec![N; faces.len()]
        || ids.iter().any(|&i| i >= points.len())
    {
        return Err("invalid fairway mesh".into());
    }
    let mut keep = vec![];
    let mut removed = vec![];
    for face in faces {
        let vs = face.map(|i| glam::Vec3::from_array(points[i]));
        let n = if N == 3 { 2 } else { 4 };
        let center = vs[..n].iter().sum::<glam::Vec3>() / n as f32;
        if center.x.abs() < 0.2 && center.y > 0. && center.y < 0.25 {
            removed.push(vs.map(|p| p.as_dvec3()));
        } else {
            keep.extend_from_slice(face);
        }
    }
    if N == 4 && removed.len() != 2 {
        return Err("Expected two intact Fairway quads at the strike".into());
    }
    for (old, new) in [
        (index, format!("{keep:?}")),
        (counts, format!("{:?}", vec![N; keep.len() / N])),
    ] {
        let p = (old.as_ptr() as usize)
            .checked_sub(source.as_ptr() as usize)
            .ok_or("unknown mesh source")?;
        if source.get(p..p + old.len()) != Some(old) {
            return Err("invalid mesh span".into());
        }
        changes.push(Replacement(p..p + old.len(), new));
    }
    Ok(removed)
}
struct Patch<'a> {
    field: &'a Cut,
    times: Vec<f64>,
    phases: Vec<Vec<f64>>,
    active: bool,
}
impl<'a> Patch<'a> {
    fn new(field: &'a Cut, impact: f64, fps: f64) -> Self {
        let active = field.depth.iter().any(|&x| x > 0.);
        let times = if active {
            let start = field.onset.iter().copied().fold(f64::INFINITY, f64::min);
            let stop = field
                .peak_time
                .iter()
                .zip(&field.depth)
                .filter_map(|(&x, &d)| (d > 0.).then_some(x))
                .fold(f64::NEG_INFINITY, f64::max);
            let a = (start * fps * 8.).floor() as i64;
            let b = (stop * fps * 8.).ceil() as i64;
            (a - 1..=b + 1).map(|t| impact + t as f64 / 8.).collect()
        } else {
            vec![impact]
        };
        let phases = times
            .iter()
            .map(|&tick| {
                let t = (tick - impact) / fps;
                field
                    .onset
                    .iter()
                    .zip(&field.peak_time)
                    .map(|(&on, &peak)| ((t - on) / (peak - on).max(0.000025)).clamp(0., 1.))
                    .collect()
            })
            .collect();
        Self {
            field,
            times,
            phases,
            active,
        }
    }
    fn ground(&self, out: &mut String) -> Result<()> {
        let field = self.field;
        let points = (0..field.depth.len())
            .map(|i| {
                let xy = cut::coordinate(i);
                xy.extend(cut::lie(xy.x, xy.y, field.rise))
            })
            .collect::<Vec<_>>();
        let faces = (0..160)
            .flat_map(|i| {
                (0..100).map(move |j| {
                    let k = i * 101 + j;
                    [k, k + 101, k + 102, k + 1]
                })
            })
            .collect::<Vec<_>>();
        let uv = points
            .iter()
            .map(|p| {
                [
                    p.x / 1.4 + 0.033 * p.y * (1.3_f64 * 0.25).sin() / 0.25 + 0.37,
                    p.y / 1.4 + 0.033 * p.x * (1.3_f64 * 0.20).sin() / 0.20 + 0.59,
                ]
            })
            .collect::<Vec<_>>();
        let mut sod = Mesh::new("Sod", "CutAway", &points, &faces, &uv)?;
        let affected = faces
            .into_iter()
            .filter(|face| face.iter().any(|&k| field.depth[k] > 0.))
            .collect::<Vec<_>>();
        let ids = affected
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let local = affected
            .into_iter()
            .map(|face| face.map(|i| ids.binary_search(&i).unwrap()))
            .collect::<Vec<_>>();
        let mut rng = Rng::new(178);
        let rough = ids
            .iter()
            .map(|&i| {
                (0.00006 + rng.uniform() * (0.00155 - 0.00006))
                    * (field.depth[i] / 0.003).clamp(0.14, 1.)
            })
            .collect::<Vec<_>>();
        let mut dirt = if self.active {
            let uv = ids
                .iter()
                .map(|&i| (points[i].truncate() / 0.24).to_array())
                .collect::<Vec<_>>();
            let base = ids
                .iter()
                .map(|&i| points[i] - 0.0006 * V::Z)
                .collect::<Vec<_>>();
            Some(Mesh::new("Soil", "Loam", &base, &local, &uv)?)
        } else {
            None
        };
        for (&tick, q) in self.times.iter().zip(&self.phases) {
            let warped = points
                .iter()
                .enumerate()
                .map(|(i, &v)| v - field.depth[i] * q[i] * V::Z)
                .collect::<Vec<_>>();
            sod.sample(tick, &warped)?;
            if let Some(m) = &mut dirt {
                let exposed = ids
                    .iter()
                    .zip(&rough)
                    .map(|(&i, &r)| warped[i] + ((0.00070 + r) * q[i] - 0.0006) * V::Z)
                    .collect::<Vec<_>>();
                m.sample(tick, &exposed)?;
            }
        }
        sod.emit(out)?;
        if let Some(m) = dirt {
            m.emit(out)?;
        }
        Ok(())
    }
    fn grass(&self, out: &mut String, index: usize, mut blades: Vec<[V; 3]>) -> Result<()> {
        if blades.is_empty() {
            return Ok(());
        }
        let mut ids = vec![];
        for blade in &mut blades {
            let p = (blade[0].as_vec3() + blade[1].as_vec3()).as_dvec3() * 0.5;
            for v in blade {
                v.z = (v.z + cut::lie(p.x, p.y, self.field.rise)) as f32 as f64;
            }
            ids.push(
                ((p.x + 0.2) / DX).round_ties_even() as usize * 101
                    + (p.y / DX).round_ties_even() as usize,
            );
        }
        let faces = (0..blades.len())
            .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
            .collect::<Vec<_>>();
        let mut grass = Mesh::new(
            &format!("Grass{index}"),
            &format!("Tip{index}"),
            blades.as_flattened(),
            &faces,
            &[],
        )?;
        for (&tick, q) in self.times.iter().zip(&self.phases) {
            let vertices = blades
                .iter()
                .zip(&ids)
                .flat_map(|(blade, &i)| {
                    blade.map(|p| p - q[i] * (0.012 + self.field.depth[i]) * V::Z)
                })
                .collect::<Vec<_>>();
            grass.sample(tick, &vertices)?;
        }
        grass.emit(out)
    }
}
pub fn apply(
    mut source: String,
    field: &Cut,
    pieces: Option<&Debris>,
    impact: f64,
    fps: f64,
) -> Result<String> {
    if field.rise == 0. && field.volume() == 0. {
        return Ok(source);
    }
    if !impact.is_finite() || !fps.is_finite() || fps <= 0. {
        return Err("invalid turf clock".into());
    }
    let objects = prims(&source)?;
    let mesh = |name: &str| {
        objects
            .iter()
            .find(|p| p.path == name && p.kind == "Mesh")
            .ok_or_else(|| format!("missing {name}"))
    };
    let mut changes = vec![];
    extract::<4>(&source, mesh("/Fairway/Terrain/CutAway")?, &mut changes)?;
    let patch = Patch::new(field, impact, fps);
    let mut output = String::from("def Scope \"Response\" {\n");
    patch.ground(&mut output)?;
    for i in 0..3 {
        let blades = extract::<3>(
            &source,
            mesh(&format!("/Fairway/Turf/Blades{i}"))?,
            &mut changes,
        )?;
        patch.grass(&mut output, i, blades)?;
    }
    if let Some(debris) = pieces {
        clumps::emit(&mut output, field, debris, impact, fps)?;
    }
    output.push_str("}\n");
    let mut layer = Layer::default();
    layer.paint("Soil", [0.102, 0.047, 0.017], 0.95, 0.);
    if patch.active {
        layer.paint("Loam", [0.071, 0.033, 0.013], 0.98, 0.);
        layer.texture("Loam", "sand_01_nor_gl_1k.jpg", true, false, None);
    }
    changes.sort_by_key(|item| item.0.start);
    for Replacement(span, new) in changes.into_iter().rev() {
        source.replace_range(span, &new);
    }
    let mut looks = source
        .find("\"Looks\"")
        .ok_or("missing Fairway materials")?;
    looks += source[looks..]
        .find('{')
        .ok_or("malformed Fairway materials")?
        + 1;
    source.insert_str(looks, &format!("\n{}", layer.materials("/Fairway")));
    let end = source.rfind('}').ok_or("missing Fairway root")?;
    source.insert_str(end, &output);
    Ok(source)
}
