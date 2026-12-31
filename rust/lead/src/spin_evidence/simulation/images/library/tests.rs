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
        for k in [
            "club", "seed", "cm", "angle", "miss", "color", "light", "foam", "mat", "marking",
            "inside", "start",
        ] {
            assert_eq!(seq.info[k], old.info[k], "{} {k}", path.display());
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
