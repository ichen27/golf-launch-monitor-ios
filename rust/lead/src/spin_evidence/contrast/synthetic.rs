//! Deprecated MatrixSwing comparison. All estimators share the frames and
//! launch priors from each original synthetic condition. The labelled contact
//! is scored only after inference, independently of any phone measurements.
use super::{
    image::{blur, gray},
    json, parse, pose,
    rotation::Burst,
    template, BurstCamera, Result, Value, M, P, V,
};
use crate::{
    impact::contact::random::Rng,
    portrait::matrix::sample,
    spin_evidence::dual::{
        engine::render::appearance,
        scene::{Frame, Renderer, Swing},
        Camera,
    },
};
use std::collections::BTreeMap;

const SEED: u64 = 87_032_161;
const CLUBS: [&str; 3] = ["7i", "PW", "Driver"];
const CONDITIONS: [&str; 5] = ["known", "noisy", "gain", "difference", "difference_noisy"];
const SIZE: [usize; 2] = [860, 520];
type Estimates = BTreeMap<&'static str, P>;

pub struct Trial {
    pub burst: Burst,
    pub launch: [f64; 3],
    pub speed: f64,
    pub wood: bool,
}
pub fn render(index: usize, renderer: &Renderer) -> Result<(Trial, P)> {
    let seed = SEED + index as u64;
    let club = CLUBS[index % 3];
    let kind = ["full", "heel", "toe", "high-face", "low-face"][(index / 3) % 5];
    let repeat = index / 15;
    let scene = sample(club, kind, seed, false, None, None)?;
    let mut rng = Rng::new(seed + 297);
    let indoor = matches!(repeat, 1 | 2);
    let (appearance, _) = appearance("white", if indoor { "warm" } else { "day" }, &mut rng)?;
    let swing = Swing::matrix(&scene)?;
    let (s, c) = (20. + 26. * rng.uniform()).to_radians().sin_cos();
    let d = 2.15 + 0.5 * rng.uniform();
    let eye = V::new(
        -d * c,
        d * s * if repeat >= 2 { 1. } else { -1. },
        0.73 + (0.95 - 0.73) * rng.uniform(),
    );
    let front = (V::new(0.25, 0., 0.35) - eye).normalize();
    let side = V::Z.cross(front).normalize();
    let matrix = M::from_cols(side, front.cross(side), front).transpose();
    let cam = Camera {
        eye,
        matrix,
        focal: 1310. + 100. * rng.uniform(),
        width: 1920,
        height: 1080,
        readout: 0.002 + (0.00416 - 0.002) * rng.uniform(),
    };
    let [x, y, _] = cam.project(swing.origin);
    let origin = P::new(
        (x.round_ties_even() - 460.).clamp(0., 1060.),
        (y.round_ties_even() - 325.).clamp(0., 560.),
    );
    let phase = (rng.uniform() - 0.5) / 240.;
    let times: Vec<_> = (-4..=4).map(|i| i as f64 / 240. + phase).collect();
    let frame = Frame {
        indoor,
        seed: (seed % 100000) as u32,
        exposure: 0.00045 + (0.0018 - 0.00045) * rng.uniform(),
        samples: 5,
        crop: Some(origin.to_array().map(|v| v as usize)),
        shaft_length: parse(&scene["length"])?,
        wood_scale: 1.,
        appearance,
        ..Frame::default()
    };
    let mut images = Vec::new();
    for &t in &times {
        let rgba = renderer.frame(&cam, &swing, t, frame)?;
        if rgba.len() != SIZE[0] * SIZE[1] {
            return Err("expected an 860 by 520 rendered crop".into());
        }
        let light: Vec<_> = rgba
            .into_iter()
            .map(|[r, g, b, _]| gray([b, g, r]) as f64)
            .collect();
        let pixels = blur(&light, SIZE[0], 0.95, 2, false)
            .into_iter()
            .map(|v| {
                let grain = 3. * rng.normal();
                (v.round_ties_even() + grain).clamp(0., 255.) as u8
            })
            .collect();
        images.push(pixels);
    }
    let camera = BurstCamera::new(
        cam.focal / 2.,
        cam.matrix,
        eye.z - parse::<f64>(&scene["tee"])?,
        cam.readout,
        0.,
    )?;
    let burst = Burst {
        camera,
        ball: (P::new(x, y) - 0.5) / 2.,
        origin,
        images,
        times,
        width: SIZE[0],
        height: SIZE[1],
    };
    let [speed, loft, direction, _, _]: [f64; 5] = parse(&scene["shot"])?;
    let label = P::new(parse(&scene["side"])?, parse(&scene["height"])?);
    Ok((
        Trial {
            burst,
            launch: [speed, loft, direction],
            speed: parse(&scene["speed"])?,
            wood: club == "Driver",
        },
        label,
    ))
}

fn predict_with(
    index: usize,
    trial: &Trial,
    mut fit: impl FnMut(&Burst, [f64; 3], f64, bool) -> Result<Option<P>>,
    estimate: impl FnOnce(&Burst) -> Result<P>,
) -> Result<Estimates> {
    let mut out = BTreeMap::new();
    for name in CONDITIONS {
        let mut burst = trial.burst.clone();
        let mut speed = trial.speed;
        let mut launch = trial.launch;
        if name.ends_with("noisy") {
            let mut rng = Rng::new(87_051_199 + index as u64);
            for (v, sigma) in launch.iter_mut().zip([1.5, 0.7, 0.5]) {
                *v += rng.normal() * sigma;
            }
            let phase = rng.normal() * 0.0005;
            for t in &mut burst.times {
                *t -= phase;
            }
            speed += rng.normal() * 5.;
        } else if name == "gain" {
            for pixel in burst.images.iter_mut().flatten() {
                *pixel = (*pixel as f32 * 1.6) as u8;
            }
        }
        let hit = fit(&burst, launch, speed, name.starts_with("difference"))?;
        out.insert(name, hit.unwrap_or(P::NAN) * 1000.);
    }
    out.insert("template", estimate(&trial.burst)?);
    Ok(out)
}
pub fn predict(index: usize, trial: &Trial) -> Result<Estimates> {
    predict_with(
        index,
        trial,
        |burst, x, speed, difference| {
            let fit = pose::fit(
                burst,
                x,
                speed,
                trial.wood,
                pose::Options {
                    known_family: true,
                    difference,
                    ..pose::Options::default()
                },
            )?;
            Ok(fit.map(|p| P::new(p.parameters[0], p.parameters[1])))
        },
        |burst| {
            let v = template::estimate(burst, trial.speed, trial.wood)?;
            Ok(P::new(v[0], v[1]))
        },
    )
}

pub fn summarize(truth: &[P], estimates: &[P]) -> Result<Value> {
    if truth.len() != estimates.len() {
        return Err("expected paired estimates".into());
    }
    let mut reads = 0usize;
    let mut passed = 0usize;
    let (mut offset, mut center) = (P::ZERO, P::ZERO);
    for (&label, &estimate) in truth.iter().zip(estimates) {
        if estimate.is_finite() {
            reads += 1;
            let err = (label - estimate).abs();
            passed += usize::from(err.max_element() <= 5.);
            offset += err;
            center += label.abs();
        }
    }
    let mae = |sum: P| {
        (reads > 0).then(|| {
            (sum / reads as f64)
                .to_array()
                .map(|v| (v * 1000.).round_ties_even() / 1000.)
        })
    };
    Ok(
        json!({"attempts":truth.len(),"reads":reads,"mae_mm":mae(offset),"paired_center_mae_mm":mae(center),"within_5mm_both":passed}),
    )
}

pub fn benchmark() -> Result<Value> {
    let renderer = Renderer::new(SIZE[0], SIZE[1], true)?;
    let mut labels = vec![];
    let mut predictions = vec![];
    for i in 0..60 {
        let (trial, label) = render(i, &renderer)?;
        let mut row = predict(i, &trial)?;
        row.insert("center", P::ZERO);
        predictions.push(row);
        labels.push(label);
    }
    let mut results = json!({});
    for (k, name) in CLUBS.into_iter().chain(["all"]).enumerate() {
        let indices: Vec<_> = (0..60).filter(|i| k == 3 || i % 3 == k).collect();
        let truth: Vec<_> = indices.iter().map(|&i| labels[i]).collect();
        for &method in predictions[0].keys() {
            let estimates: Vec<_> = indices.iter().map(|&i| predictions[i][method]).collect();
            results[name][method] = summarize(&truth, &estimates)?;
        }
    }
    Ok(
        json!({"seed":SEED,"shots":labels.len(),"frame_rate":240,"units":["heel_to_toe_mm","height_mm"],
      "common_inputs":"Renderer calibration, ball position and club family",
      "known":"Pose with renderer launch, club speed and timing",
      "noisy":"Independent Gaussian SD 1.5 mph, 0.7 deg elevation, 0.5 deg direction, 5 mph club speed, 0.5 ms timing",
      "gain":"Known inputs with grayscale multiplied by 1.6 and clipped after rendering",
      "difference":"Known inputs with motion gradients in place of a bright highlight",
      "difference_noisy":"Motion gradients with the same noisy inputs",
      "template":"2D template with renderer club speed and timing",
      "center":"Always predict the renderer face origin","results":results}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_never_passes_and_center_uses_paired_rows() -> Result<()> {
        let truth = [[1., 3.], [17., -6.], [-10., 10.]].map(P::from_array);
        let pred = [[-4., 8.], [f64::NAN, -6.], [-5., 4.]].map(P::from_array);
        assert_eq!(
            summarize(&truth, &pred)?,
            json!({"attempts":3,"reads":2,"within_5mm_both":1,"mae_mm":[5.,5.5],"paired_center_mae_mm":[5.5,6.5]})
        );
        assert_eq!(
            summarize(&truth, &[P::NAN; 3])?,
            json!({"attempts":3,"reads":0,"within_5mm_both":0,"mae_mm":null,"paired_center_mae_mm":null})
        );
        Ok(())
    }
    #[test]
    fn noisy_priors_are_paired_and_gain_clips() -> Result<()> {
        let camera = BurstCamera::new(650., M::IDENTITY, 0.8, 0.003, 0.)?;
        let burst = Burst {
            camera,
            ball: P::new(400., 300.),
            images: vec![vec![100, 200]],
            times: vec![0.002],
            origin: P::ZERO,
            width: 2,
            height: 1,
        };
        let trial = Trial {
            burst,
            launch: [120., 12., 0.],
            speed: 81.,
            wood: false,
        };
        let mut calls = vec![];
        let result = predict_with(
            1,
            &trial,
            |burst, x, speed, difference| {
                calls.push((
                    burst.times[0],
                    x,
                    speed,
                    difference,
                    burst.images[0].clone(),
                ));
                Ok((!matches!(calls.len(), 2 | 5)).then_some(P::new(-0.013, 0.002)))
            },
            |_| Ok(P::new(12., 5.)),
        )?;
        let (mut phase, mut launch, mut speed) = (0., [0.; 3], 0.);
        for (i, (t, x, s, diff, image)) in calls.into_iter().enumerate() {
            assert_eq!(diff, i >= 3);
            if i == 1 {
                assert_ne!(t, 0.002);
                assert_ne!(x, trial.launch);
                assert_ne!(s, trial.speed);
                (phase, launch, speed) = (t, x, s);
            } else if i == 4 {
                assert_eq!((t, x, s), (phase, launch, speed));
            } else {
                assert_eq!((t, x, s), (0.002, trial.launch, trial.speed));
            }
            assert_eq!(image, if i == 2 { [160, 255] } else { [100, 200] });
        }
        assert_eq!(result["known"], P::new(-13., 2.));
        assert_eq!(result["template"], P::new(12., 5.));
        assert!(result["noisy"].is_nan());
        Ok(())
    }
}
