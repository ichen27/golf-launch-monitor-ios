use super::*;

fn fixture(version: usize) -> Value {
    let width = if version == 1 { 57 } else { 67 };
    let layers = |n, m| {
        [n, 64, 48, m]
            .windows(2)
            .map(|s| {
                let (n, m) = (s[0], s[1]);
                let mut w = vec![vec![0.; n]; m];
                w[0] = (1..=n).map(|i| i as f64 / (10. * n as f64)).collect();
                // Nonzero signed rows exercise hidden ReLU, final sign and bias.
                w[1][n - 1] = -0.23;
                let mut bias = vec![0.; m];
                bias[1] = -0.017;
                json!({"weights":w,"bias":bias})
            })
            .collect::<Vec<_>>()
    };
    let mut pair = json!({"delivery":layers(width,7),"correction":layers(width+12,2)});
    pair["modelID"] = json!(schema::fingerprint(&pair));
    pair["version"] = json!(version);
    pair
}
#[test]
fn export_both_shared_versions_and_verify_native_cpu_on_mac() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("SharedImpact.json");
    for version in [1, 2] {
        let model = fixture(version);
        let directory = temp.path().join(format!("v{version}"));
        fs::write(&source, serde_json::to_vec(&model)?)?;
        let report = export_archived(&source, &directory)?;
        let count = if version == 1 { 318 } else { 358 };
        assert_eq!(
            report["delivery"]["probes"].as_u64().unwrap()
                + report["correction"]["probes"].as_u64().unwrap(),
            count
        );
        for name in ["delivery", "correction"] {
            let file = directory.join(format!("{name}.mlmodel"));
            let net = Network::new(&model, name)?;
            let mut bytes = fs::read(file)?;
            net.reload(&bytes)?;
            bytes[1] ^= 1;
            assert!(net.reload(&bytes).is_err());
            #[cfg(target_os = "macos")]
            assert!(report[name]["cpu_error"].as_f64().unwrap() <= 2e-5);
        }
        assert!(export_archived(&source, &directory).is_err());
        eprintln!("Core ML v{version} {report}");
    }
    Ok(())
}
#[test]
fn reject_partial_swapped_or_tampered_exports() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("input.json");
    let out = temp.path().join("pair");
    let valid = fixture(2);
    for name in ["version", "correction", "modelID"] {
        let mut invalid = valid.clone();
        invalid[name] = fixture(1)[name].clone();
        fs::write(&source, serde_json::to_vec(&invalid)?)?;
        assert!(export_archived(&source, &out).is_err());
        assert!(!out.exists());
    }
    assert!(peak(&[vec![1.]], &[vec![0.]]).is_err());
    assert!(peak(&[vec![f32::NAN]], &[vec![0.]]).is_err());
    Ok(())
}
