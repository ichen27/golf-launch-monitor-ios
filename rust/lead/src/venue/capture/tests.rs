use super::*;
use crate::venue::capture::ground as g;
fn sample(id: &str, v: f64, label: bool) -> Value {
    json!({"id":id,"day":"2000-01-01","features":[v,0,0,0,0,0,0,0],"strike":label})
}
#[test]
fn behind_fit_and_clipping() -> Result<()> {
    let mut training = [
        sample("a", 2., false),
        sample("b", 4., true),
        sample("c", 0., false),
    ];
    training[2]["features"] = Value::Null;
    let (m, c) = fit(&training)?;
    assert_eq!(c, json!({"fitted":2,"unavailable":1,"total":3}));
    assert_eq!(m.as_object().unwrap().len(), 5);
    assert_eq!(m["mean"], json!([3., 0., 0., 0., 0., 0., 0., 0.]));
    assert_eq!(
        m["scale"],
        json!([1., 0.05, 0.05, 0.05, 0.05, 0.05, 0.05, 0.05])
    );
    assert_eq!(fit(&training[..2])?.0, m);
    let w = number(&m["weights"][0])?;
    assert!(w > 0. && (3. * w - 2. / (1. + w.exp())).abs() < 1e-9);
    for sign in [-1., 1.] {
        let score = predict(&m, &sample("a", 3. + sign * 1000., true)["features"])?;
        assert!((score - sigmoid(sign * 3. * w)).abs() < 1e-9)
    }
    let constant = (0..4)
        .map(|k| sample(&k.to_string(), 1., k == 0))
        .collect::<Vec<_>>();
    let m = fit(&constant)?.0;
    assert!((number(&m["bias"])? + 3_f64.ln()).abs() < 1e-9);
    assert!((predict(&m, &json!([1, 1, 1, 1, 1, 1, 1, 1]))? - 0.25).abs() < 1e-9);
    Ok(())
}
#[test]
fn invalid_training_rows_and_exclusive_export() -> Result<()> {
    let rows = [
        sample("a", 2., false),
        sample("b", 4., true),
        sample("c", 1., false),
    ];
    for (k, v) in [
        ("id", json!("a")),
        ("id", json!(" ")),
        ("id", json!(3)),
        ("day", json!("rendered")),
        ("day", json!("2000-01-02")),
        ("day", json!("2000-02-31")),
        ("strike", json!(1)),
        ("split", json!("train")),
        ("features", json!(([0; 7]))),
        ("features", json!((["2"; 8]))),
        ("features", json!(([false; 8]))),
    ] {
        let mut r = rows.clone();
        r[2][k] = v;
        assert!(fit(&r).is_err())
    }
    assert!(fit(&[]).is_err());
    assert!(fit(&rows[..1]).is_err());
    assert!(parse(br#"{"id":"a","id":"b"}"#).is_err());
    assert!(parse(b"1e400").is_err());
    let root = tempfile::tempdir()?;
    let path = |s: &str| root.path().join(s).to_string_lossy().into_owned();
    let args = [path("rows"), path("model")];
    fs::write(
        &args[0],
        rows.iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )?;
    run("behind-video", &args)?;
    assert!(run("behind-video", &args).is_err());
    assert_eq!(parse(&fs::read(&args[1])?)?, fit(&rows)?.0);
    Ok(())
}
fn id(n: usize) -> String {
    format!("00000000-0000-0000-0000-{n:012x}")
}
fn pose(view: &str, h: f64) -> Value {
    let (pos, tilt) = match view {
        "behind" => (0, 0_f64),
        "trail" => (1, 25.),
        "lead" => (2, 58.),
        _ => (1, 52.38),
    };
    let (s, c) = tilt.to_radians().sin_cos();
    let [x, y, z] = if pos == 0 { [-1., 0., 0.] } else { [0., c, -s] };
    json!({"scanVersion":1,"scanPosition":pos,"scanHasPair":0,"scanHeightM":h,"scanTiltDeg":tilt,"scanRollDeg":0,"scanGravityErrorDeg":0,"scanUpX":x,"scanUpY":y,"scanUpZ":z})
}
fn clip(index: usize, view: &str, h: f64) -> Value {
    let p = pose(view, h);
    let up = [&p["scanUpX"], &p["scanUpY"], &p["scanUpZ"]];
    let mut r = json!({"id":id(index).to_ascii_uppercase(),"capture":{"demo":false,"groundScan":p},"mount":if view=="behind"{"portrait"}else{"landscape"},"upRaw":up});
    if view == "close" {
        r["impactPosition"] = json!("Trail-side impact")
    } else {
        r["viewpoint"] = json!(match view {
            "behind" => "trailArm",
            "trail" => "rear",
            _ => "lead",
        })
    }
    r
}
fn video(n: usize, v: &str) -> Value {
    json!({"id":id(n),"position":v,"features":([0.2;8])})
}
fn save(root: &Path, n: usize, shot: bool, v: &Value) -> Result<PathBuf> {
    let dir = root.join(id(n).to_ascii_uppercase());
    fs::create_dir_all(&dir)?;
    let path = dir.join(if shot { "shot.json" } else { "capture.json" });
    fs::write(&path, v.to_string())?;
    Ok(path)
}
#[test]
fn native_shapes_and_label_isolation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for view in ["behind", "trail", "lead", "close"] {
        let p = pose(view, 0.95);
        let first = clip(10, view, 0.95);
        let mut paths = vec![save(root, 10, false, &first)?];
        if view == "lead" || view == "close" {
            paths.push(save(root,11,false,&json!({"version":1,"close":view=="close","cameraModel":if view=="close"{Some("horizontalClose")}else{None},"downTiltDegrees":p["scanTiltDeg"],"rollDegrees":0,"groundScan":p}))?);
            let mut c = clip(12, view, 0.95);
            c["viewpoint"] = Value::Null;
            c["impactPosition"] = json!(if view == "lead" {
                "Lead side"
            } else {
                "Trail-side impact"
            });
            paths.push(save(root, 12, false, &c)?)
        }
        if view != "behind" {
            paths.push(save(root,13,true,&json!({"id":id(13),"capture":first["capture"],"calibration":{"up":first["upRaw"]},"impactCamera":match view{"lead"=>Some("lead"),"close"=>Some("closeTrail"),_=>None}}))?)
        }
        let videos = paths
            .iter()
            .map(|p| {
                let k = p.parent().unwrap().file_name().unwrap().to_str().unwrap();
                Ok(video(usize::from_str_radix(&k[24..], 16)?, view))
            })
            .collect::<Result<Vec<_>>>()?;
        paths.reverse();
        let rows = g::join(&videos, &paths, view)?;
        for r in &rows {
            assert_eq!(r["status"], "paired");
            assert_eq!(r["features"][8], 0.95);
            assert_eq!(r["features"][9], p["scanTiltDeg"])
        }
        let mut changed = first;
        changed["reference"] = json!({"strike":false});
        changed["club"] = json!("other");
        save(root, 10, false, &changed)?;
        assert_eq!(rows, g::join(&videos, &paths, view)?);
        assert!(g::join(&videos, &[paths.clone(), paths.clone()].concat(), view).is_err());
        assert!(g::join(&[videos.clone(), videos].concat(), &paths, view).is_err())
    }
    Ok(())
}
#[test]
fn invalid_geometry_mount_and_captures_never_pass() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let check = |v: Value| -> Result<()> {
        let p = save(root, 1, false, &v)?;
        assert!(g::join(&[video(1, "behind")], &[p], "behind")?[0]["features"].is_null());
        Ok(())
    };
    for (k, v) in [
        ("scanHeightM", json!(-1)),
        ("scanVersion", json!(true)),
        ("scanPosition", json!(1)),
        ("scanHeightM", Value::Null),
        ("scanTiltDeg", json!(1)),
        ("scanRollDeg", json!(2)),
        ("scanUpX", json!(0.99)),
        ("scanUpY", json!("0")),
        ("scanGravityErrorDeg", json!(2)),
        ("scanGravityErrorDeg", json!(1.2)),
        ("rawWorldX", json!(1)),
        ("scanHasPair", json!(3)),
    ] {
        let mut r = clip(1, "behind", 0.95);
        r["capture"]["groundScan"][k] = v;
        check(r)?
    }
    for (k, v) in [
        ("id", json!(id(2))),
        ("mountChanged", json!(true)),
        ("interrupted", json!(true)),
        ("capture", json!({"demo":true})),
        ("mount", json!("landscape")),
        ("continuous", json!({"lastProgressBeforeMountChange":0})),
        ("upRaw", json!([0, 0, 0])),
        ("upRaw", json!([-0.996, 0, -0.09])),
        ("viewpoint", json!("lead")),
    ] {
        let mut r = clip(1, "behind", 0.95);
        r[k] = v;
        check(r)?
    }
    Ok(())
}
#[test]
fn paired_coverage_and_separate_training_keys() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let videos = (0..4).map(|i| video(i, "behind")).collect::<Vec<_>>();
    let paths = (0..3)
        .map(|i| save(root, i, false, &clip(i, "behind", 0.8 + 0.2 * i as f64)))
        .collect::<Result<Vec<_>>>()?;
    let rows = g::join(&videos, &paths, "behind")?;
    assert_eq!(rows[3]["status"], "missing_sidecar");
    let labels = [Some(false), Some(true), None, Some(true)]
        .into_iter()
        .enumerate()
        .map(|(i, v)| json!({"id":id(i),"split":"train","strike":v}))
        .collect::<Vec<_>>();
    let (m, c) = g::fit(&rows, &labels, "behind")?;
    assert_eq!(c, json!({"total":4,"fitted":2,"unavailable":2}));
    assert_eq!(m["weights"].as_array().unwrap().len(), 11);
    assert!(g::predict(&m, &rows[1])? > g::predict(&m, &rows[0])?);
    assert!(g::predict(&m, &rows[3])?.is_none());
    let mut r = rows[0].clone();
    r["position"] = json!("lead");
    assert!(g::predict(&m, &r).is_err());
    for (k, v) in [
        ("id", json!(id(3))),
        ("split", json!("test")),
        ("strike", json!(1)),
        ("strike", json!(true)),
    ] {
        let mut copy = labels.clone();
        copy[0][k] = v;
        assert!(g::fit(&rows, &copy, "behind").is_err())
    }
    let file = |name: &str| root.join(name).to_string_lossy().into_owned();
    let mut args = vec!["behind".to_owned(), file("video"), file("sidecars")];
    fs::write(
        &args[1],
        videos
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )?;
    fs::write(
        &args[2],
        paths
            .iter()
            .map(|p| p.strip_prefix(root).unwrap().to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n"),
    )?;
    fs::write(
        file("labels"),
        labels
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n"),
    )?;
    run("ground-video", &args)?;
    args.extend([
        "--train".into(),
        file("labels"),
        "--output".into(),
        file("model"),
    ]);
    run("ground-video", &args)?;
    args.truncate(3);
    args.extend(["--model".into(), file("model")]);
    run("ground-video", &args)?;
    let mut v = videos;
    v[1]["features"] = Value::Null;
    let mut second = clip(2, "behind", 0.95);
    second["capture"] = json!({"demo":false});
    save(root, 2, false, &second)?;
    let r = g::join(&v, &paths, "behind")?;
    for (row, status) in
        r.iter()
            .zip(["paired", "missing_video", "missing_scan", "missing_sidecar"])
    {
        assert_eq!(row["status"], status)
    }
    Ok(())
}
