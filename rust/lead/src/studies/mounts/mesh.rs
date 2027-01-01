// Preserve the analytic 21.335 mm radius in a Storm calibration diagnostic.
// A mesh with explicit vertices avoids renderer-dependent sphere subdivision.
pub(super) fn calibration_mesh() -> String {
    use std::f64::consts::PI;
    const LON: usize = 96;
    const LAT: usize = 48;
    const R: f64 = 0.021335;
    let mut points = vec![];
    let mut normals = vec![];
    let mut indices = vec![];
    let mut counts = vec![];
    let idx = |i: usize, j: usize| match i {
        0 => 0,
        LAT => 1 + (LAT - 1) * LON,
        _ => 1 + (i - 1) * LON + j % LON,
    };
    for i in 0..=LAT {
        let (z, r) = (PI * (i as f64 / LAT as f64 - 0.5)).sin_cos();
        for j in 0..if i == 0 || i == LAT { 1 } else { LON } {
            let (s, c) = (2. * PI * j as f64 / LON as f64).sin_cos();
            let (x, y) = (c * r, s * r);
            points.push(format!("({:.10}, {:.10}, {:.10})", R * x, R * y, R * z));
            normals.push(format!("({x:.8}, {y:.8}, {z:.8})"));
        }
    }
    for i in 0..LAT {
        for j in 0..LON {
            let start = indices.len();
            indices.push(idx(i, j));
            if i != 0 {
                indices.push(idx(i, j + 1));
            }
            indices.push(idx(i + 1, j + 1));
            if i + 1 != LAT {
                indices.push(idx(i + 1, j));
            }
            counts.push(indices.len() - start);
        }
    }
    let points = points.join(", ");
    let normals = normals.join(", ");
    format!(
        r#"    def Mesh "ShotBall" {{
        uniform token subdivisionScheme = "none"
        point3f[] points = [{points}]
        normal3f[] normals = [{normals}] (
            interpolation = "vertex"
        )
        int[] faceVertexCounts = {counts:?}
        int[] faceVertexIndices = {indices:?}
    }}
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sphere_uses_regulation_radius_and_closed_poles() {
        let source = calibration_mesh();
        let array = |prefix: &str| {
            source
                .split_once(prefix)
                .unwrap()
                .1
                .split_once(']')
                .unwrap()
                .0
        };
        let points = array("points = [")
            .split("), (")
            .map(|row| {
                let xyz: Vec<f64> = row
                    .trim_matches(['(', ')'])
                    .split(", ")
                    .map(|v| v.parse().unwrap())
                    .collect();
                assert_eq!(xyz.len(), 3);
                glam::DVec3::from_slice(&xyz)
            })
            .collect::<Vec<_>>();
        assert!(points.iter().all(|v| (v.length() - 0.021335).abs() < 1e-9));
        let indices = |prefix: &str| {
            array(prefix)
                .split(", ")
                .map(|v| v.parse::<usize>().unwrap())
                .collect::<Vec<_>>()
        };
        let counts = indices("faceVertexCounts = [");
        let corners = indices("faceVertexIndices = [");
        assert_eq!(points.len(), 96 * 47 + 2);
        assert_eq!(counts.len(), 96 * 48);
        let mut boundary = std::collections::BTreeSet::new();
        let mut base = 0;
        for n in counts {
            let face = &corners[base..base + n];
            let [a, b, c] = [points[face[0]], points[face[1]], points[face[2]]];
            assert!((b - a).cross(c - a).dot(a) > 0.);
            for j in 0..n {
                let (a, b) = (face[j], face[(j + 1) % n]);
                assert!(boundary.remove(&(b, a)) || boundary.insert((a, b)));
            }
            base += n;
        }
        assert_eq!(base, corners.len());
        assert!(boundary.is_empty());
    }
}
