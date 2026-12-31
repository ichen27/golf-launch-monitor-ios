use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn disjoint_color_trials_and_held_out_controls() -> Result<()> {
    let mut seeds = BTreeSet::new();
    for (split, repeats) in [
        ("train", 30),
        ("test", 6),
        ("foam", 3),
        ("practice", 12),
        ("confirm", 4),
    ] {
        let jobs = situations(split)?;
        let mut bins = BTreeMap::new();
        for job in &jobs {
            assert!(seeds.insert(job.seed));
            *bins.entry((job.color, job.light, job.indoor)).or_insert(0) += 1;
        }
        assert_eq!(bins.len(), 72);
        assert!(bins.values().all(|&x| x == repeats));
        assert_eq!(
            jobs.iter().filter(|r| r.miss).count(),
            if jobs[0].foam { 0 } else { jobs.len() / 6 }
        );
    }
    let data: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../../examples/color/trials.json"
    ))
    .map_err(err)?;
    let mut by_group = BTreeMap::new();
    let mut controls = 0;
    let mut confirm = [0; 3];
    seeds.clear();
    for row in &data {
        assert!(seeds.insert(row["seed"].as_u64().unwrap() as u32));
        *by_group.entry(row["group"].as_str().unwrap()).or_insert(0) += 1;
        for (j, k) in ["baseline", "filter", "final"].into_iter().enumerate() {
            let n = row[k]["localized"].as_u64().unwrap();
            assert!(n <= row["visible"].as_u64().unwrap());
            assert_eq!(row[k]["tracked"], n >= 5);
            if row["group"] == "confirm" && n >= 5 {
                confirm[j] += 1;
            }
        }
        if row["strike"] == false {
            controls += 1;
            assert_eq!(row["final"]["read"], false);
        }
    }
    assert_eq!(
        by_group,
        BTreeMap::from([
            ("test", 432),
            ("original", 140),
            ("foam", 216),
            ("confirm", 288)
        ])
    );
    assert_eq!(confirm, [20, 56, 267]);
    assert_eq!(controls, 86);
    Ok(())
}
#[test]
#[ignore = "original matrix and color archives, macOS CGL"]
fn archived_placement_pixels() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var("LEAD_ROUNDS").map_err(err)?);
    let renderer = Renderer::new(960, 540, true)?;
    let mut cases = vec![];
    for (folder, i) in [
        ("test", 0),
        ("test", 11),
        ("foam", 23),
        ("confirm", 9),
        ("practice", 71),
    ] {
        let row = situations(folder)?[i];
        cases.push((
            row.prepare()?,
            root.join(format!("colors/data/{folder}/{}.npz", row.seed)),
        ));
    }
    let plan = matrix::plan("test")?;
    for job in [&plan[0], plan.iter().find(|r| r.3).unwrap(), &plan[978]] {
        cases.push((
            shot(job, false)?,
            root.join(format!("matrix/data/test/{}.npz", job.0)),
        ));
    }
    for (mut seq, path) in cases {
        let old = Clip::read(&path)?;
        // The first white/color set predates the foam flag, and the first
        // foam set predates randomized markings. These are known properties
        // of the two saved panels. Require explicit tags on later clips.
        let mut attributes = old.info.clone();
        match seq.frame.seed {
            3_200_000..=3_200_431 => {
                attributes
                    .as_object_mut()
                    .unwrap()
                    .entry("foam")
                    .or_insert(json!(false));
                attributes
                    .as_object_mut()
                    .unwrap()
                    .entry("marking")
                    .or_insert(json!(0));
            }
            3_300_000..=3_300_215 => {
                attributes
                    .as_object_mut()
                    .unwrap()
                    .entry("marking")
                    .or_insert(json!(5));
            }
            _ => {}
        }
        for k in [
            "club", "seed", "cm", "angle", "miss", "color", "light", "foam", "mat", "marking",
            "inside", "start",
        ] {
            assert_eq!(seq.info[k], attributes[k], "{} {k}", path.display());
        }
        for k in ["exposure", "offset"] {
            assert!((number(&seq.info, k)? - number(&old.info, k)?).abs() < 1e-12);
        }
        let lens = Lens::parse(&old.info["camera"])?;
        assert!(lens.camera.eye.distance(seq.lens.camera.eye) < 1e-12);
        seq.stop = seq.start + old.frames.len() as i32;
        let result = detailed(&seq, &renderer)?;
        assert_eq!(result.frames.len(), old.frames.len());
        let mut error = 0u64;
        let mut max = 0_f64;
        for i in 0..old.frames.len() {
            let a = decode(&old.frames[i])?.0;
            let b = decode(&result.frames[i])?.0;
            error += a
                .iter()
                .zip(b)
                .map(|(x, y)| x.abs_diff(y) as u64)
                .sum::<u64>();
            for (x, y) in old.truth[i].iter().zip(result.truth[i]) {
                max = max.max((x - y).abs());
            }
        }
        let mean = error as f64 / (old.frames.len() * 960 * 540 * 3) as f64;
        eprintln!(
            "{} frames {} mean RGB delta {mean} label max {max}",
            seq.frame.seed,
            old.frames.len()
        );
        assert!(mean < 2. && max < 0.01);
    }
    Ok(())
}

#[test]
#[ignore = "18 OpenGL exposures on rolling, distorted synthetic cameras"]
fn rolling_camera_centers() -> Result<()> {
    let render = Renderer::new(960, 540, true)?;
    for shot in [
        [136., 11., 3., 2400., 0.],
        [95., 18., -4., 4000., 7.],
        [65., 34., 2., 6500., 11.],
    ] {
        let s = Swing::inferred(shot, Air::default(), false, true)?;
        for (cm, a) in [(5., 0.), (30., 45.), (90., 90.)] {
            let c = Lens::placement(cm, a, &mut Rng::new(18))?;
            for t in [-0.028, 0.012] {
                let frame = Frame {
                    indoor: a == 45.,
                    seed: 902003,
                    exposure: 0.0004,
                    samples: 5,
                    distortion: c.k1,
                    ..Frame::default()
                };
                let pixels = render.frame(&c.camera, &s, t, frame)?;
                assert_eq!(pixels.len(), 960 * 540);
                let [x, y, _, _] = c.observation(&s, t);
                let mut sum = V::ZERO;
                for (i, p) in pixels.iter().enumerate() {
                    sum += V::new((i % 960) as f64, (i / 960) as f64, 1.) * p[3] as f64;
                }
                assert!(sum.z > 1000.);
                let delta = (sum / sum.z - V::new(x, y, 1.)).abs();
                assert!(delta.max_element() <= 0.55, "{cm} {a} {t}: {delta:?}");
            }
        }
    }
    Ok(())
}
#[test]
#[ignore = "Renderer and JPEG equivalence for a station change"]
fn rear_height_keeps_every_other_draw() -> Result<()> {
    let renderer = Renderer::new(960, 540, false)?;
    let source = rear::rear_clip(&Pool::default(), "benchmark", 0, &renderer)?;
    let h = source.info["camera"]["eye"][2].as_f64().unwrap();
    let same = rear_height(&renderer, &source.info, h)?;
    assert!(source.frames == same.frames);
    assert_eq!(source.truth, same.truth);
    let low = rear_height(&renderer, &source.info, 0.10)?;
    assert_eq!(low.info["camera"]["eye"][2], 0.10);
    assert_eq!(source.info["shot"], low.info["shot"]);
    assert_ne!(source.truth[0][1], low.truth[0][1]);
    Ok(())
}
