//! Information limit for an ideal free driver with known inertia and launch.
//! Instantaneous orthographic angle rates omit exposure and occlusion.
use super::{json, Result, Value, P, V};
use crate::{
    impact::contact::random::Rng, portrait::views::offset_strike,
    spin_evidence::simulation::direction,
};
use glam::DMat2;
const MOMENTS: V = V::new(0.0003, 0.0003, 0.00045);
const HALF: P = P::new(18., 12.);

pub fn angle_row(edge: V, view: V) -> Result<V> {
    let component = view.dot(edge);
    let denominator = 1. - component.powi(2);
    if denominator < 1e-8 {
        return Err("edge parallel to view has no projected angle".into());
    }
    Ok((view - edge * component) / denominator)
}

struct Case {
    derivative: [V; 2],
    residual: V,
    rows: [V; 2],
}
fn case(rng: &mut Rng, truth: P) -> Result<Case> {
    let path = -6. + 12. * rng.uniform();
    let velocity = direction(path, -3. + 9. * rng.uniform()) * (35. + 15. * rng.uniform());
    let face = path + (-5. + 10. * rng.uniform());
    let normal = direction(face, 9. + 8. * rng.uniform());
    let right = direction(face + 90., 0.);
    let edges = [right, normal.cross(right)];
    let center = 0.04 * normal;
    let arm = center + 0.001 * (truth.x * right + truth.y * edges[1]);
    let [ball, _, _, change] = offset_strike(velocity, normal, 0.203, MOMENTS, arm, 0.8, 0.22)?;
    let impulse = 0.04593 * ball;
    let view = direction(40., -20.);
    Ok(Case {
        derivative: edges.map(|e| impulse.cross(e * 0.001) / MOMENTS),
        residual: change - impulse.cross(center) / MOMENTS,
        rows: [angle_row(edges[0], view)?, angle_row(edges[1], view)?],
    })
}
impl Case {
    fn estimate(&self, noise: &[f64], sigma: f64) -> P {
        let scale = HALF / 3_f64.sqrt();
        let basis = [V::X, V::Y, V::Z];
        let rows = if noise.len() == 3 {
            &basis[..]
        } else {
            &self.rows[..noise.len()]
        };
        let mut gram = DMat2::IDENTITY * sigma.powi(2);
        let mut rhs = P::ZERO;
        for (&row, &draw) in rows.iter().zip(noise) {
            let w = P::from_array(self.derivative.map(|d| row.dot(d))) * scale;
            gram += DMat2::from_cols(w * w.x, w * w.y);
            rhs += w * (row.dot(self.residual) + sigma * draw);
        }
        // A single noiseless edge has rank one. Its minimum scaled norm
        // solution lies along the only observed direction.
        if rows.len() == 1 && sigma == 0. {
            rhs / (gram.x_axis.x + gram.y_axis.y) * scale
        } else {
            gram.inverse() * rhs * scale
        }
    }
}
pub fn benchmark(n: usize, seed: u64) -> Result<Value> {
    if n == 0 {
        return Err("expected one or more strikes".into());
    }
    let mut rng = Rng::new(seed);
    let truth: Vec<_> = (0..n)
        .map(|_| P::new(rng.uniform(), rng.uniform()) * 2. * HALF - HALF)
        .collect();
    let trials = truth
        .iter()
        .map(|&t| case(&mut rng, t))
        .collect::<Result<Vec<_>>>()?;
    let scores = |estimates: &[P]| {
        let mut mae = P::ZERO;
        let mut count = 0;
        for (&est, &actual) in estimates.iter().zip(&truth) {
            let err = (est - actual).abs();
            mae += err;
            count += usize::from(err.max_element() <= 5.);
        }
        json!({"mae_mm":(mae/n as f64).to_array().map(|x|(x*1000.).round_ties_even()/1000.),"within_5mm_both":count})
    };
    let mut results = json!({});
    for (name, dim) in [
        ("face_width_edge", 1),
        ("face_width_and_height_edges", 2),
        ("full_3d", 3),
    ] {
        let noise: Vec<_> = (0..n * dim).map(|_| rng.normal()).collect();
        for sd in [0_f64, 0.5, 2.] {
            let sigma = 2. * 240. * sd.to_radians();
            let estimate: Vec<_> = trials
                .iter()
                .zip(noise.chunks_exact(dim))
                .map(|(t, draw)| t.estimate(draw, sigma))
                .collect();
            results[name][sd.to_string()] = scores(&estimate);
        }
    }
    Ok(
        json!({"model":"Synthetic free driver, instantaneous projected rates, known face, inertia and launch",
      "attempts_per_setting":n,"seed":seed,"fps":240,"view_azimuth_elevation_deg":[40,-20],
      "uniform_offset_height_half_range_mm":HALF.to_array(),"center_guess":scores(&vec![P::ZERO;n]),"by_frame_angle_sd_deg":results}),
    )
}
pub fn run(args: &[String]) -> Result<()> {
    if !args.is_empty() {
        return Err("rotation-limit accepts no arguments".into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&benchmark(3000, 8204)?).map_err(super::error)?
    );
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projected_rate_matches_moving_edge() -> Result<()> {
        let view = direction(40., -20.);
        let edge = V::new(-0.1, 1., 0.2).normalize();
        let omega = V::new(1., 2., -3.);
        let x = view.cross(edge).normalize();
        let y = view.cross(x);
        let angle = |t: f64| {
            let moved = glam::DQuat::from_scaled_axis(t * omega) * edge;
            y.dot(moved).atan2(x.dot(moved))
        };
        let measured = (angle(1e-6) - angle(-1e-6)) / 2e-6;
        assert!((angle_row(edge, view)?.dot(omega) - measured).abs() < 1e-8);
        assert!(angle_row(view, view).is_err());
        Ok(())
    }
    #[test]
    fn missing_component_and_published_limits() -> Result<()> {
        let a = benchmark(80, 8204)?;
        let rows = &a["by_frame_angle_sd_deg"];
        for k in ["full_3d", "face_width_and_height_edges"] {
            assert_eq!(rows[k]["0"]["mae_mm"], json!([0., 0.]));
            assert!(rows[k]["2"]["within_5mm_both"].as_u64().unwrap() < 80);
        }
        assert!(
            rows["face_width_edge"]["0"]["within_5mm_both"]
                .as_u64()
                .unwrap()
                < 80
        );
        let archived: Value = serde_json::from_str(include_str!(
            "../../../../../examples/benchmark/rotation-limit.json"
        ))
        .unwrap();
        assert_eq!(benchmark(3000, 8204)?, archived);
        Ok(())
    }
}
