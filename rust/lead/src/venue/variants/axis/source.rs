//! Prepare an anonymized 240 Hz reference from a single inertial recording.
//! Hand-line crossing and hand apex are timing cues, not club measurements.
use super::*;
use crate::npz::{Reader, Writer};
const JOINTS: [usize; 21] = [
    0, 8, 9, 10, 12, 17, 18, 19, 20, 13, 14, 15, 16, 4, 5, 6, 6, 1, 2, 3, 3,
];
const ANKLE: f64 = 0.083;

#[derive(Debug)]
pub struct Reference {
    pub time: Vec<f64>,
    pub xyz: Vec<Body>,
    pub offset: f64,
    pub top: f64,
}

pub(super) fn read_track(path: &Path, time: &str, pose: &str) -> Result<(Vec<f64>, Vec<Body>)> {
    let mut r = Reader::open(path)?;
    let (shape, t) = r.float_array(time)?;
    let (layout, p) = r.float_array(pose)?;
    if shape != [t.len()] || layout != [t.len(), 21, 3] {
        return Err("expected a 21-joint track".into());
    }
    let points = p
        .as_chunks::<63>()
        .0
        .iter()
        .map(|row| std::array::from_fn(|j| V::from_slice(&row[j * 3..])))
        .collect();
    Ok((t, points))
}
fn resample(t: &[f64], poses: &[Body], timeline: &[f64]) -> Vec<Body> {
    let mut result = vec![[V::ZERO; 21]; timeline.len()];
    for j in 0..21 {
        for k in 0..3 {
            let v = poses.iter().map(|row| row[j][k]).collect::<Vec<_>>();
            for (pose, &time) in result.iter_mut().zip(timeline) {
                pose[j][k] = pchip(time, t, &v);
            }
        }
    }
    result
}
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    (values[(values.len() - 1) / 2] + values[values.len() / 2]) / 2.
}

pub fn normalize(t: &[f64], p: &[Body]) -> Result<Reference> {
    if t.len() < 3
        || t.len() != p.len()
        || t.iter().any(|v| !v.is_finite())
        || p.iter().flatten().any(|v| !v.is_finite())
        || t[0] > -1.45
        || t[t.len() - 1] < 0.69
        || t.windows(2).any(|v| v[0] >= v[1])
    {
        return Err("expected a complete 21-joint track on a strictly increasing clock".into());
    }
    if t.windows(2)
        .any(|v| v[1] >= -1.5 && v[0] <= 1.22 && v[1] - v[0] > 0.050001)
    {
        return Err("source gap exceeds 50 ms".into());
    }
    let addr = t.partition_point(|&v| v < -1.5)..t.partition_point(|&v| v < -1.22);
    if addr.is_empty() {
        return Err("missing address".into());
    }
    let stance = |j: usize| {
        V::from_array(std::array::from_fn(|k| {
            median(p[addr.clone()].iter().map(|row| row[j][k]).collect())
        }))
    };
    let (left, right) = (stance(6), stance(3));
    let axis = (left - right).with_y(0.);
    if !(0.2..=0.85).contains(&axis.length()) {
        return Err("expected standing address in metres".into());
    }
    let axis = axis.normalize();
    let basis = M::from_cols(axis, V::Y, axis.cross(V::Y)).transpose();
    let origin = (left + right) / 2. - V::Y * ANKLE;
    let aligned: Vec<Body> = p
        .iter()
        .map(|row| row.map(|v| basis * (v - origin)))
        .collect();
    let x = aligned
        .iter()
        .map(|row| (row[16].x + row[20].x) / 2.)
        .collect::<Vec<_>>();
    let line = x[addr.clone()].iter().sum::<f64>() / addr.len() as f64;
    let crossing = (0..t.len() - 1)
        .filter(|&i| t[i].abs() < 0.12 && x[i] < line && x[i + 1] >= line)
        .collect::<Vec<_>>();
    let &[i] = crossing.as_slice() else {
        return Err("expected one downrange hand crossing".into());
    };
    let offset = t[i] + (line - x[i]) * (t[i + 1] - t[i]) / (x[i + 1] - x[i]);
    if offset.abs() > 0.10 {
        return Err("hand crossing outside alignment window".into());
    }
    let relative = t.iter().map(|v| v - offset).collect::<Vec<_>>();
    let last = relative[t.len() - 1].min(1.12);
    let count = ((last + 1.35) / 0.005).ceil() as usize;
    let step = (-1.35 + 0.005) - (-1.35);
    let grid = (0..count)
        .map(|i| -1.35 + i as f64 * step)
        .collect::<Vec<_>>();
    let mut poses = resample(&relative, &aligned, &grid);
    for j in 0..21 {
        // Half-sample symmetric boundary extension for a 15 ms filter.
        let padded = (0..12)
            .rev()
            .chain(0..count)
            .chain((count - 12..count).rev())
            .map(|i| poses[i][j])
            .collect::<Vec<_>>();
        for (row, point) in poses
            .iter_mut()
            .zip(gaussian(&padded, 3.).into_iter().skip(12))
        {
            row[j] = point;
        }
    }
    let height = |i: usize| (poses[i][16].y + poses[i][20].y) / 2.;
    let search = grid.partition_point(|&v| v <= -0.68)..grid.partition_point(|&v| v < -0.17);
    let peak = search
        .clone()
        .min_by(|&i, &j| height(j).total_cmp(&height(i)))
        .ok_or("missing apex window")?;
    let n = grid.partition_point(|&v| v < -1.1);
    if peak == search.start
        || peak + 1 == search.end
        || height(peak) < (0..n).map(height).sum::<f64>() / n as f64 + 0.15
    {
        return Err("missing backswing hand apex".into());
    }
    let time = (-324..=(grid[count - 1] * FPS) as i32)
        .map(|i| i as f64 / FPS)
        .collect::<Vec<_>>();
    let xyz = resample(&grid, &poses, &time)
        .into_iter()
        .map(|row| {
            let mut p = JOINTS.map(|k| row[k]);
            for i in [16, 20] {
                p[i] += V::new(0., -ANKLE, 0.155);
            }
            p
        })
        .collect();
    Ok(Reference {
        time,
        xyz,
        offset,
        top: grid[peak],
    })
}

pub fn prepare(input: &Path, dest: &Path) -> Result<()> {
    let (t, p) = read_track(input, "time_s", "joints_m")?;
    let values = normalize(&t, &p)?;
    let mut file = Writer::create(dest)?;
    file.float_array("t", &[values.time.len()], &values.time)?;
    file.float_array(
        "xyz",
        &[values.time.len(), 21, 3],
        &values
            .xyz
            .iter()
            .flatten()
            .flat_map(|v| v.to_array())
            .collect::<Vec<_>>(),
    )?;
    file.scalar("top_s", values.top)?;
    file.scalar("hand_offset_s", values.offset)?;
    file.finish()?;
    Ok(())
}
