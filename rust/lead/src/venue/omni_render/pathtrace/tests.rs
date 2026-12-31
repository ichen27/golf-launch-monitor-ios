use super::*;
use crate::venue::omni_stage::lens::native_capture;
use std::io::Read;
use zip::ZipArchive;
fn archive() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/omniverse/rtx")
}
fn bytes(files: &mut ZipArchive<fs::File>, name: &str) -> Result<Vec<u8>> {
    let mut data = vec![];
    files.by_name(name)?.read_to_end(&mut data)?;
    Ok(data)
}
#[test]
fn probe_and_burst_have_independent_cadences() -> Result<()> {
    let mut plan = json!({"interaction":{"training_ok":true},"camera":{"eye":[1,2,3]},"samples":8,
        "frames":(0..16).map(|i|(0..8).map(|s|json!({"seconds":(i as f64-6.+(s as f64-3.5)/100.)/240.})).collect::<Vec<_>>()).collect::<Vec<_>>()});
    let burst = frames(&plan, "burst", None)?;
    assert_eq!(burst.samples.len(), 128);
    assert!(burst
        .samples
        .iter()
        .enumerate()
        .all(|(j, (i, p))| j / 8 == *i && p == &plan["frames"][*i][j % 8]));
    assert_eq!(frames(&plan, "look", None)?.samples.len(), 5);
    assert_eq!(
        frames(&plan, "probe", None)?.samples[0].1,
        plan["frames"][6][4]
    );
    let mut motion = json!({"camera":{"eye":[0,1,2]},"ticks":[424,432,433],"poses":[{"seconds":-8./240.},{"seconds":0},{"seconds":1./240.}]});
    let sequence = frames(&plan, "motion", Some(&motion))?;
    assert_eq!(sequence.view["camera"], motion["camera"]);
    assert_eq!(plan["camera"]["eye"], json!([1, 2, 3]));
    motion["ticks"][1] = json!(428);
    assert!(frames(&plan, "motion", Some(&motion)).is_err());
    plan["interaction"]["training_ok"] = json!(false);
    for name in ["look", "probe", "burst", "motion"] {
        assert!(frames(&plan, name, None).is_err());
    }
    Ok(())
}
#[test]
fn archived_poses_and_stills() -> Result<()> {
    let folder = archive();
    let metadata = load(&folder.join("captures.json"))?;
    let runs = metadata["runs"].as_object().ok_or("bad capture summary")?;
    let mut inputs = ZipArchive::new(fs::File::open(folder.join("inputs.zip"))?)?;
    let mut stills = ZipArchive::new(fs::File::open(folder.join("stills.zip"))?)?;
    assert_eq!(runs.len(), 10);
    assert_eq!(stills.len(), 8);
    for (name, run) in runs {
        let mut plan =
            serde_json::from_slice(&bytes(&mut inputs, &format!("{}.json", run["row"]))?)?;
        if name == "native" {
            plan = native_capture(&plan)?;
        }
        let motion = if name == "swing" {
            Some(serde_json::from_slice(&bytes(&mut inputs, "swing.json")?)?)
        } else {
            None
        };
        assert_eq!(plan_hash(&plan)?, run["planHash"], "{name}");
        assert_eq!(
            json!(motion.as_ref().map(plan_hash).transpose()?),
            run["motionHash"]
        );
        assert_eq!(run["renderer"], "PathTracing");
        let seq = frames(&plan, run["mode"].as_str().unwrap(), motion.as_ref())?;
        let saved = array(&run["captures"])?;
        assert_eq!(saved.len(), seq.samples.len());
        let mut by_hash = BTreeMap::new();
        for ((tick, mut pose), saved) in seq.samples.into_iter().zip(saved) {
            assert_eq!(saved["frame"], tick);
            assert_eq!(saved["seconds"], pose["seconds"]);
            let slot = size(&saved["slot"])?;
            let digest = run["sha256"][format!("sharp-{tick:03}-{slot:02}.png")]
                .as_str()
                .ok_or("missing digest")?;
            pose.as_object_mut().unwrap().remove("seconds");
            assert_eq!(*by_hash.entry(digest).or_insert_with(|| pose.clone()), pose);
        }
        assert_eq!(run["uniqueFrames"], by_hash.len());
        if let Some(still) = run.get("still") {
            let data = bytes(&mut stills, still["file"].as_str().unwrap())?;
            assert_eq!(
                format!("{:x}", Sha256::digest(data)),
                run["sha256"][still["source"].as_str().unwrap()]
            );
        }
    }
    for (name, width) in [("phone", 960), ("native", 1920)] {
        let quality = load(&folder.join(format!("{name}-quality.json")))?;
        assert_eq!(quality["stream"]["width"], width);
        assert_eq!(quality["stream"]["avg_frame_rate"], "240/1");
        assert_eq!(quality["repeated_adjacent_frames"], 0);
        assert_eq!(
            quality["sha256"],
            format!(
                "{:x}",
                Sha256::digest(fs::read(folder.join(format!("{name}-240fps.mp4")))?)
            )
        );
    }
    Ok(())
}
#[test]
fn rejects_unmatched_exposures_and_venues() -> Result<()> {
    let options = |line: &str| {
        Options::parse(
            &line
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        )
    };
    for args in [
        "plan out burst --scale 2 --check-only",
        "plan out motion --check-only",
        "plan out look --projector 10 20 --prepare",
        "plan out probe --spp 0 --prepare",
        "plan out probe --sky 0 --prepare",
        "plan out probe --sky 1 2 --projector 4 --prepare",
        "plan out burst --prepare --kit-port 1",
    ] {
        assert!(options(args).is_err(), "{args}");
    }
    let q = options("plan out probe --sky 2 --projector 10 15 --prepare")?;
    assert_eq!(q.levels(), vec![(2., Some(10.)), (2., Some(15.))]);
    let sky = "def DomeLight \"Sky\" {\nfloat inputs:intensity = 30\n}\n";
    assert!(lighting(sky, 2., Some(1.), 1.).is_err());
    assert!(lighting(sky, 2., None, 2.).is_err());
    assert!(lighting(sky, 2., None, 1.)?.contains("intensity = 60"));
    Ok(())
}
