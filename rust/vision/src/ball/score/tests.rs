use super::*;

#[test]
fn regulation_launch_and_practice_controls_have_separate_denominators() {
    let live =
        json!({"miss":false,"tracked":true,"visible":6,"foam":false,"read":true,"passed":true});
    let practice =
        json!({"miss":false,"tracked":true,"visible":9,"foam":true,"read":false,"passed":false});
    let control = json!({"miss":true,"linked":true});
    assert_eq!(
        shots(&[&live, &practice, &control]),
        json!({"strikes":2,"tracked":2,"visible_five":2,"regulation":1,"read":1,"passed":1,"outside":0,"controls":1,"false_links":1})
    );
    assert!(quantile(&[], 0.5).is_none());
    assert_eq!(quantile(&[[1.; 4], [3.; 4]], 0.5), Some([2.; 4]));
}
#[test]
#[ignore = "full archived color and matrix reports"]
fn published_group_counts() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_ROUNDS")?);
    for (file, shots) in [("colors/score.json", false), ("matrix/final.json", true)] {
        let data: Value = serde_json::from_slice(&fs::read(root.join(file))?)?;
        if shots {
            assert_eq!(
                report(
                    &data["trials"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .collect::<Vec<_>>()
                ),
                data
            );
        } else {
            assert_eq!(
                colors(&data["clips"].as_array().unwrap().iter().collect::<Vec<_>>()),
                data["summary"]
            );
        }
    }
    Ok(())
}
#[test]
#[ignore = "pre-curriculum held-out RGB archives and original frozen detectors"]
fn archived_decisions() -> Result<()> {
    let root = PathBuf::from(std::env::var("LEAD_ROUNDS")?);
    tch::set_num_threads(1);
    for (file, weights, shots) in [
        ("colors/score.json", "colors/foam.pt", false),
        ("matrix/final.json", "matrix/shots.pt", true),
    ] {
        let data: Value = serde_json::from_slice(&fs::read(root.join(file))?)?;
        let net = BallNet::load(&root.join(weights), Device::Cpu)?;
        let mut n = 0;
        let rows = data[if shots { "trials" } else { "clips" }]
            .as_array()
            .unwrap();
        for r in rows.iter().step_by(17) {
            if r["group"] == "original" {
                continue;
            }
            let folder = if shots {
                root.join("matrix/data/test")
            } else {
                root.join("colors/data").join(r["group"].as_str().unwrap())
            };
            let path = folder.join(format!("{}.npz", r["seed"]));
            let result = predict(
                &net,
                &path,
                if shots {
                    Protocol::Shots
                } else {
                    Protocol::Color(true)
                },
            )?;
            assert_eq!(&result, r, "{}", path.display());
            n += 1;
        }
        assert!(n > 25);
        eprintln!("{file}: {n} replayed trial rows");
    }
    Ok(())
}
