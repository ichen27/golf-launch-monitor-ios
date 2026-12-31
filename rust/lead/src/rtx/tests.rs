use super::*;

#[test]
#[ignore = "requires original LEAD_RUNS/lead-scenes-01 USD and NativeSweep references"]
fn all_composed_landmarks_and_hashes() -> Result<()> {
    let root =
        std::path::PathBuf::from(std::env::var_os("LEAD_RUNS").unwrap()).join("lead-scenes-01");
    let record: Value =
        serde_json::from_slice(&read(&root.join("collection.json"))?).map_err(err)?;
    let cases = record["cases"].as_array().unwrap();
    for item in cases {
        let id = item["id"].as_str().unwrap();
        let folder = root.join("scenes").join(id);
        check(&folder).map_err(|e| format!("{id}: {e}"))?;
    }
    assert_eq!(cases.len(), 32);
    Ok(())
}
use crate::{
    archive::{COUNT, HEIGHT, WIDTH},
    camera::{self, Exposure},
    dataset,
    impact::contact::random::Rng,
    launch::RADIUS,
    test_support::Temp,
};

fn fixture() -> Value {
    let mut random = Rng::new(4);
    let camera = camera::sample(|| random.uniform(), 0., false).unwrap();
    let times: Vec<_> = (0..COUNT)
        .map(|i| (i as f64 - archive::IMPACT as f64 + 0.275) / HZ)
        .collect();
    let frames = camera::labels(
        &camera,
        &times,
        |t| Ok([30. * t.max(0.), 0., RADIUS]),
        |t| Ok([22. * t, 0., 0.04]),
        Exposure {
            readout_s: 0.001,
            exposure_s: 0.001,
            ..Exposure::default()
        },
        Some(&[[true; 2]; COUNT]),
    )
    .unwrap();
    json!({
        "camera":camera, "frames":frames, "review_only":true, "diagnostic":false,
        "venue":"Bay", "seed":2, "level":1, "samples":3, "clip_id":"c1",
        "motion_id":"s06_1", "split":"train", "stage_sha256":"0".repeat(64)
    })
}

#[test]
fn rolling_shutter_requires_motion_and_never_sets_rgb_visibility() -> Result<()> {
    let root = Temp::new().unwrap();
    let spec = fixture();
    let shutter = sensor::shutter(&spec)?;
    assert_eq!(shutter.ticks.len(), COUNT * 3);
    assert!((shutter.ticks[archive::IMPACT * 3 + 1] - 324.275).abs() < 1e-9);
    for y in 0..HEIGHT {
        assert!((shutter.bins.iter().map(|b| b.weights[y]).sum::<f32>() - 1.).abs() < 1e-6);
    }
    assert!(shutter.bins[0].weights[0] > shutter.bins[0].weights[HEIGHT - 1]);
    assert!(sensor::capture(&root.0, &spec, &shutter, |_| Ok(vec![[0; 3]])).is_err());
    assert!(!root.0.join("c1").exists());
    let manifest = sensor::capture(&root.0, &spec, &shutter, |tick| {
        let y = (20. + 3. * (tick - START)).round_ties_even() as u8;
        Ok(vec![[y; 3]; WIDTH * HEIGHT])
    })?;
    let record: Value = serde_json::from_slice(&read(&manifest)?).map_err(err)?;
    assert_eq!(record["review_only"], true);
    assert_eq!(record["renderer"]["source"], REVISION);
    assert_eq!(record["renderer"]["mode"], "PathTracing");
    let image = dataset::pixels(&root.0, "c1")?;
    assert_eq!(image.len(), WIDTH * HEIGHT * COUNT);
    assert!(image[0] < image[image.len() - 1]);
    let report = dataset::audit(&root.0)?;
    let counts = &report["coverage"]["train"];
    assert_eq!(counts["ball_targets"], 0);
    assert_eq!(counts["club_targets"], 0);
    assert!(counts["ball_unknown"].as_u64().unwrap() > 0);
    assert!(sensor::capture(&root.0, &spec, &shutter, |_| panic!("overwritten")).is_err());
    Ok(())
}

#[test]
fn reject_obstructions_and_motion_reassignment() {
    let mut s = fixture();
    s["venue"] = json!("Home");
    assert!(sensor::shutter(&s).err().unwrap().contains("Home"));
    s["diagnostic"] = json!(true);
    assert!(sensor::shutter(&s).is_ok());
    s["split"] = json!("test");
    assert!(sensor::shutter(&s).err().unwrap().contains("split"));
    s["split"] = json!("train");
    s["samples"] = json!(0);
    assert!(sensor::shutter(&s).is_err());
}

#[test]
fn refuse_changed_scene_trajectory_and_stage() -> Result<()> {
    let root = Temp::new().unwrap();
    let folder = root.0.join("scenes/c1");
    fs::create_dir_all(&folder).map_err(err)?;
    let trajectory = folder.join("trajectory.json");
    fs::write(&trajectory, b"[]").map_err(err)?;
    let mut s = fixture();
    s["schema"] = json!("dimple-lead-stage-v1");
    s["plan_sha256"] = json!("1".repeat(64));
    s["model_sha256"] = json!("2".repeat(64));
    s["trajectory_sha256"] = json!(digest(b"[]"));
    let path = folder.join("scene.json");
    fs::write(&path, s.to_string()).map_err(err)?;
    let book = json!({"schema":"dimple-lead-collection-v1","review_only":true,
        "reference":REVISION,"cases":[{"id":"c1","motion":"s06_1","split":"train","diagnostic":false,
            "sha256":digest(&read(&path)?)}],
        "plan_sha256":s["plan_sha256"],"model_sha256":s["model_sha256"]});
    fs::write(root.0.join("collection.json"), book.to_string()).map_err(err)?;
    assert_eq!(descriptor(&folder)?, s);
    fs::write(folder.join("scene.usda"), "stale").map_err(err)?;
    assert!(check(&folder).unwrap_err().contains("layer"));
    fs::write(&trajectory, b"invalid").map_err(err)?;
    assert!(descriptor(&folder).unwrap_err().contains("collection"));
    fs::write(&trajectory, b"[]").map_err(err)?;
    s["seed"] = json!(3);
    fs::write(&path, s.to_string()).map_err(err)?;
    assert!(descriptor(&folder).unwrap_err().contains("collection"));
    Ok(())
}

#[test]
#[ignore = "requires archived pilot and native OpenUSD"]
fn export_retimes_every_key_and_refuses_stale_or_missing_batches() -> Result<()> {
    let root = Temp::new().unwrap();
    let folder = std::path::PathBuf::from(std::env::var_os("LEAD_RUNS").unwrap())
        .join("lead-scenes-01/scenes/pro241-s06_0-Bay-2950");
    let spec = check(&folder)?;
    let shutter = sensor::shutter(&spec)?;
    let kit = root.0.join("Kit shots");
    let batch = batch::Batch::open(&folder, &spec, &shutter, &kit, true)?;
    assert_eq!(batch.passes.len(), shutter.bins.len());
    assert_eq!(
        batch.passes[0].1["render_settings"]["camera"],
        "/World/Lead"
    );
    assert_eq!(batch.passes[0].1["render_settings"]["start_frame"], 312);
    assert_eq!(batch.passes[0].1["render_settings"]["end_frame"], 348);
    assert!(batch.passes[0].1["usd_file"]
        .as_str()
        .unwrap()
        .contains("Kit%20shots"));
    let restored = batch::Batch::open(&folder, &spec, &shutter, &kit, false)?;
    assert_eq!(batch.passes, restored.passes);
    assert!(restored
        .capture(&root.0.join("clips"), &spec, &shutter)
        .is_err());
    fs::write(kit.join("bin-000/scene.usda"), "bad layer").map_err(err)?;
    assert!(batch::Batch::open(&folder, &spec, &shutter, &kit, false).is_err());
    assert!(batch::Batch::open(&folder, &spec, &shutter, &kit, true).is_err());
    Ok(())
}

pub(crate) fn mock_service(
    count: usize,
    mut receive: impl FnMut(Value) + Send + 'static,
) -> Result<(u16, std::thread::JoinHandle<()>)> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    let server = TcpListener::bind("127.0.0.1:0").map_err(err)?;
    let port = server.local_addr().map_err(err)?.port();
    let receiver = std::thread::spawn(move || {
        let mut received = Vec::new();
        for route in std::iter::once("GET /openapi.json HTTP/1.1")
            .chain(std::iter::repeat_n("POST /render/run HTTP/1.1", count))
        {
            let (mut socket, client) = server.accept().unwrap();
            assert!(client.ip().is_loopback());
            let mut stream = BufReader::new(&mut socket);
            let mut request = String::new();
            stream.read_line(&mut request).unwrap();
            assert_eq!(request.trim(), route);
            let mut n = 0;
            for line in stream.by_ref().lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some(len) = line.to_lowercase().strip_prefix("content-length: ") {
                    n = len.parse().unwrap();
                }
            }
            let result=if route.starts_with("GET") {
                json!({"paths":{"/render/run":{"post":{"requestBody":{"content":{"application/json":{"schema":{"$ref":"#/components/schemas/Input"}}}}}}},
                    "components":{"schemas":{"Input":{"properties":{"usd_file":{},"render_settings":{}}}}}})
            } else {
                received.resize(n,0);
                stream.read_exact(&mut received).unwrap();
                receive(serde_json::from_slice(&received).unwrap());
                json!({"success":true})
            }.to_string();
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{result}",result.len()).unwrap();
        }
    });
    Ok((port, receiver))
}

#[test]
fn only_a_local_render_service_can_receive_a_checked_request() -> Result<()> {
    let args = json!({"usd_file":"file:/example.usda","render_settings":{"camera":"/World/Lead"}});
    let expected = args.clone();
    let (port, receiver) = mock_service(1, move |actual| assert_eq!(expected, actual))?;
    let kit = kit::Service::connect(port)?;
    kit.run(&args)?;
    receiver.join().unwrap();
    Ok(())
}

#[test]
#[ignore = "requires archived pilot and native OpenUSD. Kit is a local mock"]
fn mock_kit_burst_runs_the_complete_review_path() -> Result<()> {
    let root = Temp::new().unwrap();
    let folder = std::path::PathBuf::from(std::env::var_os("LEAD_RUNS").unwrap())
        .join("lead-scenes-01/scenes/pro241-s06_0-Bay-2950");
    let spec = descriptor(&folder)?;
    let n = spec["samples"].as_u64().unwrap() as usize;
    let image = |y: u8| {
        let mut bytes = Vec::new();
        let mut png = png::Encoder::new(&mut bytes, WIDTH as u32, HEIGHT as u32);
        png.set_color(png::ColorType::Rgb);
        png.set_depth(png::BitDepth::Eight);
        png.set_compression(png::Compression::Fast);
        png.write_header()
            .unwrap()
            .write_image_data(&vec![y; WIDTH * HEIGHT * 3])
            .unwrap();
        bytes
    };
    let frames = [image(32), image(200)];
    let (port, receiver) = mock_service(n, move |request| {
        let settings = &request["render_settings"];
        assert_eq!(settings["path_trace_spp"], 2);
        assert_eq!(settings["ptmb_fsc"], 0.);
        let dir = Path::new(settings["output_folder"].as_str().unwrap());
        for f in 312..=348 {
            fs::write(
                dir.join(format!("lead.{f:04}.png")),
                &frames[usize::from(f >= 324)],
            )
            .unwrap();
        }
    })?;
    let out = root.0.join("clips");
    run(&[
        folder.display().to_string(),
        out.display().to_string(),
        "--kit-port".into(),
        port.to_string(),
    ])
    .map_err(err)?;
    receiver.join().unwrap();
    let record = dataset::audit(&out)?;
    assert_eq!(record["clips"], 1);
    assert_eq!(record["coverage"]["train"]["ball_targets"], 0);
    let image = dataset::pixels(&out, spec["clip_id"].as_str().unwrap())?;
    assert!(image[0] < 60 && image[image.len() - 1] > 160);
    Ok(())
}
