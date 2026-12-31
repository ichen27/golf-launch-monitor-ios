//! Translate the composed USD geometry into deterministic Unreal buffers.
//! A shared design gets one pair of little-endian arrays and a list of poses.
use super::{
    layer::{self, Layer, Prim},
    *,
};
use glam::{DMat3, DMat4, Vec3};
use serde_json::json;
use std::{collections::BTreeSet, io::Write};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

fn placement(m: DMat4) -> Result<Value> {
    let swap = DMat4::from_cols(
        glam::DVec4::Y,
        glam::DVec4::X,
        glam::DVec4::Z,
        glam::DVec4::W,
    );
    let m = swap * m * swap;
    let basis = DMat3::from_mat4(m);
    let size = glam::DVec3::new(
        basis.x_axis.length(),
        basis.y_axis.length(),
        basis.z_axis.length(),
    );
    let yaw = m.x_axis.y.atan2(m.x_axis.x);
    let expected = DMat3::from_rotation_z(yaw) * DMat3::from_diagonal(size);
    if !m.is_finite()
        || size.min_element() <= 0.
        || !m.row(3).abs_diff_eq(glam::DVec4::W, 1e-8)
        || !basis.abs_diff_eq(expected, 1e-5)
    {
        return Err("Cove placements require positive scale and yaw only".into());
    }
    Ok(json!([
        m.w_axis.truncate().to_array(),
        yaw.to_degrees(),
        size.to_array()
    ]))
}
pub(super) fn normals(points: &[Vec3], faces: &[[u32; 3]]) -> Result<Vec<Vec3>> {
    let mut weighted = Vec::with_capacity(faces.len());
    let mut normals = vec![Vec3::ZERO; points.len()];
    for &face in faces {
        if face.iter().any(|&i| i as usize >= points.len()) {
            return Err("triangle index out of bounds".into());
        }
        let [a, b, c] = face.map(|i| points[i as usize]);
        weighted.push((b - a).cross(c - a))
    }
    // Match the original order of accumulation at shared triangle corners.
    for j in 0..3 {
        for (f, v) in faces.iter().zip(&weighted) {
            normals[f[j] as usize] += *v;
        }
    }
    for n in &mut normals {
        let length = n.length();
        if !length.is_finite() || length <= 1e-12 {
            return Err("undefined area-weighted normal".into());
        }
        *n /= length;
    }
    Ok(normals)
}
fn buffers(mesh: &Prim<'_>, ground: bool) -> Result<(Vec<u8>, Vec<u8>)> {
    if mesh.kind != "Mesh" {
        return Err(format!("expected mesh at {}", mesh.path).into());
    }
    let points: Vec<Vec3> = mesh
        .tuples::<3>("points")?
        .into_iter()
        .map(Vec3::from_array)
        .collect();
    let indices = layer::numbers::<u32>(mesh.get("faceVertexIndices")?)?;
    let counts = layer::numbers::<usize>(mesh.get("faceVertexCounts")?)?;
    if counts.is_empty()
        || counts.len() * 3 != indices.len()
        || counts.iter().any(|&n| n != 3)
        || indices.iter().any(|&i| i as usize >= points.len())
    {
        return Err(format!("invalid triangle buffers at {}", mesh.path).into());
    }
    let (norm, uv, colors) = if ground {
        (
            mesh.tuples::<3>("normals")?
                .into_iter()
                .map(Vec3::from_array)
                .collect(),
            mesh.tuples::<2>("primvars:st")?
                .into_iter()
                .map(|[u, v]| [u, 1. - v])
                .collect::<Vec<_>>(),
            vec![[1.; 3]; points.len()],
        )
    } else {
        (
            normals(&points, indices.as_chunks::<3>().0)?,
            vec![[0.; 2]; points.len()],
            mesh.tuples::<3>("primvars:displayColor")?,
        )
    };
    let n = points.len();
    if [norm.len(), uv.len(), colors.len()].iter().any(|&k| k != n)
        || norm.iter().any(|v| (v.length() - 1.).abs() > 1.1e-4)
    {
        return Err(format!("invalid per-vertex attributes at {}", mesh.path).into());
    }
    let mut vertices = Vec::with_capacity(44 * n);
    for (((p, n), uv), color) in points.into_iter().zip(norm).zip(uv).zip(colors) {
        for f in [p.y, p.x, p.z, n.y, n.x, n.z]
            .into_iter()
            .chain(uv)
            .chain(color)
        {
            vertices.extend(f.to_le_bytes());
        }
    }
    Ok((
        vertices,
        indices.into_iter().flat_map(u32::to_le_bytes).collect(),
    ))
}
pub(super) fn course<'a>(layer: &'a Layer<'_>) -> Result<Vec<(&'a str, &'a Prim<'a>)>> {
    let mut rows = Vec::new();
    for p in &layer.prims {
        let Some(name) = p.path.strip_prefix("/Cove/Course/") else {
            continue;
        };
        if name.contains('/') {
            continue;
        }
        let (key, id) = name.rsplit_once('_').ok_or("unexpected course member")?;
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            || id.len() != 4
            || !id.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(format!("unknown Cove placement {name}").into());
        }
        rows.push((key, p));
    }
    Ok(rows)
}
pub fn pack(stage: &Path, out: &Path) -> Result<PathBuf> {
    let src = layer::usdcat(stage)?;
    let layer = Layer::open(&src)?;
    let mut groups: Vec<(&str, &Prim<'_>, Vec<Value>)> = vec![];
    for (key, p) in course(&layer)? {
        let pose = placement(DMat4::from_cols_array(&layer::fixed(
            p.get("xformOp:transform")?,
        )?))?;
        if let Some((_, base, poses)) = groups.iter_mut().find(|g| g.0 == key) {
            if p.geometry()? != base.geometry()? {
                return Err(format!("different geometry for repeated {key}").into());
            }
            poses.push(pose)
        } else {
            groups.push((key, p, vec![pose]))
        }
    }
    if !groups.iter().any(|g| g.0 == "ground" && g.2.len() == 1) {
        return Err("expected exactly one ground section".into());
    }
    fs::create_dir_all(out)?;
    let dest = out.join("CoveMeshes.zip");
    let mut file = tempfile::NamedTempFile::new_in(out)?;
    let mut zip = ZipWriter::new(file.as_file_mut());
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut names = BTreeSet::new();
    let mut manifest = Vec::new();
    for (key, base, poses) in groups {
        let ground = key == "ground";
        let surface = match key {
            "ground" => "ground",
            "water" | "ocean" => "water",
            _ => "color",
        };
        let pieces = if ground {
            let prefix = format!("{}/", base.path);
            let mut parts = vec![];
            for p in &layer.prims {
                if let Some(name) = p.path.strip_prefix(&prefix).filter(|v| !v.contains('/')) {
                    parts.push((name, p))
                }
            }
            if parts.len() != 19 {
                return Err("expected 19 editable terrain sections".into());
            }
            parts
        } else {
            vec![(key, base)]
        };
        for (name, part) in pieces {
            if !names.insert(name) || !name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
            {
                return Err("invalid or duplicate component name".into());
            }
            let (vertices, indices) = buffers(layer.find(&part.geometry()?)?, ground)?;
            zip.start_file(format!("{name}.vertices"), options)?;
            zip.write_all(&vertices)?;
            zip.start_file(format!("{name}.indices"), options)?;
            zip.write_all(&indices)?;
            manifest.push(json!({"name":name,"surface":surface,"poses":poses}));
        }
    }
    zip.start_file("manifest.json", options)?;
    serde_json::to_writer(&mut zip, &manifest)?;
    zip.finish()?;
    file.persist_noclobber(&dest)?;
    Ok(dest)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn yaw_only_and_per_axis_scale() -> Result<()> {
        let mut m = DMat4::from_cols_array(&[
            0., 2., 0., 0., -3., 0., 0., 0., 0., 0., 4., 0., 10., 20., 30., 1.,
        ]);
        assert_eq!(placement(m)?, json!([[20., 10., 30.], -90., [3., 2., 4.]]));
        m.x_axis.x = 1.;
        assert!(placement(m).is_err());
        Ok(())
    }
}
