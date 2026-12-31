use super::*;
#[test]
fn body_mass_and_free_recoil_to_grip() -> Result<()> {
    let v = [V::new(1., 2., -3.); 21];
    assert!((segment_energy(&v, 78.)?.values().sum::<f64>() - 0.5 * 78. * 14.).abs() < 1e-8);
    assert!(segment_energy(&v, 0.).is_err());
    let event = json!({"pre_club_velocity_mps":[28.,1.,-1.],"post_club_velocity_mps":[22.,0.75,-3.],"effective_mass_kg":0.266,"post_club_j":0.5*0.266*(484.+0.75*0.75+9.)});
    let r = Reaction {
        body_j: 80.,
        work_j: 3.,
        soil_at: 0.004,
        coupling_s: 0.004,
        recovery_s: 0.065,
    };
    let mut last = -1.;
    for t in [-0.001, 0., 1e-8, 0.002, 0.006, 0.01, 0.6] {
        let (lag, shift) = r.at(t, &event)?;
        let free = Reaction { work_j: 0., ..r }.at(t, &event)?;
        assert!(t - lag > last);
        last = t - lag;
        if t <= 0. {
            assert_eq!((lag, shift), (0., V::ZERO));
        }
        if t < 0.004 {
            assert_eq!(lag, free.0);
        }
        if t == 0.6 {
            assert!(lag > free.0 && shift.length() < 1e-9);
        }
        if t == 1e-8 {
            let actual =
                point(&event["pre_club_velocity_mps"])? * (1. - lag / t) + to_rig(shift) / t;
            assert!(actual.abs_diff_eq(point(&event["post_club_velocity_mps"])?, 2e-5));
        }
    }
    assert!(Reaction { work_j: 100., ..r }.at(0., &event).is_err());
    let frames = check::ticks(true);
    assert!(check::ticks(false).iter().all(|t| frames.contains(t)));
    assert_eq!(
        frames
            .iter()
            .map(|&t| check::frame_name(t))
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        frames.len()
    );
    assert!(frames.contains(&324.125));
    assert_eq!(check::frame_name(4.), "004.png");
    Ok(())
}

#[cfg(unix)]
#[test]
#[ignore = "requires LEAD_PACKAGE and OpenUSD"]
fn released_iron_nonvariant_rebuild() -> Result<()> {
    let source =
        std::path::PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap()).join("Release");
    let scenario = read(&source.join("level.json"))?;
    let tmp = tempfile::tempdir()?;
    std::os::unix::fs::symlink(source.join("Rig"), tmp.path().join("Rig"))?;
    let generated = tmp.path().join("Range/Swing.usdc");
    let stats = write_swing(
        &source.join("Rig/animated/Iron.usdc"),
        &generated,
        &scenario,
        78.,
        0.,
        0.004,
        None,
    )?;
    assert_eq!(stats["coupling_ms"], 4);
    type Observations = BTreeMap<String, Vec<(f64, Vec<f64>)>>;
    let keys = |path: &Path| -> Result<Observations> {
        let layer = usdcat(
            path,
            Some("/Golfer/ClubAnimation,/Equipment/Head/Blade,/Equipment/Shaft/Tube"),
        )?;
        let mut out = BTreeMap::new();
        for p in prims(&layer)? {
            let channel = match p.path.as_str() {
                "/Golfer/ClubAnimation" => "translations.timeSamples",
                "/Equipment" => "xformOp:translate.timeSamples",
                "/Equipment/Head/Blade" | "/Equipment/Shaft/Tube" => "points.timeSamples",
                _ => continue,
            };
            let mut frames = Vec::new();
            for line in p
                .samples
                .get(channel)
                .ok_or("missing swing samples")?
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
            {
                let (key, coords) = line.split_once(':').ok_or("invalid swing sample")?;
                let t = key.parse::<f64>()?;
                let data =
                    if [323., 324. - 1. / 128., 324., 324. + 1. / 128., 325., 348.].contains(&t) {
                        numbers::<f64>(coords)?
                    } else {
                        vec![]
                    };
                frames.push((t, data));
            }
            out.insert(p.path, frames);
        }
        if out.len() != 4 {
            return Err("missing response channels".into());
        }
        Ok(out)
    };
    let expected = keys(&source.join("Range/Swing.usdc"))?;
    let actual = keys(&generated)?;
    for (name, frames) in expected {
        let rows = &actual[&name];
        assert_eq!(frames.len(), rows.len());
        for ((t, x), (s, y)) in frames.iter().zip(rows) {
            assert_eq!(t, s);
            assert_eq!(x.len(), y.len());
            let worst = x
                .iter()
                .zip(y)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max);
            assert!(worst < 1e-6, "{name} {t} {worst}");
        }
    }
    Ok(())
}
