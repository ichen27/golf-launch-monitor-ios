use super::*;
use sha2::{Digest, Sha256};
#[test]
fn grayscale_stack_never_resized() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(err)?;
    let path = tmp.path().join("sample.png");
    for count in [16, 15] {
        let mut encoder =
            png::Encoder::new(fs::File::create(&path).map_err(err)?, 464, count * 192);
        encoder.set_color(png::ColorType::Grayscale);
        let data = (0..count)
            .flat_map(|i| std::iter::repeat_n(i as u8, 464 * 192))
            .collect::<Vec<_>>();
        encoder
            .write_header()
            .map_err(err)?
            .write_image_data(&data)
            .map_err(err)?;
        if count == 16 {
            assert_eq!(frames_from(&path)?, data);
        } else {
            assert!(frames_from(&path).is_err());
        }
    }
    Ok(())
}
#[test]
fn reject_cross_tree_branch_and_missing_weights() -> Result<()> {
    let dir = tempfile::tempdir().map_err(err)?;
    assert!(validate_models(dir.path()).is_err());
    for name in ["Setup", "Dense", "Precision", "Solver"] {
        fs::write(dir.path().join(format!("Portrait{name}.bin")), b"fixture!").map_err(err)?;
    }
    assert!(validate_models(dir.path()).is_err());
    fs::write(dir.path().join("PortraitSolver.bin"), MAGIC).map_err(err)?;
    validate_models(dir.path())?;
    let leaf = vec![-2., -2., -1., -1., 30.];
    let mut nodes = vec![
        vec![13., 35., 1., 2., 30.],
        leaf.clone(),
        leaf.clone(),
        leaf,
    ];
    let bytes = export::forest(&nodes, &[0, 3], 19, false)?;
    assert_eq!(bytes.len(), 16 + 16 * 4);
    assert_eq!(&bytes[16..20], &13_i32.to_le_bytes());
    assert_eq!(&bytes[20..24], &2_i32.to_le_bytes());
    assert_eq!(&bytes[24..32], &35_f64.to_le_bytes());
    nodes[0][3] = 3.;
    assert!(export::forest(&nodes, &[0, 3], 19, false).is_err());
    assert!(export::forest(&nodes, &[0], 13, false).is_err());
    Ok(())
}

#[test]
#[ignore = "requires frozen native bundles and the paired synthetic window archive"]
fn archived_models_and_pixels() -> Result<()> {
    let d = archive_root()?;
    let root = d.join("../../models/dimple-portrait-v3");
    validate_models(&root.join("app"))?;
    for (name, path) in [("Solver", "training"), ("Zone", "training/zone")] {
        let expected = fs::read(root.join(format!("app/Portrait{name}.bin"))).map_err(err)?;
        let data = export::solver(&root.join(path))?;
        assert_eq!(data.len(), expected.len(), "{name}");
        assert_eq!(
            data.iter().zip(&expected).position(|(a, b)| a != b),
            None,
            "first mismatched byte of {name}"
        );
    }
    let (_, frames) = read_window(&d.join("render/test/inputs/00342a45c8ef6225cedc.json"))?;
    assert_eq!(
        format!("{:x}", Sha256::digest(frames)),
        "3a8e0f9587dd6ffc3e828ea2e0db44989af915bae7b92dbc993952bf75fe8b43"
    );
    Ok(())
}

use crate::spin_evidence::dual::{FlatForest, Heads, Model};
use serde_json::json;
fn fixture(root: &Path) -> Result<Model> {
    fs::create_dir(root.join("ball")).map_err(err)?;
    for name in ["dense-15.pt", "precision.pt"] {
        fs::write(root.join("ball").join(name), b"fixture").map_err(err)?;
    }
    let split = |feature, threshold, a: &[f64], b: &[f64]| {
        let leaf = |data: &[f64]| [&[-2., -2., -1., -1.][..], data].concat();
        FlatForest {
            roots: vec![0],
            nodes: vec![
                [&[feature, threshold, 1., 2.][..], a].concat(),
                leaf(a),
                leaf(b),
            ],
        }
    };
    let mut heads = Heads::new();
    for (i, v) in [90., 20., 0., 70., 23., -1., 2., -3., 1., -2.]
        .into_iter()
        .enumerate()
    {
        heads.insert(
            format!("target{i}"),
            match i {
                3 => split(19., -1., &[70.], &[85.]),
                4 => split(98., 0.8, &[18.], &[23.]),
                _ => split(13., 35., &[v], &[0.]),
            },
        );
    }
    heads.insert("contactRate".into(), split(6., 20., &[3400.], &[5400.]));
    heads.insert(
        "contactAxis".into(),
        split(13., 0., &[0., 1.], &[-0.5, 0.75_f64.sqrt()]),
    );
    Ok(Model {
        heads,
        blend: [0.15, 0.2, 0.25],
        flight: json!({}),
    })
}

#[test]
fn frozen_hash_station_blend_and_binary_layout() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(err)?;
    let root = tmp.path();
    let model = fixture(root)?;
    model.save(root, "portrait")?;
    let bytes = export::solver(root)?;
    assert_eq!(&bytes[..8], MAGIC);
    let mut cursor = 8;
    for w in model.blend {
        assert_eq!(bytes[cursor..cursor + 8], w.to_le_bytes());
        cursor += 8;
    }
    assert_eq!(bytes[cursor..cursor + 4], 33_u32.to_le_bytes());
    cursor += 4 + 33 * 32;
    for key in (0..10)
        .map(|i| format!("target{i}"))
        .chain(["contactRate", "contactAxis"].map(String::from))
    {
        let head = &model.heads[&key].nodes[0];
        for val in [1, 3, 0, head[0] as i32, 2] {
            assert_eq!(bytes[cursor..cursor + 4], val.to_le_bytes());
            cursor += 4;
        }
        assert_eq!(bytes[cursor..cursor + 8], head[1].to_le_bytes());
        cursor += 3 * if key.ends_with("Axis") { 24 } else { 16 } - 8;
    }
    assert_eq!(bytes.len(), cursor);
    let manifest = root.join("frozen.json");
    let record: Value = serde_json::from_slice(&fs::read(&manifest).map_err(err)?).map_err(err)?;
    for (field, value, msg) in [
        ("blend", json!([1.01, 0, 1]), "blend"),
        ("station", json!("rear"), "camera"),
    ] {
        let mut data = record.clone();
        data[field] = value;
        fs::write(&manifest, data.to_string()).map_err(err)?;
        assert!(export::solver(root).unwrap_err().contains(msg));
    }
    fs::write(manifest, record.to_string()).map_err(err)?;
    fs::write(root.join("ball/precision.pt"), b"changed").map_err(err)?;
    assert!(export::solver(root).unwrap_err().contains("changed"));
    Ok(())
}

#[test]
#[cfg(target_os = "macos")]
fn swift_launch_silhouette_spin_whiff_and_distractor_recovery() -> Result<()> {
    use crate::{
        launch::RADIUS,
        spin_evidence::dual::{extract, Camera},
    };
    use glam::DVec3 as V;
    use std::process::Command;

    let tmp = tempfile::tempdir().map_err(err)?;
    let root = tmp.path();
    let model = fixture(root)?;
    model.save(root, "portrait")?;
    export::export(root, &root.join("PortraitSolver.bin"))?;
    let cam = Camera::setup("portrait", 412, 0.0038, None)?;
    let ball = V::Z * RADIUS;
    let [x, y, _] = cam.project(ball);
    let offset = cam.crop_at([x, y]);
    let address = [x - offset[0], y - offset[1]];
    let mut detections = vec![vec![]; 16];
    let mut path = vec![];
    for (i, frame) in detections.iter_mut().enumerate().take(12).skip(7) {
        let [x, y, d] = cam.project(ball + V::new(42., -2., 15.) * (i as f64 - 6.1) / 240.);
        let (x, y) = (x - offset[0], y - offset[1]);
        frame.push([x, y, d, 0.95]);
        path.push([i as f64, x, y, d, 0.95]);
    }
    let meta = json!({"mode":"portrait","station":"trailArm","club":"7i","offset":offset,"address":address,"matrix":cam.matrix.transpose().to_cols_array_2d(),
                   "eye":cam.eye.to_array(),"focal":cam.focal,"scan":cam.readout,"exposure":0.001,"path":path});
    let geometry = extract(&meta, &vec![0; COUNT], &detections)?.ok_or("missing clean track")?;
    let mut src = include_str!("solve.swift.in").to_string();
    for (key, value) in meta.as_object().unwrap() {
        src = src.replace(&format!("@{key}@"), &value.to_string());
    }
    let main = root.join("main.swift");
    fs::write(&main, src).map_err(err)?;
    let binary = root.join("check");
    let status = Command::new("swiftc")
        .arg("../../iOS/App/PortraitSolver.swift")
        .arg(main)
        .arg("-o")
        .arg(&binary)
        .status()
        .map_err(err)?;
    if !status.success() {
        return Err("Swift solver compilation failed".into());
    }
    let output = Command::new(binary)
        .env("DIMPLE_PORTRAIT_DIR", root)
        .output()
        .map_err(err)?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let [values, whiff, malformed, recovery, flash]: [Option<Vec<f64>>; 5] =
        serde_json::from_slice(&output.stdout).map_err(err)?;
    assert!(whiff.is_none() && malformed.is_none() && flash.is_none());
    let values = values.ok_or("clean shot missing")?;
    let recovery = recovery.ok_or("distractor won")?;
    for (i, target) in [90., 20., 0.].into_iter().enumerate() {
        let want = geometry[i] + model.blend[i] * (target - geometry[i]);
        for row in [&values, &recovery] {
            assert!(
                (row[i] - want).abs() < 0.001,
                "field {i}: {} vs {want}",
                row[i]
            );
        }
    }
    assert_eq!(values.len(), 12);
    for (v, want) in values[3..]
        .iter()
        .zip([70., 23., -1., 2., -3., 1., -2., 5400., -30.])
    {
        assert!((v - want).abs() < 1e-7);
    }
    Ok(())
}
