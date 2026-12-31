//! Authored right-handed overlap. Rest positions and diagram radii are
//! millimetres. The inspection exercise is independent of the swing clock.
use super::*;
use crate::motion::WRISTS;
use std::{f64::consts::TAU, io::Write};

pub const CORE_MM: f64 = 14.315;
pub const DIGITS: [&str; 5] = ["Thumb", "Index", "Middle", "Ring", "Little"];
const POINTS: [[i16; 3]; 48] = [
    [34, -47, 44],
    [18, -29, 25],
    [-5, -25, -5],
    [-8, -23, -34],
    [44, -48, 29],
    [41, -10, -6],
    [18, 23, -11],
    [-9, 25, -11],
    [-22, 9, -7],
    [44, -47, 39],
    [41, -14, 13],
    [17, 23, 9],
    [-10, 25, 9],
    [-24, 6, 11],
    [42, -46, 50],
    [37, -15, 32],
    [17, 22, 29],
    [-9, 25, 29],
    [-23, 8, 31],
    [38, -44, 61],
    [32, -15, 48],
    [20, 19, 49],
    [0, 25, 49],
    [-18, 15, 51],
    [-42, -44, -23],
    [-27, -37, -33],
    [-2, -32, -56],
    [14, -20, -82],
    [-53, -36, -28],
    [-41, -9, -67],
    [-18, 23, -72],
    [9, 25, -72],
    [23, 7, -69],
    [-52, -34, -18],
    [-42, -11, -45],
    [-17, 23, -48],
    [10, 25, -48],
    [24, 6, -46],
    [-50, -32, -9],
    [-40, -10, -27],
    [-18, 23, -29],
    [8, 25, -29],
    [23, 8, -28],
    [-51, -31, 0],
    [-44, -8, -17],
    [-34, 25, -4],
    [-9, 41, 1],
    [10, 40, 6],
];

pub struct Layout {
    pub names: Vec<String>,
    pub parents: Vec<i32>,
    pub roles: Vec<String>,
    pub points: Vec<V>,
    pub radii: Vec<f64>,
}

pub fn layout() -> Layout {
    let mut graph = Layout {
        names: vec![],
        parents: vec![],
        roles: vec![],
        points: vec![],
        radii: vec![],
    };
    let mut points = POINTS.into_iter().map(|p| V::from_array(p.map(f64::from)));
    for (prefix, wrist) in ["Left", "Right"].into_iter().zip(WRISTS) {
        let root = graph.names.len() as i32;
        graph.names.push(format!("{prefix}Wrist"));
        graph.parents.push(-1);
        graph.roles.push("wrist".into());
        graph.points.push(wrist * 1000.);
        graph.radii.push(6.5);
        for digit in DIGITS {
            let labels: &[(&str, f64)] = if digit == "Thumb" {
                &[("CMC", 5.), ("MCP", 5.), ("IP", 4.), ("Tip", 3.25)]
            } else {
                &[
                    ("Base", 3.5),
                    ("MCP", 4.5),
                    ("PIP", 4.),
                    ("DIP", 3.5),
                    ("Tip", 3.),
                ]
            };
            for (k, &(name, size)) in labels.iter().enumerate() {
                graph.parents.push(if k == 0 {
                    root
                } else {
                    graph.names.len() as i32 - 1
                });
                graph.names.push(format!("{prefix}{digit}{name}"));
                graph.roles.push(if k == 0 {
                    "base".into()
                } else {
                    name.to_lowercase()
                });
                graph
                    .points
                    .push(points.next().expect("one point per joint"));
                graph.radii.push(size);
            }
        }
    }
    graph
}

pub fn open_hand(points: &[V], steps: usize) -> Result<Vec<Vec<V>>> {
    if points.len() != 50 || steps < 2 || !points.iter().all(|v| v.is_finite()) {
        return Err("expected a complete two-hand inspection sequence".into());
    }
    let mut poses = vec![points.to_vec(); steps];
    for (root, sign) in [(0, 1.), (25, -1.)] {
        for digit in 0..5 {
            let thumb = digit == 0;
            let first = if thumb {
                root + 2
            } else {
                root + 7 + 5 * (digit - 1)
            };
            for link in 0..3 {
                let child = first + link;
                let delta = points[child] - points[child - 1];
                let length = delta.length();
                if length <= 0. {
                    return Err("zero-length finger segment".into());
                }
                let mut theta = delta.y.atan2(sign * delta.x);
                if thumb && theta > 0. {
                    theta -= TAU;
                }
                if !thumb && theta < 0. {
                    theta += TAU;
                }
                let phi = (delta.z / length).asin();
                let d = digit as f64;
                let l = link as f64;
                let (goal, lift) = if thumb {
                    (-68. - 8. * l, -22. - 4. * l)
                } else {
                    (22. + d * 11. + l * 5., -52. + 11. * d - 2. * l)
                };
                let delay = if root == 0 { 0.17 } else { 0. };
                for (index, pose) in poses.iter_mut().enumerate() {
                    let time = index as f64 / (steps - 1) as f64;
                    let u = ((time - delay - 0.018 * (2. - l)) / 0.79).clamp(0., 1.);
                    let u = u * u * (3. - 2. * u);
                    let yaw = theta + (goal.to_radians() - theta) * u;
                    let pitch = phi + (lift.to_radians() - phi) * u;
                    let ray = V::new(
                        sign * yaw.cos() * pitch.cos(),
                        yaw.sin() * pitch.cos(),
                        pitch.sin(),
                    );
                    pose[child] = pose[child - 1] + ray * length;
                }
            }
        }
    }
    Ok(poses)
}

pub fn frame() -> Result<Value> {
    let g = layout();
    let poses = open_hand(&g.points, 31)?;
    let mut edges = Vec::new();
    let mut lengths = Vec::new();
    let mut directions = Vec::new();
    for (i, &parent) in g.parents.iter().enumerate() {
        if parent < 0 {
            continue;
        }
        let j = parent as usize;
        let ray = g.points[i] - g.points[j];
        if poses
            .iter()
            .any(|row| (row[i].distance(row[j]) - ray.length()).abs() > 1e-8)
        {
            return Err("finger link lengths changed".into());
        }
        edges.push(i);
        lengths.push(ray.length() * 0.001);
        directions.push(ray.normalize().to_array());
    }
    let open = poses
        .iter()
        .map(|row| {
            row.iter()
                .map(|p| p.to_array().map(|x| (x * 1e6).round_ties_even() / 1e9))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let rest = g
        .points
        .iter()
        .map(|p| (*p * 0.001).to_array())
        .collect::<Vec<_>>();
    let radii = g.radii.iter().map(|n| n * 0.001).collect::<Vec<_>>();
    Ok(
        json!({"names":g.names,"parents":g.parents,"role":g.roles,"xyz_m":rest,"radius_m":radii,"open_xyz_m":open,"child":edges,"length_m":lengths,"unit_vector":directions,"note":"Authored right-handed overlap. Coordinates relative to the grip in metres. Opening is an inspection exercise independent of the swing. Radii are diagram markers."}),
    )
}

pub fn run(args: &[String]) -> Result<()> {
    let [path] = args else {
        return Err("expected swing-fingers OUTPUT_JSON".into());
    };
    let data = frame()?;
    let mut file = fs::File::create_new(path)?;
    serde_json::to_writer(&mut file, &data)?;
    file.write_all(b"\n")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn right_little_finger_overlaps_the_left_and_handle_stays_clear() -> Result<()> {
        let data = frame()?;
        let g = layout();
        let p = |name: &str| g.points[g.names.iter().position(|n| n == name).unwrap()];
        for prefix in ["Left", "Right"] {
            assert!(p(&format!("{prefix}ThumbTip")).y < 0.);
            assert!(p(&format!("{prefix}IndexDIP")).y > 0.);
        }
        let index = p("LeftIndexDIP");
        let middle = p("LeftMiddleDIP");
        let little = p("RightLittleDIP");
        assert!(index.z < little.z && little.z < middle.z && little.y > index.y.max(middle.y));
        assert_eq!(data["child"].as_array().unwrap().len(), 48);
        let poses = data["open_xyz_m"].as_array().unwrap();
        assert_eq!(poses.len(), 31);
        for (i, &parent) in g.parents.iter().enumerate() {
            assert!(g.points[i].abs_diff_eq(point(&poses[0][i])? * 1000., 1e-5));
            if g.roles[i] == "tip" {
                assert!(point(&poses[0][i])?.distance(point(&poses[30][i])?) > 0.025);
            }
            if parent < 0 {
                continue;
            }
            let j = parent as usize;
            for row in poses {
                let base = point(&row[j])? * 1000.;
                let ray = point(&row[i])? * 1000. - base;
                assert!((ray.length() - g.points[i].distance(g.points[j])).abs() < 1e-5);
                let a = base.truncate();
                let d = ray.truncate();
                let u = (-a.dot(d) / d.length_squared()).clamp(0., 1.);
                assert!((a + u * d).length() - CORE_MM > 7.);
            }
        }
        Ok(())
    }
}
