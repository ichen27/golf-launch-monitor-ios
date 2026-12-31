//! Consecutive ticks use a common retimed layer. A dropped frame or change
//! in sample density starts a new pass. Never synthesize missing exposures.
use super::*;
use std::{collections::BTreeMap, io::Write};

pub(super) fn text(path: &Path) -> Result<&str> {
    path.to_str()
        .filter(|s| !s.contains(['@', '\n', '\r', '\\']))
        .ok_or_else(|| "unsupported Kit path".into())
}
fn request(dir: &Path, view: &str, spp: u64, frames: usize, size: [usize; 2]) -> Result<Value> {
    camera_request(dir, layer::camera_name(view)?, spp, frames, size)
}
pub(crate) fn camera_request(
    dir: &Path,
    name: &str,
    spp: u64,
    frames: usize,
    size: [usize; 2],
) -> Result<Value> {
    let file = text(dir)?
        .bytes()
        .map(|b| match b {
            b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'/' | b'.' | b'-' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect::<String>();
    Ok(json!({
        "usd_file":format!("file:{file}/scene.usda"),
        "render_settings":{
            "camera":format!("/World/{name}"),"range_type":0,"fps":240,
            "start_frame":1,"end_frame":frames,"capture_every_nth_frames":1,
            "res_width":size[0],"res_height":size[1],"spp_per_iteration":spp,
            "path_trace_spp":spp,"ptmb_subframes_per_frame":1,"ptmb_fso":0.,"ptmb_fsc":0.,
            "output_folder":text(dir)?,"file_name":"sharp","file_name_num_pattern":".####",
            "file_type":".png","save_alpha":false,"hdr_output":false,"overwrite_existing_frames":false
        },
        "render_start_delay":3,"bad_frame_size_threshold":0,"max_bad_frame_threshold":0
    }))
}
fn materialize(file: &Path, data: &[u8], make: bool) -> Result<()> {
    if make {
        fs::File::create_new(file)?.write_all(data)?;
    } else if file.canonicalize()? != file || fs::read(file)? != data {
        return Err(format!("indirect or changed batch file {}", file.display()).into());
    }
    Ok(())
}
pub(super) struct Batch {
    size: [usize; 2],
    paths: BTreeMap<(String, usize, usize), PathBuf>,
    pub(super) requests: Vec<Value>,
    pub(super) receipt: Value,
}
impl Batch {
    pub(super) fn open(root: &Path, make: bool, scene: &str, receipt: Value) -> Result<Self> {
        if make {
            fs::create_dir(root)?;
        }
        let root = root.canonicalize()?;
        let path = root.join("camera.usda");
        materialize(&path, scene.as_bytes(), make)?;
        let composed=tool::usdcat(&path,Some("/World/ShotBall,/World/Actor/PlayerIron/Equipment,/World/Behind,/World/Trail,/World/Lead"))?;
        if !composed.contains("def Sphere \"ShotBall\"")
            || !composed.contains("def Xform \"Equipment\"")
            || ["Behind", "Trail", "Lead"]
                .iter()
                .any(|view| !composed.contains(&format!("def Camera \"{view}\"")))
        {
            return Err("missing camera, ball or club in composed layer".into());
        }
        let records = list(&receipt["records"])?;
        let size: [usize; 2] = serde_json::from_value(receipt["sensor_wh"].clone())?;
        let spp = receipt["samples_per_pixel"].as_u64().ok_or("invalid spp")?;
        let mut requests = Vec::new();
        let mut paths = BTreeMap::new();
        let mut start = 0;
        while start < records.len() {
            let first = list(&records[start]["ticks"])?;
            let mut end = start + 1;
            while end < records.len() {
                let ticks = list(&records[end]["ticks"])?;
                let dt = (end - start) as f64;
                if ticks.len() != first.len()
                    || ticks.iter().zip(first).any(|(t, u)| {
                        (t.as_f64().unwrap() - u.as_f64().unwrap() - dt).abs() > 1e-10
                    })
                {
                    break;
                }
                end += 1;
            }
            let count = end - start;
            for view in list(&receipt["views"])? {
                let view = string(view)?;
                for (k, t) in first.iter().enumerate() {
                    let dir = root.join(format!("{view}-{start:04}-{k:03}"));
                    if make {
                        fs::create_dir(&dir)?;
                    }
                    let shift = 1. - number(t)?;
                    let layer = format!(
                        r#"#usda 1.0
(
    startTimeCode = 1
    endTimeCode = {count}
    framesPerSecond = 240
    timeCodesPerSecond = 240
    metersPerUnit = 1
    upAxis = "Z"
    subLayers = [@../camera.usda@ (offset = {shift})]
)
"#
                    );
                    materialize(&dir.join("scene.usda"), layer.as_bytes(), make)?;
                    let args = request(&dir, view, spp, count, size)?;
                    materialize(
                        &dir.join("request.json"),
                        &serde_json::to_vec_pretty(&args)?,
                        make,
                    )?;
                    requests.push(args);
                    for j in start..end {
                        paths.insert(
                            (view.to_owned(), j, k),
                            dir.join(format!("sharp.{:04}.png", j - start + 1)),
                        );
                    }
                }
            }
            start = end;
        }
        let manifest = json!({"schema":"dimple-app-kit-v1","receipt":receipt,"requests":requests});
        materialize(
            &root.join("batch.json"),
            &serde_json::to_vec_pretty(&manifest)?,
            make,
        )?;
        Ok(Self {
            size,
            paths,
            requests,
            receipt,
        })
    }
    pub(super) fn frame(&self, view: &str, j: usize, k: usize) -> Result<Frame> {
        let path = self
            .paths
            .get(&(view.to_owned(), j, k))
            .ok_or("missing sharp pass")?;
        if &path.canonicalize()? != path {
            return Err("indirect Kit image".into());
        }
        let image = Frame::read(path)?;
        if image.size() != self.size || image.pixels.iter().all(|&p| p == image.pixels[0]) {
            return Err("missing or invalid native RGB render".into());
        }
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kit_receives_one_local_sharp_request_and_returns_untouched_rgb() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().canonicalize()?;
        let size = [8, 4];
        let args = request(&dir, "behind", 2, 1, size)?;
        let staged = dir.join("sharp.0001.png");
        let batch = Batch {
            size,
            paths: BTreeMap::from([(("behind".to_owned(), 0, 0), staged)]),
            receipt: Value::Null,
            requests: vec![args.clone()],
        };
        let mut pixels = vec![[63, 70, 80]; 32];
        pixels[2] = [140, 207, 255];
        let copy = pixels.clone();
        let (port, host) = crate::rtx::tests::mock_service(1, move |value| {
            assert_eq!(value, args);
            let settings = &value["render_settings"];
            assert_eq!(settings["camera"], "/World/Behind");
            assert_eq!(settings["ptmb_subframes_per_frame"], 1);
            assert_eq!(settings["overwrite_existing_frames"], false);
            let path =
                Path::new(settings["output_folder"].as_str().unwrap()).join("sharp.0001.png");
            save_rgb(&path, size, &copy).unwrap();
        })?;
        let service = kit::Service::connect(port)?;
        assert!(batch.frame("behind", 0, 0).is_err());
        service.run(&batch.requests[0])?;
        host.join().unwrap();
        assert_eq!(batch.frame("behind", 0, 0)?.pixels, pixels);
        assert!(batch.frame("lead", 0, 0).is_err());
        Ok(())
    }
}
