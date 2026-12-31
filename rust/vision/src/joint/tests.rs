use super::*;
#[test]
fn independent_peaks_clipping_and_invalid_values() -> Result<()> {
    let mut p = vec![0.; 6 * CELLS];
    let i = 26;
    for (j, x) in [2., 0.5, -0.5, -1., 0., 0.].into_iter().enumerate() {
        p[j * CELLS + i] = x;
    }
    for (j, x) in [1., -0.25, 0.5].into_iter().enumerate() {
        p[(3 + j) * CELLS + 7] = x;
    }
    let [a, b] = decode(&p)?;
    assert_eq!((a.x, a.y, b.x, b.y), (23.5, 7.5, 57.5, 7.5));
    assert!(a.confidence > 0.5 && b.confidence > 0.5);
    p[4 * CELLS + 7] = -10.;
    assert_eq!(decode(&p)?[1].confidence, 0.);
    p[i] = f32::NAN;
    assert!(decode(&p).is_err());
    assert!(decode(&[]).is_err());
    Ok(())
}
#[test]
fn coverage_includes_missing_and_excluded() {
    let mut score = Score::default();
    assert!(score.report()["mae_px"].is_null());
    for (x, y, valid, confidence) in [(10., 20., 1., 0.9), (30., 55., 1., 0.1), (0., 0., 0., 0.95)]
    {
        score.add([x as f32, y as f32, valid], Estimate { x, y, confidence });
    }
    assert_eq!(
        score.report(),
        json!({"eligible":2,"read":1,"within_5px":1,"mae_px":0.0,"excluded":1,"on_excluded":1})
    );
    assert!(
        matches!(samples(Path::new("absent"),"test"),Err(e) if e.to_string().contains("only train and dev"))
    );
}
#[test]
fn two_head_geometry() -> Result<()> {
    let frames = vec![
        json!({"head":[0,0,2],"ball":[0.2,0.1,2],"face":[[1,0,0],[0,1,0],[0,0,1]],"shaft":[0,-1,0]});
        27
    ];
    let mut shot = json!({"cameras":{"lead":{"width":192,"height":192,"matrix":[[1,0,0],[0,1,0],[0,0,1]],"eye":[0,0,0],"focal":600}},"frames":frames});
    shot["frames"][13]["head"] = json!([0, 0, -1]);
    shot["frames"][14]["head"] = json!([2, 0, 2]);
    shot["frames"][15]["head"] = json!([0.05, 0.1, 2]);
    shot["frames"][12]["ball"] = json!([0, 0, 2]);
    let labels = joint_points(&shot, "lead")?;
    assert_eq!(labels[0][1][2], 0.);
    assert_eq!(labels[11][0], [155.5, 65.5, 1.]);
    assert_eq!(labels[12][0][2], 0.);
    assert_eq!(labels[13][1][2] + labels[14][1][2], 0.);
    assert_eq!(labels[15][1], [110.5, 65.5, 1.]);
    Ok(())
}
#[test]
fn two_head_fit_and_reload() -> Result<()> {
    let data = Samples {
        images: vec![127; 2 * 6 * 96 * 96],
        labels: vec![[[15., 20., 1.], [80., 120., 1.]], [[0.; 3]; 2]],
        views: vec![1, 2],
    };
    let (m, loss) = train(data, Device::Cpu, 1)?;
    assert!(loss[0] > 0.);
    let temp = tempfile::tempdir()?;
    let file = temp.path().join("joint.pt");
    weights::save(&file, m.store.variables().into_iter().collect())?;
    write(
        &temp.path().join("training.json"),
        &json!({"weights":digest(&file)?}),
    )?;
    let model = Model::load(temp.path(), Device::Cpu)?;
    let p = Tensor::zeros([1, 6, 96, 96], (Kind::Float, Device::Cpu));
    assert!(m.forward(&p, false)?.equal(&model.forward(&p, false)?));
    fs::write(file, "changed")?;
    assert!(Model::load(temp.path(), Device::Cpu).is_err());
    Ok(())
}
#[test]
#[ignore = "archived development clips and original joint checkpoint"]
fn original_camera_scores() -> Result<()> {
    tch::set_num_threads(2);
    let root = std::path::PathBuf::from(std::env::var("LEAD_RTX")?);
    let dir = std::path::PathBuf::from(std::env::var("LEAD_JOINT")?);
    let got = development(&root, &dir, Device::Cpu)?;
    let want = data::read(&dir.join("development.json"))?;
    eprintln!("joint development {got}");
    for v in VIEWS {
        for k in HEADS {
            for field in ["eligible", "read", "within_5px", "excluded", "on_excluded"] {
                assert_eq!(got[v][k][field], want[v][k][field], "{v}/{k}/{field}");
            }
            assert!(
                (got[v][k]["mae_px"].as_f64().unwrap() - want[v][k]["mae_px"].as_f64().unwrap())
                    .abs()
                    < 1e-4
            );
        }
    }
    Ok(())
}
