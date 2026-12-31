//! Regression checks for the retired numerical rear-camera study. The rig,
//! regression fit and old model reader are compiled exclusively for tests.
//! No scene, model or image from this study can be exported to the app.
use super::{contact::random::Rng, evaluation, fit_reference, kernel, study::digest};
use crate::launch::{Air, Coefficients, Dynamics, Shot, INITIAL, RADIUS};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

type Pixel = [f64; 3];
type Features = [f64; 8];
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TERMS: usize = 164;

fn sample(shots: &[Shot], rng: &mut Rng, n: usize) -> Vec<Shot> {
    let indices = (0..n).map(|_| rng.index(shots.len())).collect::<Vec<_>>();
    indices
        .into_iter()
        .map(|i| {
            std::array::from_fn(|j| {
                let sigma = [5., 1.5, 1., 300., 4.][j];
                let v = shots[i][j] + sigma * rng.normal();
                v.clamp(
                    [15., 0.1, -50., 0., -180.][j],
                    [170., 60., 50., 12000., 180.][j],
                )
            })
        })
        .collect()
}

fn project(
    x: Shot,
    coeff: Coefficients,
    phase: f64,
    n: usize,
    behind: f64,
    height: f64,
) -> Result<(Vec<Pixel>, bool)> {
    let flight = Dynamics::new(x, Air::Regulation(coeff))?;
    let mut p = DVec3::ZERO;
    let mut v = flight.initial().velocity;
    let mut t = 0.;
    let distance = behind.hypot(height);
    let mut visible = true;
    let mut track = Vec::with_capacity(n);
    for i in 0..n {
        let dt = if i == 0 { phase } else { 1. / 240. };
        (p, v) = flight.step(p, v, t, dt)?;
        t += dt;
        let depth = distance + (behind * p.x - height * p.z) / distance;
        let scale = 1440. / depth;
        let x = scale * p.y;
        let y = scale * (height * p.x + behind * p.z) / distance;
        let radius = scale * RADIUS;
        visible &= p.z >= 0. && depth > 0. && x.abs() + radius < 960. && y.abs() + radius < 540.;
        track.push([x, y, 2. * radius]);
    }
    Ok((track, visible && (n != 7 || p.x < 2.5)))
}

fn features(track: &[Pixel]) -> Features {
    // Symmetric sample times make the linear term orthogonal to both
    // constant and quadratic terms. Solve the remaining two by elimination.
    let n = track.len() as f64;
    let (mut s2, mut s4) = (0., 0.);
    let (mut a, mut b, mut c) = (DVec3::ZERO, DVec3::ZERO, DVec3::ZERO);
    for (i, p) in track.iter().enumerate() {
        let t = 2. * i as f64 / (n - 1.) - 1.;
        let row = DVec3::from_array(*p);
        s2 += t * t;
        s4 += t.powi(4);
        a += row;
        b += row * t;
        c += row * t * t;
    }
    let quad = (c * n - a * s2) / (n * s4 - s2 * s2);
    let intercept = (a - s2 * quad) / n;
    let slope = b / s2;
    let vertical = slope.y.max(1.);
    [
        intercept.y,
        slope.y,
        intercept.x,
        slope.x,
        quad.y / vertical,
        slope.x / vertical,
        a.z / n,
        slope.z,
    ]
}

#[derive(Serialize, Deserialize)]
struct Model {
    frames: usize,
    center: Features,
    scale: Features,
    weights: Vec<Pixel>,
    bias: Pixel,
}

impl Model {
    fn design(&self, row: Features) -> Vec<f64> {
        let x: Features = std::array::from_fn(|i| (row[i] - self.center[i]) / self.scale[i]);
        let mut design = Vec::with_capacity(TERMS);
        design.extend(x);
        for i in 0..x.len() {
            for &v in &x[i..] {
                design.push(x[i] * v);
            }
        }
        for i in 0..x.len() {
            for j in i..x.len() {
                for &v in &x[j..] {
                    design.push(x[i] * x[j] * v);
                }
            }
        }
        design
    }

    fn predict(&self, track: &[Pixel]) -> Result<Pixel> {
        if track.len() != self.frames
            || !track.iter().flatten().all(|x| x.is_finite())
            || self.weights.len() != TERMS
        {
            return Err("expected finite fixed-length camera track".into());
        }
        let mut predicted = self.bias;
        for (x, w) in self.design(features(track)).into_iter().zip(&self.weights) {
            for (y, c) in predicted.iter_mut().zip(w) {
                *y += x * c;
            }
        }
        Ok(predicted)
    }
}

// Fit only the small synthetic unit-test batch. Archived studies are checked
// below using the original coefficients, with no model selection or refit.
fn fixture_fit(tracks: &[Vec<Pixel>], targets: &[Shot]) -> Result<Model> {
    let f = tracks.iter().map(|t| features(t)).collect::<Vec<_>>();
    let n = f.len() as f64;
    let center = std::array::from_fn(|j| f.iter().map(|v| v[j]).sum::<f64>() / n);
    let scale = std::array::from_fn(|j| {
        (f.iter().map(|v| (v[j] - center[j]).powi(2)).sum::<f64>() / n)
            .sqrt()
            .max(1e-8)
    });
    let mut model = Model {
        frames: tracks[0].len(),
        center,
        scale,
        weights: vec![[0.; 3]; TERMS],
        bias: std::array::from_fn(|j| targets.iter().map(|t| t[j]).sum::<f64>() / n),
    };
    let design = f.into_iter().map(|v| model.design(v)).collect::<Vec<_>>();
    let means: Vec<_> = (0..TERMS)
        .map(|j| design.iter().map(|v| v[j]).sum::<f64>() / n)
        .collect();
    let mut gram: Vec<_> = (0..TERMS)
        .map(|i| {
            let mut row = vec![0.; i + 1];
            row[i] = 5.;
            row
        })
        .collect();
    for (mut row, y) in design.into_iter().zip(targets) {
        for (v, mean) in row.iter_mut().zip(&means) {
            *v -= mean;
        }
        for (i, (&x, w)) in row.iter().zip(&mut model.weights).enumerate() {
            for (v, z) in gram[i].iter_mut().zip(&row) {
                *v += x * z;
            }
            for j in 0..3 {
                w[j] += x * (y[j] - model.bias[j]);
            }
        }
    }
    kernel::solve(gram, &mut model.weights)?;
    for (w, mean) in model.weights.iter().zip(means) {
        for (b, x) in model.bias.iter_mut().zip(w) {
            *b -= x * mean;
        }
    }
    Ok(model)
}

#[test]
fn track_regression_and_saved_weights() -> Result<()> {
    let mut rng = Rng::new(71);
    let x = sample(&[[125., 15., 0., 3200., 8.]], &mut rng, 500);
    let mut tracks = Vec::with_capacity(x.len());
    for &shot in &x {
        let (track, visible) = project(shot, INITIAL, rng.uniform() / 240., 7, 3., 1.)?;
        assert!(visible && track.windows(2).all(|p| p[0][2] > p[1][2]));
        tracks.push(track);
    }
    let fit = fixture_fit(&tracks[..400], &x[..400])?;
    let model: Model = serde_json::from_slice(&serde_json::to_vec(&fit)?)?;
    let mut total = 0.;
    for (track, shot) in tracks[400..].iter().zip(&x[400..]) {
        let pred = model.predict(track)?;
        assert_eq!(pred, fit.predict(track)?);
        total += pred
            .iter()
            .zip(shot)
            .map(|(a, b)| (a - b).abs())
            .sum::<f64>();
    }
    assert!(total / 300. < 1.);
    assert!(model.predict(&tracks[0][..6]).is_err());
    assert!(model.predict(&[[f64::NAN; 3]; 7]).is_err());
    Ok(())
}

fn checked(path: &Path, expected: &str) -> Result<Vec<u8>> {
    let data = fs::read(path)?;
    assert_eq!(digest(&data), expected);
    Ok(data)
}

// The archived NPZs are pinned before opening. Only NumPy v1, little-endian
// float64 arrays and scalar int64 frame counts are needed for these fixtures.
fn restore(path: &Path, expected: &str) -> Result<Model> {
    let mut zip = zip::ZipArchive::new(Cursor::new(checked(path, expected)?))?;
    let mut array = |name: &str, layout: &str, shape: &str, n: usize| -> Result<Vec<u8>> {
        let mut data = Vec::new();
        zip.by_name(name)?.read_to_end(&mut data)?;
        assert_eq!(&data[..8], b"\x93NUMPY\x01\x00");
        let begin = 10 + u16::from_le_bytes(data[8..10].try_into()?) as usize;
        let header = std::str::from_utf8(&data[10..begin])?;
        assert!(
            header.contains(&format!("'descr': '{layout}'"))
                && header.contains("'fortran_order': False")
        );
        assert!(header.contains(&format!("'shape': {shape}")));
        assert_eq!(data.len() - begin, n * 8);
        Ok(data.split_off(begin))
    };
    let frames = i64::from_le_bytes(array("frames.npy", "<i8", "()", 1)?.try_into().unwrap());
    let mut floats = |name: &str, shape: &str, n: usize| -> Result<Vec<f64>> {
        let data = array(name, "<f8", shape, n)?;
        Ok(data
            .as_chunks::<8>()
            .0
            .iter()
            .copied()
            .map(f64::from_le_bytes)
            .collect())
    };
    let w = floats("weights.npy", "(3, 164)", 3 * TERMS)?;
    Ok(Model {
        frames: frames.try_into()?,
        center: floats("center.npy", "(8,)", 8)?.try_into().unwrap(),
        scale: floats("scale.npy", "(8,)", 8)?.try_into().unwrap(),
        bias: floats("bias.npy", "(3,)", 3)?.try_into().unwrap(),
        weights: (0..TERMS)
            .map(|i| std::array::from_fn(|j| w[j * TERMS + i]))
            .collect(),
    })
}

struct Trial {
    shot: Shot,
    phase: f64,
    paired: bool,
    jitter: [Pixel; 18],
}

fn check_scenario(
    model: &Model,
    coeff: Coefficients,
    trials: &[Trial],
    scenario: &Value,
) -> Result<f64> {
    use crate::score::Metric;
    let mut all: [Metric; 3] = Default::default();
    let mut paired: [Metric; 3] = Default::default();
    let behind = scenario["behind_m"].as_f64().unwrap();
    let height = scenario["height_m"].as_f64().unwrap();
    let sigma = scenario["sigma_px"].as_f64().unwrap();
    let mut within = 0;
    for trial in trials {
        let (mut track, visible) =
            project(trial.shot, coeff, trial.phase, model.frames, behind, height)?;
        if !visible {
            continue;
        }
        for (p, jitter) in track.iter_mut().zip(&trial.jitter) {
            for (value, noise) in p.iter_mut().zip(jitter) {
                *value += sigma * noise;
            }
        }
        let pred = model.predict(&track)?;
        let mut hit = true;
        for i in 0..3 {
            let label = trial.shot[i];
            all[i].add(Some(pred[i]), Some(label));
            if trial.paired {
                paired[i].add(Some(pred[i]), Some(label));
            }
            hit &= (pred[i] - label).abs() <= [3., 1.5, 1.5][i];
        }
        within += usize::from(hit);
    }
    assert_eq!(scenario["attempts"], trials.len());
    assert_eq!(scenario["within_targets"], within);
    let mut largest = 0_f64;
    for (i, (a, b)) in all.iter().zip(paired).enumerate() {
        let a = a.report(None);
        let b = b.report(None);
        assert_eq!(a["n"], scenario["visible"]);
        assert_eq!(b["n"], scenario["paired_tracks"]);
        for (field, value) in [
            ("median_abs", &a["median"]),
            ("p90_abs", &a["p90"]),
            ("paired_median_abs", &b["median"]),
        ] {
            let diff = value.as_f64().unwrap() - scenario[field][i].as_f64().unwrap();
            largest = largest.max(diff.abs());
        }
    }
    Ok(largest)
}

#[test]
#[ignore = "requires LEAD_EVIDENCE and the original camera files beside LEAD_REFERENCE_REPORT"]
fn archived_rear_camera_reports() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("LEAD_EVIDENCE").unwrap());
    let archive = PathBuf::from(std::env::var_os("LEAD_REFERENCE_REPORT").unwrap());
    let path = root.join("sources-v1/1-Trackman-Shots.csv");
    checked(
        &path,
        "9cda9a77d70246d9edac7caf1e5034e2670e789e547acf79fdf561210089e796",
    )?;
    let rows = evaluation::normalized_history(&path)?;
    let last = rows.iter().map(|r| r.day).max().unwrap();
    let (later, earlier): (Vec<&evaluation::Record<10>>, Vec<&evaluation::Record<10>>) =
        rows.iter().partition(|r| r.day == last);
    let x: Vec<Shot> = earlier
        .iter()
        .map(|r| r.values[..5].try_into().unwrap())
        .collect();
    let y: Vec<Shot> = earlier
        .iter()
        .map(|r| r.values[5..].try_into().unwrap())
        .collect();
    let coeff = fit_reference::fit(&x, &y, false)?;
    let mut phase = Rng::new(205);
    let mut noise = Rng::new(211);
    let mut trials = Vec::new();
    for row in &later {
        let shot = row.values[..5].try_into()?;
        for _ in 0..32 {
            let phase = phase.uniform() / 240.;
            let paired = project(shot, coeff, phase, 7, 3., 1.)?.1
                && project(shot, coeff, phase, 18, 3., 1.)?.1;
            let jitter = std::array::from_fn(|_| std::array::from_fn(|_| noise.normal()));
            trials.push(Trial {
                shot,
                phase,
                paired,
                jitter,
            });
        }
    }
    let mut largest = 0_f64;
    for (folder, reference, short, long) in [
        (
            "",
            "1ff1071acfc4d52e6d265b9f727dbc8e3f61dd42baae8f03385e928fcb108482",
            "cc48abf46e5fb0dd75bce3a6f3f4e02aefbd18ab62b2c593ce1b7ec7b5b95e3f",
            "45dbb8381764e9f95ebe6b960a247a150c644bd587cef32bc37ff021c1f7a2f9",
        ),
        (
            "wide",
            "b20cff9bb38389b98295627917643c221143ddfc358bfb2ff75606bc910aa481",
            "f4e131de991a68ce34fb63dcfeb3a545f6dfa55da01384949fdb72f13a0124c9",
            "5ed2279c2b54f810177ede45c666ac0520be2e227c916e39f4df08a31618afc9",
        ),
    ] {
        let dir = archive.parent().unwrap().join(folder);
        let report: Value = serde_json::from_slice(&checked(&dir.join("camera.json"), reference)?)?;
        assert_eq!(report["holdout"], last.to_string());
        assert_eq!(report["unique_launches"], later.len());
        assert_eq!(
            report["common_tracks"],
            trials.iter().filter(|t| t.paired).count()
        );
        let scenarios = report["scenarios"].as_array().unwrap();
        assert_eq!(scenarios.len(), 12);
        for (n, hash) in [(7, short), (18, long)] {
            let model = restore(&dir.join(format!("camera-{n}.npz")), hash)?;
            assert_eq!(model.frames, n);
            for scenario in scenarios.iter().filter(|s| s["frames"] == n) {
                largest = largest.max(check_scenario(&model, coeff, &trials, scenario)?);
            }
        }
    }
    eprintln!("24 archived camera scenarios, maximum median or p90 discrepancy {largest}");
    assert!(largest < 1e-5);
    Ok(())
}
