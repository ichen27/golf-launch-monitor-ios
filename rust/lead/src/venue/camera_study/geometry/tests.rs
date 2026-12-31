use super::*;
fn close(x: f64, y: f64, tol: f64) {
    assert!((x - y).abs() < tol, "{x} vs {y}");
}
fn upright(tee: f64, scan: f64) -> (Value, Value) {
    let meta = json!({"mode":"portrait","focal":677,"offset":[76,575],"scan":scan,"eye":[-2.5,-0.48,0.9],
        "matrix":[[0,1,0],[0,0,1],[1,0,0]]});
    let law = Dynamics::new([90., 17., -4., 5200., -12.], Air::Regulation(INITIAL)).unwrap();
    let mut track = vec![];
    for i in 6..12 {
        let time = (i as f64 - 5.5) / FPS;
        let mut dt = time;
        let mut sample = [0.; 5];
        for _ in 0..5 {
            let d = law.step(V::ZERO, law.initial().velocity, 0., dt).unwrap().0;
            let z = d.x + 2.5;
            let u = 269.5 + 677. * (d.y + 0.48) / z - 76.;
            let v = 479.5 - 677. * (d.z + RADIUS + tee - 0.9) / z - 575.;
            sample = [i as f64, u, v, 2. * RADIUS * 677. / z, 0.95];
            dt = time - scan * (u + 76. - 269.5) / 540.;
        }
        track.push(sample);
    }
    let values = [89., 17.3, -3.9, 73., 23., 2., -1., -3., 7., 2., 5200., -12.];
    let mut station = vec![0.; 128];
    station[..12].copy_from_slice(&values);
    station[15] = 5.6;
    station[36] = 1000. * tee;
    station[37] = -0.48;
    (
        json!({"values":values,"station":station,"track":track}),
        meta,
    )
}
#[test]
fn behind_signed_launch_timing_weighting_and_fallback() {
    for (tee, scan) in [(0.035, 0.003), (0., 0.), (0.102, 0.003)] {
        let (raw, meta) = upright(tee, scan);
        let revised = behind(&raw, &meta).unwrap();
        for k in ["station", "track"] {
            assert_eq!(revised[k], raw[k]);
        }
        for i in 3..12 {
            assert_eq!(revised["values"][i], raw["values"][i]);
        }
        for (i, (v, t)) in [(90., 0.1), (17., 0.05), (-4., 0.03)]
            .into_iter()
            .enumerate()
        {
            close(revised["values"][i].as_f64().unwrap(), v, t);
        }
    }
    let (raw, meta) = upright(0.035, 0.003);
    let mut noisy = raw.clone();
    noisy["track"][2][1] = json!(raw["track"][2][1].as_f64().unwrap() + 2.);
    noisy["track"][2][4] = json!(0.2);
    close(
        behind(&noisy, &meta).unwrap()["values"][0]
            .as_f64()
            .unwrap(),
        90.,
        0.25,
    );
    for (k, v) in [
        ("mode", json!("horizontal")),
        ("foam", json!(true)),
        ("k1", json!(0.2)),
        ("scan", json!(-0.1)),
        ("focal", json!(0)),
        ("matrix", json!(vec![vec![0; 3]; 3])),
    ] {
        let mut m = meta.clone();
        m[k] = v;
        assert!(behind(&raw, &m).is_none());
    }
    for i in [38, 39] {
        let mut bad = raw.clone();
        bad["station"][i] = json!(1);
        assert!(behind(&bad, &meta).is_none());
    }
    let mut bad = raw.clone();
    bad["values"][0] = json!(55);
    assert!(behind(&bad, &meta).is_none());
    let mut bad = raw.clone();
    bad["track"][1][2] = json!(raw["track"][1][2].as_f64().unwrap() + 20.);
    assert!(behind(&bad, &meta).is_none());
    for k in ["values", "station", "track"] {
        let mut bad = raw.clone();
        bad[k] = Value::Null;
        assert!(behind(&bad, &meta).is_none());
    }
}
#[test]
fn trail_signed_launch_without_render_pose_or_spin() {
    let m = json!({"up":[0.,0.96,-0.28],"height":0.9,"tee":0,"k1":0,"focal":677.,
        "ball":{"x":479.5,"y":375.},"target":{"x":580.,"y":248.}});
    let sensor = Sensor::from(&m).unwrap();
    let law = Dynamics::new([100., 14., -3., 0., 0.], Air::Law(&trail_law)).unwrap();
    let v = law.initial().velocity;
    let a = law.acceleration(v, 0.);
    let track: Vec<_> = (1..18)
        .map(|i| {
            let t = i as f64 / FPS;
            let p = sensor.project(v * t + 0.5 * a * t * t);
            json!({"time":0.12+t,"pixel":{"x":p.x,"y":p.y},"diameter":p.z})
        })
        .collect();
    let mut raw = json!({"track":track,"launch":{"mph":99,"elevation":14.4,"direction":-2.9,"impactSeconds":0.12}});
    let saved = trail(&raw, &m).unwrap();
    let launch = &saved["launch"];
    for (k, v, t) in [
        ("mph", 100., 0.1),
        ("elevation", 14., 0.03),
        ("direction", -3., 0.03),
        ("impactSeconds", 0.12, 0.0001),
        ("medianPixelError", 0., 0.1),
    ] {
        close(launch[k].as_f64().unwrap(), v, t);
    }
    raw["spin"] = json!({"rpm":11000,"axisDegrees":-35});
    raw["club"] = json!({"speed":40});
    let mut ignored = m.clone();
    ignored["eye"] = json!([25, 50, 100]);
    ignored["matrix"] = Value::Null;
    ignored["scan"] = json!(0.02);
    let actual = trail(&raw, &ignored).unwrap();
    assert_eq!(actual["launch"], *launch);
    for k in ["spin", "club", "track"] {
        assert_eq!(actual[k], raw[k]);
    }
    for (k, v) in [
        ("foam", json!({})),
        ("screenEdge", json!(true)),
        ("k1", json!(0.2)),
        ("matStart", json!({"x":10})),
    ] {
        let mut other = m.clone();
        other[k] = v;
        assert!(trail(&raw, &other).is_none());
    }
    let mut bad = raw.clone();
    bad["track"].as_array_mut().unwrap().reverse();
    assert!(trail(&bad, &m).is_none());
    bad = raw.clone();
    bad["track"][2]["diameter"] = Value::Null;
    assert!(trail(&bad, &m).is_none());
    raw["launch"]["mph"] = json!(65);
    assert!(trail(&raw, &m).is_none());
}

fn example(direction: f64) -> (V, Value, Vec<(usize, P)>) {
    let (s, c) = 58f64.to_radians().sin_cos();
    let rest = V::new(319.5, 269.5, 17.);
    let m = json!({"height":1.9*s+RADIUS,"tee":0.,"focal":760.,"k1":0.,"readout":0.003,"exposure":0.0015});
    let (up, f) = 16f64.to_radians().sin_cos();
    let (right, forward) = direction.to_radians().sin_cos();
    let velocity = 54. * V::new(f * forward, f * right, up);
    let track = (4..10)
        .map(|j| {
            let mut xy = P::new(0., 269.5);
            for _ in 0..10 {
                let t = (j as f64 - 3.4) / FPS + 0.003 * (xy.y - 269.5) / 540.;
                let p = velocity * t - V::Z * 4.903325 * t * t;
                let depth = 1.9 - c * p.y - s * p.z;
                xy = P::new(479.5, 269.5) + 760. * P::new(p.x - 0.4, s * p.y - c * p.z) / depth;
            }
            (j, xy)
        })
        .collect();
    (rest, m, track)
}
#[test]
fn lead_sign_rolling_scan_and_clutter() -> Result<()> {
    for direction in [-4., 3.] {
        let (rest, m, mut track) = example(direction);
        let solved = lead::solve(3, rest, &m, &track)?.unwrap();
        for (k, v, t) in [
            ("speed_mps", 54., 0.8),
            ("azimuth_deg", direction, 0.6),
            ("elevation_deg", 16., 0.6),
        ] {
            close(solved[k].as_f64().unwrap(), v, t);
        }
        close(
            solved["lead_recovery"]["impact_seconds"].as_f64().unwrap(),
            3.4 / FPS,
            0.0001,
        );
        assert!(lead::track(rest, &track[..3]).is_none());
        assert!(lead::track(rest, &track.repeat(60)).is_none());
        track.reverse();
        assert!(lead::track(rest, &track).is_none());
        track.reverse();
        track[2].1.x -= 90.;
        assert_eq!(lead::track(rest, &track).unwrap().len(), 5);
    }
    Ok(())
}
#[test]
fn no_pixel_access_for_partial_reads_or_missing_address() -> Result<()> {
    for row in [
        json!({}),
        json!({"rest":[300,200,17],"azimuth_deg":1}),
        json!({"speed_mps":52,"elevation_deg":18,"azimuth_deg":2}),
    ] {
        assert!(lead::recover(&row, || panic!("unexpected pixel access"))?.is_none());
    }
    Ok(())
}
#[test]
fn motion_streak_and_stationary_control() -> Result<()> {
    let (rest, mut m, track) = example(1.);
    let raw = json!({"rest":rest.to_array(),"raw_detections":[[rest.x,rest.y,rest.z,3./FPS]],"club_mps":34});
    let mut frames = vec![30u8; 12 * 960 * 540];
    assert!(lead::recover(&raw, || Ok((m.clone(), frames.clone())))?.is_none());
    for (j, p) in track {
        for y in 0..540 {
            for x in 0..960 {
                let (u, v) = (x as f64 - p.x, y as f64 - p.y);
                let dist = ((u + v * 0.17).abs() - 10.).max(0.);
                if dist * dist + (v + u * 0.17).powi(2) <= 64. {
                    frames[(j * 540 + y) * 960 + x] = 160;
                }
            }
        }
    }
    let row = lead::recover(&raw, || Ok((m.clone(), frames.clone())))?.unwrap();
    close(row["speed_mps"].as_f64().unwrap(), 54., 1.5);
    assert_eq!(row["club_mps"], 34);
    assert!(row.get("spin_rpm").is_none());
    m["readout"] = json!(0.01);
    assert!(lead::recover(&raw, || Ok((m, frames))).is_err());
    Ok(())
}

#[test]
fn archived_tracks_and_missing_launch() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_CAMERA_REPLAY") else {
        return Ok(());
    };
    let root = Path::new(&root).join("dev");
    for (view, ids) in [
        ("Behind", (0..24).collect::<Vec<_>>()),
        ("Trail", (0..24).collect()),
        ("Lead", vec![41]),
    ] {
        let mut accepted = 0;
        let mut peak = 0f64;
        for i in ids {
            let file = format!("{i:03}-{view}.json");
            let native = load(&root.join("results").join(&file))?;
            let reference = load(&root.join("geometry").join(&file))?;
            let actual = refit(&root.join(format!("data/{i:03}")), view, &native)?;
            assert_eq!(
                actual == native,
                reference == native,
                "{file} changed acceptance"
            );
            if native == actual {
                continue;
            }
            accepted += 1;
            let fields = match view {
                "Behind" => &["/values/0", "/values/1", "/values/2"][..],
                "Trail" => &[
                    "/launch/mph",
                    "/launch/elevation",
                    "/launch/direction",
                    "/launch/impactSeconds",
                    "/launch/medianPixelError",
                ][..],
                _ => &[
                    "/speed_mps",
                    "/elevation_deg",
                    "/azimuth_deg",
                    "/lead_recovery/impact_seconds",
                    "/lead_recovery/median_px",
                ][..],
            };
            for k in fields {
                let number = |r: &Value| r.pointer(k).and_then(Value::as_f64).unwrap();
                peak = peak.max((number(&actual) - number(&reference)).abs());
            }
            if view == "Lead" {
                assert_eq!(
                    actual["lead_recovery"]["centers"],
                    reference["lead_recovery"]["centers"]
                );
            }
        }
        eprintln!("{view}: {accepted} changed launches, maximum geometry delta {peak:e}");
        assert!(accepted > 0 && peak < 0.001);
    }
    Ok(())
}

#[test]
fn off_station_speed_only_ignores_depth_and_rejects_incompatible_timing() {
    let mut meta = json!({"mode":"portrait","focal":677,"offset":[76,575],"scan":0.,"tee":0.,"eye":[-2.5,-0.2,0.9],
        "matrix":[[0,1,0],[0,0,1],[1,0,0]]});
    let v = 90. * 0.44704;
    let (s, c) = 17f64.to_radians().sin_cos();
    let mut track = vec![];
    for i in 6..12 {
        let t = (i as f64 - 5.5) / FPS;
        let displacement = t * v * (1. - 0.003 * v * t);
        let depth = 2.5 + c * displacement;
        let h = RADIUS - 4.903325 * t * t + s * displacement;
        let u = 269.5 + 677. * 0.2 / depth - 76.;
        let y = 479.5 - 677. * (h - 0.9) / depth - 575.;
        track.push([i as f64, u, y, 2. * RADIUS * 677. / depth, 0.95]);
    }
    track[2][2] += 1.;
    track[2][4] = 0.2;
    let mut station = vec![0.; 128];
    station[38] = 1.;
    let raw = json!({"station":station,"track":track,"values":[85,17,0,75,24,1,2,-4,1,5,5000,3]});
    let updated = speed_check(&raw, &meta);
    close(updated["values"][0].as_f64().unwrap(), 90., 0.25);
    assert_eq!(updated["track"], raw["track"]);
    assert_eq!(updated["station"], raw["station"]);
    for i in 1..12 {
        assert_eq!(updated["values"][i], raw["values"][i]);
    }
    let mut altered = raw.clone();
    altered["values"][10] = json!(11000);
    altered["values"][11] = json!(12);
    for p in altered["track"].as_array_mut().unwrap() {
        p[3] = json!(p[3].as_f64().unwrap() * 0.5);
    }
    assert_eq!(
        speed_check(&altered, &meta)["values"][0],
        updated["values"][0]
    );
    for p in altered["track"].as_array_mut().unwrap() {
        p[0] = json!(p[0].as_f64().unwrap() + 3.);
    }
    assert_eq!(speed_check(&altered, &meta), altered);
    let mut legacy = raw.clone();
    legacy["station"] = Value::Null;
    assert_eq!(speed_check(&legacy, &meta), legacy);
    legacy["inferred"] = json!(true);
    assert_eq!(speed_check(&legacy, &meta)["values"], updated["values"]);
    meta["eye"] = json!([-2.5, -0.48, 0.9]);
    assert_eq!(speed_check(&raw, &meta), raw);
}
