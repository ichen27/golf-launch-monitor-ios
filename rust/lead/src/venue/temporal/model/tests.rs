use super::*;
use crate::impact::contact::random::Rng;
#[test]
fn train_only_and_occlusion() -> Result<()> {
    let d = tempfile::tempdir()?;
    let dir = d.path().join("train");
    fs::create_dir(&dir)?;
    let file = dir.join("bank.npz");
    let mut f = Writer::create(&file)?;
    f.int_array("cover", &[1, 6], &[44, 95, 95, 4, 195, -1])?;
    f.finish()?;
    let mut a = json!({"split":"train","frames":90,"ticks":vec![0;90],"frame":44,"kind":"strike"});
    let states = |a: &Value, p: &str| labels(std::slice::from_ref(a), p, &file);
    assert_eq!(states(&a, "original")?[46], 4);
    assert_eq!(states(&a, "covered")?[46], 2);
    a["kind"] = json!("whiff");
    for i in 80..90 {
        a["ticks"][i] = json!(4)
    }
    let y = states(&a, "covered")?;
    assert_eq!([y[50], y[70], y[85]], [3, 1, 0]);
    a["split"] = json!("test");
    assert!(states(&a, "original").is_err());
    Ok(())
}
#[test]
fn portable_six_state_model_and_rejected_nodes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("model.npz");
    let mut rng = Rng::new(3);
    let rows: Vec<Window> = (0..230)
        .map(|_| std::array::from_fn(|i| if i < 22 { rng.normal() as f32 } else { 0. }))
        .collect();
    let y: Vec<_> = (0..rows.len()).map(|i| i % 6).collect();
    let model = Forest::fit(&rows, &y, 22)?;
    model.save(&path)?;
    assert!(model.save(&path).is_err());
    let restored = Forest::load(&path)?;
    for row in &rows {
        let p = restored.predict(row)?;
        assert_eq!(p, model.predict(row)?);
        assert!((p.iter().sum::<f64>() - 1.).abs() < 1e-10)
    }
    assert!(restored.predict(&[0.]).is_err());
    assert!(restored.predict(&[f32::NAN; 22]).is_err());
    assert!(Forest::fit(&rows, &vec![0; rows.len()], 22).is_err());
    for (j, bad) in [
        (0, 0.),
        (0, 1e5),
        (2, -1.),
        (2, 0.5),
        (2, INPUTS as f64),
        (4, f64::NAN),
    ] {
        let mut tree = restored.trees()[0].clone();
        tree[0][j] = bad;
        assert!(Forest::checked(vec![tree]).is_err())
    }
    let mut leaf = *restored.trees()[0].last().unwrap();
    leaf[4] = -1.;
    assert!(Forest::checked(vec![vec![leaf]]).is_err());
    Ok(())
}
#[test]
fn contact_phases_and_threshold_tie() -> Result<()> {
    let poses = (0..27).collect::<Vec<_>>();
    for kind in ["practice", "whiff"] {
        assert!(!target(&poses, 17.95, kind)?.contains(&STRIKE))
    }
    let y = target(&poses, 17.95, "strike")?;
    assert_eq!(
        y.iter()
            .enumerate()
            .filter_map(|(i, &v)| (v == STRIKE).then_some(i))
            .collect::<Vec<_>>(),
        [19, 20, 21, 22, 23]
    );
    assert!(target(&poses, 17.95, "other").is_err());
    let mut probabilities = [0.; 205];
    probabilities[11] = 0.44;
    probabilities[66] = 0.62;
    probabilities[133] = 0.62;
    let mut counts = Counts::default();
    counts.update(&probabilities, &[64.5])?;
    assert_eq!(counts.0[0], [1, 0, 2]);
    assert_eq!(choose(&counts.0), 15);
    assert_eq!(choose(&[[1, 0, 0], [1, 0, 0], [0, 1, 0]]), 1);
    Ok(())
}
#[test]
fn archived_models_and_development_thresholds() -> Result<()> {
    let Some(path) = std::env::var_os("LEAD_TEMPORAL_MODELS") else {
        return Ok(());
    };
    let root = Path::new(&path);
    let models = load_models(&root.join("models"))?;
    let report = tune(root, &models)?;
    assert_eq!(report, load(&root.join("models/thresholds.json"))?);
    Ok(())
}
#[test]
fn archived_training_rows() -> Result<()> {
    let Some(path) = std::env::var_os("LEAD_TEMPORAL_TRAIN") else {
        return Ok(());
    };
    let root = Path::new(&path);
    let stats = fit::training(root)?.stats();
    let saved = load(&root.join("models/training.json"))?;
    for key in ["rows", "states"] {
        assert_eq!(stats[key], saved[key])
    }
    Ok(())
}
