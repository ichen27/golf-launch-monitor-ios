//! Neutral motion-study suit. Sections use millimetres in a Y-up T-pose.
//! Each welded panel is skinned after extracting its closed zero surface.
use super::*;
use crate::venue::variants::grip::triangulate_filled;
use motion::reference::pchip;
use std::{array::from_fn, f64::consts::TAU};
const CARBON: [f64; 3] = [0.046, 0.056, 0.071];
const GRAPHITE: [f64; 3] = [0.064, 0.073, 0.089];
const NECK: [[f64; 5]; 4] = [
    [1487., 65., 55., -10., 0.],
    [1532., 56., 54., -13., 0.],
    [1577., 51., 52., -12., 0.],
    [1630., 56., 59., -9., 0.],
];
const MASK: [[f64; 5]; 10] = [
    [1559., 2., 4., 51., 0.],
    [1566., 30., 39., 43., 0.],
    [1580., 50., 65., 23., 0.],
    [1598., 63., 84., 6., 0.],
    [1626., 72., 96., -8., 0.],
    [1660., 78., 102., -8., 0.],
    [1690., 79., 103., -12., 0.],
    [1721., 79., 104., -14., 0.],
    [1764., 67., 84., -16., 0.],
    [1793., 1., 1., -17., 0.],
];
const EAR: [[f64; 5]; 5] = [
    [1629., 1., 2., -12., 73.],
    [1635., 7., 9., -12., 75.],
    [1660., 9., 16., -15., 77.],
    [1679., 7., 13., -15., 77.],
    [1684., 2., 3., -14., 75.],
];
const TORSO: [[f64; 5]; 17] = [
    [946., 127., 84., -3., 0.],
    [976., 147., 101., -3., 0.],
    [1020., 151., 103., 1., 0.],
    [1060., 149., 107., 1., 0.],
    [1118., 144., 106., 3., 0.],
    [1170., 147., 106., 4., 0.],
    [1240., 164., 114., 3., 0.],
    [1308., 182., 123., 4., 0.],
    [1354., 190., 126., 5., 0.],
    [1390., 194., 119., 3., 0.],
    [1428., 205., 104., -4., 0.],
    [1461., 204., 90., -9., 0.],
    [1481., 202., 82., -12., 0.],
    [1503., 159., 73., -14., 0.],
    [1524., 98., 65., -14., 0.],
    [1543., 60., 54., -12., 0.],
    [1546., 48., 45., -12., 0.],
];
const SLEEVE: [[f64; 5]; 20] = [
    [125., 3., 3., -1., 0.],
    [142., 48., 53., 0., 0.],
    [180., 74., 79., -2., 0.],
    [209., 79., 83., -3., 0.],
    [238., 72., 74., -2., 0.],
    [289., 63., 62., 0., 1.],
    [335., 58., 57., 1., 3.],
    [389., 55., 54., 2., 3.],
    [442., 49., 47., 0., 0.],
    [489., 43., 44., -2., -1.],
    [520., 43., 41., -2., 0.],
    [541., 43., 43., -1., 0.],
    [585., 44., 45., 0., 0.],
    [625., 42., 41., 1., 1.],
    [691., 35., 34., 0., 0.],
    [745., 30., 29., 0., 0.],
    [772., 29., 28., 0., 0.],
    [784., 29., 27., 0., 0.],
    [794., 25., 24., 0., 0.],
    [805., 10., 10., 0., 0.],
];
const THIGH: [[f64; 5]; 16] = [
    [65., 33., 35., -2., 0.],
    [126., 38., 39., -5., 0.],
    [211., 41., 46., -5., 0.],
    [304., 51., 57., -9., 1.],
    [353., 54., 60., -6., 1.],
    [420., 49., 54., 0., 0.],
    [469., 52., 55., 4., 0.],
    [504., 56., 61., 5., 0.],
    [535., 54., 59., 3., 0.],
    [595., 64., 72., 2., -2.],
    [689., 74., 86., 2., -4.],
    [789., 83., 98., -2., -6.],
    [847., 87., 106., -6., -6.],
    [908., 93., 110., -11., -13.],
    [950., 78., 92., -7., -13.],
    [980., 66., 72., -3., -12.],
];
const SEAT: [[f64; 5]; 7] = [
    [804., 5., 5., -16., 0.],
    [838., 102., 72., -21., 0.],
    [868., 148., 100., -17., 0.],
    [917., 168., 117., -11., 0.],
    [970., 156., 108., -4., 0.],
    [1010., 148., 100., -3., 0.],
    [1028., 140., 95., -3., 0.],
];
fn ramp(x: f64, lo: f64, hi: f64) -> f64 {
    let t = ((x - lo) / (hi - lo)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
#[derive(Clone, Copy)]
struct Section {
    y: f64,
    ends: f64,
    shape: [f64; 4],
}
impl Section {
    fn at<const N: usize>(rows: &[[f64; 5]; N], y: f64) -> Self {
        let keys = rows.map(|r| r[0]);
        let t = y.clamp(keys[0], keys[N - 1]);
        Self {
            y,
            ends: (keys[0] - y).max(y - keys[N - 1]),
            shape: from_fn(|k| pchip(t, &keys, &rows.map(|r| r[k + 1]))),
        }
    }
    fn distance(&self, x: f64, z: f64) -> f64 {
        let [a, b, c, d] = self.shape;
        self.ends
            .max((((x - d) / a).hypot((z - c) / b) - 1.) * a.min(b))
    }
}
fn rings<const N: usize>(
    rows: &[[f64; 5]; N],
    step: usize,
    n: usize,
    side: f64,
    bone: impl Fn(f64) -> Bind,
) -> Part {
    let mut levels: Vec<_> = (rows[0][0] as i32..rows[N - 1][0] as i32)
        .step_by(step)
        .collect();
    levels.extend(rows.map(|r| r[0] as i32));
    levels.sort_unstable();
    levels.dedup();
    let mut part = Part::default();
    part.grid(levels.len(), n, side < 0., true);
    for y in levels {
        let ring = Section::at(rows, y as f64);
        let [rx, rz, front, lateral] = ring.shape;
        for i in 0..n {
            let (s, c) = (TAU * i as f64 / n as f64).sin_cos();
            part.points
                .push(V::new(side * (lateral + rx * c), ring.y, front + rz * s) * 0.001);
            part.bind.push(bone(ring.y));
        }
    }
    part
}
fn join(a: f64, b: f64, r: f64) -> f64 {
    a.min(b) - (r - (a - b).abs()).max(0.).powi(2) / (4. * r)
}
fn smooth(values: &mut Vec<f64>, shape: [usize; 3]) {
    let weights: [f64; 4] = from_fn(|i| (-0.5 * (i as f64 / 0.78).powi(2)).exp());
    let norm = 2. * weights.iter().sum::<f64>() - 1.;
    let mut dest = vec![0.; values.len()];
    for (dim, n) in shape.into_iter().enumerate() {
        let stride = shape[dim + 1..].iter().product::<usize>();
        for (index, v) in dest.iter_mut().enumerate() {
            let j = index / stride % n;
            let at = |k: isize| {
                let pos = k.rem_euclid(2 * n as isize) as usize;
                let pos = pos.min(2 * n - 1 - pos);
                values[index - j * stride + pos * stride]
            };
            let mut x = values[index];
            for (k, &weight) in weights.iter().enumerate().skip(1) {
                x += weight * (at(j as isize - k as isize) + at(j as isize + k as isize));
            }
            *v = x / norm;
        }
        std::mem::swap(values, &mut dest);
    }
}
fn panel(shirt: bool) -> Result<Part> {
    let (shape, step, origin) = if shirt {
        ([207, 82, 41], 8., V::new(-824., 928., -160.))
    } else {
        ([65, 150, 51], 7., V::new(-224., 42., -175.))
    };
    let axis = |i: usize, j: usize| origin[i] + step * j as f64;
    let mut values = Vec::with_capacity(shape.iter().product());
    for i in 0..shape[0] {
        let x = axis(0, i);
        let sleeve = Section::at(&SLEEVE, x.abs());
        for j in 0..shape[1] {
            let y = axis(1, j);
            let body = Section::at(&TORSO, y);
            let thigh = Section::at(&THIGH, y);
            let seat = Section::at(&SEAT, y);
            for k in 0..shape[2] {
                let z = axis(2, k);
                let d = if shirt {
                    join(body.distance(x, z), sleeve.distance(1460. - y, z), 38.)
                } else {
                    let legs = join(thigh.distance(-x - 98., z), thigh.distance(x - 98., z), 14.);
                    join(legs, seat.distance(x, z), 32.)
                };
                values.push(-d);
            }
        }
    }
    smooth(&mut values, shape);
    let grid: Vec<_> = values.into_iter().map(|v| v as f32).collect();
    let surface = triangulate_filled(shape, &grid).map_err(error)?;
    let mut part = Part {
        faces: surface.faces.into_iter().map(|f| f.to_vec()).collect(),
        ..Default::default()
    };
    for v in surface.points {
        let mut p = origin + (v * (1000. * step)).as_vec3().as_dvec3();
        let (x, y) = (p.x, p.y);
        let bones = if shirt {
            p.z -= (p.z / 125.).max(0.)
                * (-((y - 1358.) / 65.).powi(2)).exp()
                * 5.
                * (-(x / 21.).powi(2)).exp();
            let reach = x.abs() + ((y - 1460.) * 0.23).clamp(-80., 26.);
            let arm = if x > 0. { 5 } else { 9 };
            if x.abs() > 356. {
                (arm + 1, arm + 2, ramp(x.abs(), 469., 571.))
            } else if reach > 128. {
                (arm, arm + 1, ramp(reach, 128., 240.))
            } else {
                (0, 2, ramp(y, 964., 1380.))
            }
        } else {
            let leg = if x > 0. { 13 } else { 17 };
            if y < 245. {
                (leg + 1, leg + 2, 1. - ramp(y, 70., 149.))
            } else if y < 680. {
                (leg, leg + 1, 1. - ramp(y, 430., 569.))
            } else {
                (
                    0,
                    leg,
                    (1. - ramp(y, 766., 988.))
                        * (1. - ramp(y, 704., 824.) * (1. - ramp(x.abs(), 0., 46.))),
                )
            }
        };
        part.points.push(p * 0.001);
        part.bind.push(bones);
    }
    Ok(part)
}
pub fn build(path: &Path) -> Result<()> {
    let paints = [
        ("Cap", CARBON),
        ("Canvas", CARBON),
        ("Cord", [0.085, 0.095, 0.107]),
        ("Rubber", [0.023, 0.027, 0.035]),
        ("Neck", CARBON),
        ("Mask", GRAPHITE),
        ("LeftEar", GRAPHITE),
        ("RightEar", GRAPHITE),
        ("Jersey", GRAPHITE),
        ("Trousers", CARBON),
    ]
    .map(|(name, c)| (name, c, 0.66, 0.));
    let mut parts = clothes::make("blue", false);
    parts.retain(|name, _| paints.iter().any(|p| p.0 == *name));
    parts.insert(
        "Neck",
        rings(&NECK, 12, 40, 1., |y| (2, 3, ramp(y, 1490., 1570.))),
    );
    parts.insert("Mask", rings(&MASK, 6, 48, 1., |_| (4, 4, 0.)));
    for (side, name) in [(1., "LeftEar"), (-1., "RightEar")] {
        parts.insert(name, rings(&EAR, 4, 18, side, |_| (4, 4, 0.)));
    }
    parts.insert("Jersey", panel(true)?);
    parts.insert("Trousers", panel(false)?);
    let mut src = assets::layer("Golfer", "SkelRoot", &paints);
    assets::character::skeleton(&mut src);
    for (name, part) in parts {
        part.publish(name, &mut src, &paints)?;
    }
    src.push_str("}\n");
    export::save(path, &src)
}
pub fn run(args: &[String]) -> Result<()> {
    let [out] = args else {
        return Err("swing-mannequin OUTPUT".into());
    };
    build(Path::new(out))
}
#[test]
fn interpolated_rings_match_surface() {
    let rows = [
        [0., 21., 17., 1., 3.],
        [44., 31., 22., -1., 4.],
        [72., 25., 19., 6., 4.],
    ];
    for p in rings(&rows, 12, 40, 1., |_| (0, 0, 0.)).points {
        let p = p * 1000.;
        assert!(Section::at(&rows, p.y).distance(p.x, p.z).abs() < 1e-10)
    }
    assert!(Section::at(&rows, 44.).distance(4., -1.) < 0.);
    assert!(Section::at(&rows, 80.).distance(4., -1.) > 0.);
}
#[test]
fn closed_panels_and_no_textures() -> Result<()> {
    use crate::local::geometry::{numbers, prims};
    let tmp = tempfile::tempdir().map_err(error)?;
    let out = tmp.path().join("body.usda");
    build(&out)?;
    let data = fs::read_to_string(&out).map_err(error)?;
    assert!(!data.contains('@') && data.contains("metersPerUnit = 1"));
    let nodes = prims(&data)?;
    for key in ["Cap", "Mask", "Rubber"] {
        assert!(nodes.iter().any(|m| m.path == format!("/Golfer/{key}")))
    }
    for key in ["Skin", "Iris", "Hair", "Polo"] {
        assert!(!nodes.iter().any(|m| m.path == format!("/Golfer/{key}")))
    }
    for (name, expected) in [
        ("Jersey", vec![0, 2, 6, 7, 10, 11]),
        ("Trousers", vec![0, 13, 14, 15, 17, 18, 19]),
    ] {
        let node = nodes
            .iter()
            .find(|m| m.path == format!("/Golfer/{name}"))
            .unwrap();
        let v: Vec<V> = numbers::<f64>(node.get("points")?)?
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| V::from_array(*p))
            .collect();
        let triangles = numbers::<usize>(node.get("faceVertexIndices")?)?;
        let mut edges = BTreeMap::new();
        let mut volume = 0.;
        for &[a, b, c] in triangles.as_chunks::<3>().0 {
            for (i, j) in [(a, b), (b, c), (c, a)] {
                *edges.entry((i.min(j), i.max(j))).or_insert(0) += 1;
            }
            volume += v[a].dot(v[b].cross(v[c]));
        }
        assert!(edges.values().all(|&count| count == 2) && volume > 0.);
        let influences = node.skin(v.len())?;
        for j in expected {
            assert!(influences.iter().any(|b| b
                .ids
                .into_iter()
                .zip(b.weights)
                .any(|(i, w)| i == j && w > 0.1)))
        }
        if name == "Jersey" {
            let lo = v.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
            let hi = v.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
            assert!((lo + 0.794).abs() < 0.014 && (hi - 0.794).abs() < 0.014);
        }
        eprintln!("{name} {}, {} faces", v.len(), triangles.len() / 3);
    }
    Ok(())
}
