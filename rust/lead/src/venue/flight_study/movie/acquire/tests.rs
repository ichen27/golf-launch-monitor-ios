use super::*;
#[test]
fn require_explicit_mode_and_distinct_sensor_views() {
    let check = |flags: &str| {
        let args = format!("release profiles output --views {flags}")
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        Config::parse(&args).is_ok()
    };
    assert!(check("lead --check-only"));
    assert!(check("behind trail --venue Fairway --probe --prepare"));
    for invalid in [
        "lead",
        "lead lead --prepare",
        "high --prepare",
        "trail --venue Other --prepare",
        "behind --spp 0 --check-only",
        "trail --check-only --kit-port 4242",
    ] {
        assert!(!check(invalid));
    }
}
#[test]
#[ignore = "requires native OpenUSD, LEAD_PACKAGE and historical development cameras"]
fn original_development_clock_and_kit_layers() -> Result<()> {
    let package = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
    let profiles = package.join("../../DevelopmentCameras/profiles.json");
    let release = package.join("Release");
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("Kit camera");
    for (venue, view) in [
        ("Home", "behind"),
        ("Bay", "trail"),
        ("Fairway", "lead"),
        ("Range", "lead"),
    ] {
        let args = [
            release.to_str().unwrap(),
            profiles.to_str().unwrap(),
            out.to_str().unwrap(),
            "--venue",
            venue,
            "--views",
            view,
            "--prepare",
        ]
        .map(str::to_owned);
        let capture = Capture::checked(Config::parse(&args)?)?;
        let dir = out.with_file_name(format!("Kit {venue}"));
        let batch = capture.batch(&dir, true)?;
        assert_eq!(
            super::super::validate_render(&batch.receipt, &capture.profiles[view], view)?,
            128
        );
        let layer = dir.join("camera.usda");
        let source = tool::usdcat(&layer, Some("/World/ShotBall"))?;
        let samples = tool::channel::<3>(&source, "translate")?;
        if matches!(venue, "Home" | "Bay") {
            let event = &batch.receipt["indoor_contact"];
            let t = number(&event["tick"])?;
            assert!(
                (t - if venue == "Home" {
                    336.9112
                } else {
                    345.558548
                })
                .abs()
                    < 1e-3
            );
            assert!(source.contains("visibility = \"inherited\""));
            assert!(interpolate(&samples, t)
                .abs_diff_eq(crate::venue::point(&event["position_m"])?, 1e-8));
        }
        for record in list(&batch.receipt["records"])? {
            let t = number(&record["mid"])?;
            assert!(
                interpolate(&samples, t).abs_diff_eq(crate::venue::point(&record["ball_m"])?, 1e-8),
                "{venue} {t}"
            );
        }
        let request = &batch.requests[0];
        assert!(string(&request["usd_file"])?.contains("Kit%20"));
        let layer =
            Path::new(string(&request["render_settings"]["output_folder"])?).join("scene.usda");
        let retimed = tool::usdcat(&layer, Some("/World/ShotBall"))?;
        let keys = tool::channel::<3>(&retimed, "translate")?;
        let offset = 1. - number(&batch.receipt["records"][0]["ticks"][0])?;
        assert_eq!(keys.len(), samples.len());
        for ((t, p), (k, q)) in keys.iter().zip(samples) {
            assert!((*t - k - offset).abs() < 1e-8);
            // Retiming the USD layer can add a final floating-point ulp.
            assert!(V::from_array(*p).abs_diff_eq(V::from_array(q), 1e-10));
        }
    }
    Ok(())
}
