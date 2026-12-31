use super::*;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::{write::SimpleFileOptions, ZipWriter};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "arc-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn array<const N: usize>(rows: &[[f64; N]], integer: bool) -> Vec<u8> {
    let dtype = if integer { "<i8" } else { "<f8" };
    let mut bytes = b"\x93NUMPY\x01\x00\x76\x00".to_vec();
    bytes.extend(
        format!(
            "{{'descr': '{dtype}', 'fortran_order': False, 'shape': ({}, {N}), }}",
            rows.len()
        )
        .as_bytes(),
    );
    bytes.resize(127, b' ');
    bytes.push(b'\n');
    for &v in rows.iter().flatten() {
        bytes.extend(if integer {
            (v as i64).to_le_bytes()
        } else {
            v.to_le_bytes()
        });
    }
    bytes
}

const Z: [Shot; 2] = [[97., 18., -3., 5000., 63.], [93., 21., 5., 5900., 7.]];

fn fixture(dir: &Path) -> Result<Vec<String>> {
    fs::write(dir.join("matches.csv"),concat!(
        "\u{feff}trackman_no,dimple_no,match_status,club,dimple_result,dimple_ball_mph,dimple_spin_rpm,tm_measurement_id\n",
        "1,,Before recording,,,,,before\n",
        "4,2,Matched,7-iron,No read,,,hidden-a\n",
        "2,9,Matched,hidden-name,Estimate,93,5900,hidden-b\n",
        "3,,Unmatched,,,,,hidden-c\n",
        ",10,Dimple only,,No read,,,\n"
    ))?;
    let raw = json!({"strokes":[
        {"measurement":{"id":"hidden-b","ballSpeed":41,"launchAngle":19,"launchDirection":4,"spinRate":6300,"spinAxis":2,"carry":120,"carrySide":5},"normalizedMeasurement":{"spinRate":9999}},
        {"measurement":{"id":"hidden-c"}},
        {"measurement":{"id":"hidden-a","ballSpeed":44,"launchAngle":17,"launchDirection":-3,"spinRate":5600,"spinAxis":-59,"carry":131,"carrySide":-9},"normalizedMeasurement":{"spinRate":9999}}
    ]});
    fs::write(dir.join("strokes.json"), format!("\u{feff}{raw}"))?;
    fs::write(
        dir.join("profile.json"),
        json!(crate::launch::INITIAL).to_string(),
    )?;
    fs::write(dir.join("replay.npy"), array(&Z, true))?;
    let x = [
        [44. / 0.44704, 17., -3., 5600., -59.],
        [41. / 0.44704, 19., 4., 6300., 2.],
        Z[0],
        Z[1],
    ];
    let (a, b) = ([131. / YARD, -9. / YARD], [120. / YARD, 5. / YARD]);
    let mut z = ZipWriter::new(fs::File::create(dir.join("archive.npz"))?);
    for (file, data) in [
        ("x.npy", array(&x, false)),
        ("y.npy", array(&[a, b, a, b], false)),
    ] {
        z.start_file(file, SimpleFileOptions::default())?;
        z.write_all(&data)?;
    }
    z.finish()?;
    let mut args = vec!["paired".into(), "--window".into(), "2".into(), "4".into()];
    for (name, file) in [
        ("crosswalk", "matches.csv"),
        ("trackman", "strokes.json"),
        ("profile", "profile.json"),
        ("replay", "replay.npy"),
        ("archive", "archive.npz"),
        ("ledger", "attempts.json"),
        ("out", "tests.json"),
    ] {
        args.extend([
            format!("--{name}"),
            dir.join(file).to_str().unwrap().to_owned(),
        ]);
    }
    Ok(args)
}

#[test]
fn coverage_pairing_and_spin_isolation() -> Result<()> {
    let temp = Temp::new()?;
    let dir = &temp.0;
    run(&fixture(dir)?)?;
    let tests = read(&dir.join("tests.json"))?;
    let ledger = read(&dir.join("attempts.json"))?;
    for output in [&tests, &ledger] {
        assert!(!output.to_string().contains("hidden"));
        assert!(!output.to_string().contains("aero"));
    }
    let test = &tests[0];
    assert_eq!(test["name"], "7-iron · #2");
    assert_eq!(tests[1]["name"], "Shot · #9");
    assert_eq!(test["schema"], "arc-lab/test-v1");
    assert_eq!(test["reference"]["offline"], -9. / YARD);
    let mut input = test["pinned"]["input"].clone();
    assert_eq!(input["axis"], 63);
    input["spin"] = json!(5600);
    input["axis"] = json!(-59);
    assert_eq!(test["current"]["input"], input);
    input["speed"] = json!(44. / 0.44704);
    input["loft"] = json!(17);
    input["direction"] = json!(-3);
    assert_eq!(test["trackman"]["input"], input);
    assert_eq!(test["trackman"]["profile"], "Dimple calibrated");
    assert_ne!(test["trackman"]["path"], test["current"]["path"]);
    for arm in ["current", "pinned"] {
        let shot = &test[arm];
        let path: Vec<[f64; 5]> = serde_json::from_value(shot["path"].clone())?;
        let first = shot["first"].as_u64().unwrap() as usize;
        assert!(path.windows(2).all(|w| w[0][0] < w[1][0]));
        assert!((path[0][4] - 97. * 0.44704).abs() < 1e-7);
        assert_eq!(path.last().unwrap()[4], 0.);
        let apex = (0..=first)
            .max_by(|&a, &b| path[a][3].total_cmp(&path[b][3]))
            .unwrap();
        assert_eq!(shot["apex"], apex);
        for i in [0, first, path.len() - 1] {
            assert_eq!(path[i][3], 0.);
        }
        let [_, x, y, _, _] = path[first];
        let predicted = engine(
            "engine/calibration-batch.js",
            json!([[
                97,
                18,
                -3,
                shot["input"]["spin"],
                shot["input"]["axis"],
                100,
                100
            ]]),
        )?;
        for (i, value) in [x.hypot(y), x, y].into_iter().enumerate() {
            assert!((value / YARD - number(&predicted[0][i])?).abs() < 1e-6);
        }
    }
    let s = &ledger["summary"];
    for (k, n) in [
        ("attempts", 3),
        ("matched", 2),
        ("unmatched", 1),
        ("original_launch", 1),
        ("original_spin", 1),
        ("original_no_read", 1),
    ] {
        assert_eq!(s[k], n);
    }
    assert!(ledger["attempts"][1].get("pinned").is_none());
    assert_eq!(
        ledger["attempts"][2]["pinned"],
        errors(&test["pinned"], &test["reference"])?
    );
    Ok(())
}

#[test]
fn score_first_landing_in_two_dimensions() -> Result<()> {
    let shot = json!({"path":[[0,0,0,0,0],[1,4.*YARD,-3.*YARD,0,9],[2,20,4,0,0]],"first":1});
    let e = errors(&shot, &json!({"carry":5,"offline":3}))?;
    assert!((number(&e["landing_miss_yd"])? - 6.).abs() < 1e-10);
    assert!((number(&e["offline_error_yd"])? + 6.).abs() < 1e-10);
    assert!(number(&e["carry_error_yd"])?.abs() < 1e-10);
    Ok(())
}

#[test]
fn incomplete_duplicate_misordered_and_unsafe_data_fail() -> Result<()> {
    let temp = Temp::new()?;
    let dir = &temp.0;
    let args = fixture(dir)?;
    let csv = dir.join("matches.csv");
    let rows = fs::read_to_string(&csv)?;
    assert!(roster(&csv, 2, 5).is_err());
    for broken in [
        rows.replace("hidden-a", "hidden-b"),
        rows.replace("4,2,Matched", "4,9,Matched"),
        rows.replace("No read", "Other"),
    ] {
        fs::write(&csv, broken)?;
        assert!(roster(&csv, 2, 4).is_err());
    }
    fs::write(&csv, rows.replace("hidden-a", "missing"))?;
    assert!(run(&args)
        .unwrap_err()
        .to_string()
        .contains("source measurement"));
    fs::write(&csv, &rows)?;
    let mut collision = args.clone();
    *collision.last_mut().unwrap() = dir.join("attempts.json").to_str().unwrap().into();
    assert!(run(&collision).is_err());
    fs::write(dir.join("replay.npy"), array(&[Z[1], Z[0]], true))?;
    assert!(run(&args)
        .unwrap_err()
        .to_string()
        .contains("frozen comparison"));
    let mut bad = array(&Z, true);
    bad[21] = b'O';
    fs::write(dir.join("replay.npy"), bad)?;
    assert!(run(&args).is_err());
    assert!(!dir.join("attempts.json").exists());
    assert!(!dir.join("tests.json").exists());
    Ok(())
}

#[test]
fn saved_range_preserves_samples_and_excludes_private_fields() -> Result<()> {
    let temp = Temp::new()?;
    let fixture = root().join("examples/arc-lab");
    let mut shot = read(&fixture.join("range-shot.json"))?;
    let path = temp.0.join("shot.json");
    let out = temp.0.join("tests.json");
    shot["game"]["club"] = json!("hidden");
    shot["game"]["launch"]["aero"] = json!("hidden");
    shot["reference"] = json!("hidden");
    fs::write(&path, shot.to_string())?;
    assert!(!saved(&path)?.to_string().contains("hidden"));
    let args = [
        "saved",
        path.to_str().unwrap(),
        "--out",
        out.to_str().unwrap(),
    ]
    .map(str::to_owned);
    run(&args)?;
    let tests = read(&out)?;
    assert_eq!(tests, read(&fixture.join("range-replay.json"))?);
    let current = &tests[0]["current"];
    let first = current["first"].as_u64().unwrap() as usize;
    assert_eq!(
        current["path"].as_array().unwrap().len(),
        shot["game"]["trace"].as_array().unwrap().len()
    );
    assert_eq!(current["path"][first][2], 0);
    assert_eq!(
        number(&current["path"][first][0])?,
        (number(&shot["game"]["hang"])? * 1e7).round() / 1e7
    );
    assert!(tests[0].get("reference").is_none() && tests[0].get("pinned").is_none());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&out)?.permissions().mode() & 0o077, 0);
        std::os::unix::fs::symlink(root(), temp.0.join("checkout"))?;
        assert!(destination(&temp.0.join("checkout/out.json")).is_err());
    }
    assert!(run(&args).is_err());
    assert!(destination(&root().join("output.json")).is_err());
    shot["mapID"] = json!("pebble");
    fs::write(&path, shot.to_string())?;
    assert!(saved(&path).is_err());
    assert_eq!(club("PW 46°"), "PW 46°");
    assert_eq!(club("Driver: hidden"), "Shot");
    Ok(())
}
