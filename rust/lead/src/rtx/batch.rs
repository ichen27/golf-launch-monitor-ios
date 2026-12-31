//! Export sharp Kit render passes. One USD layer per shutter bin retimes the
//! original stage so that each integer frame is an exact fractional sample.
use super::{sensor::Shutter, *};
use crate::{
    archive::{COUNT, HEIGHT, WIDTH},
    pilot::tool::{channel, usdcat},
};
use std::{
    io::{BufReader, Cursor},
    path::PathBuf,
};

const FIRST: usize = IMPACT as usize - archive::IMPACT;
const LAST: usize = FIRST + COUNT - 1;
const MASK: &str = "/World/ShotBall,/World/PlayerClip/Equipment";

fn text(path: &Path) -> Result<&str> {
    path.to_str()
        .filter(|s| !s.contains(['@', '\n', '\r', '\\']))
        .ok_or_else(|| "expected a UTF-8 Kit path without USD delimiters".into())
}

fn layer(source: &Path, shift: f64) -> Result<String> {
    let path = text(source)?;
    Ok(format!(
        r#"#usda 1.0
(
    startTimeCode = {START}
    endTimeCode = {END}
    framesPerSecond = {HZ}
    timeCodesPerSecond = {HZ}
    metersPerUnit = 1
    upAxis = "Z"
    subLayers = [
        @{path}@ (offset = {shift})
    ]
)

over "World"
{{
    over "Lead"
    {{
        double shutter:open = 0
        double shutter:close = 0
    }}
}}
"#
    ))
}

// CaptureOptions defaults to PATH_TRACE. Set both shutter endpoints to zero,
// since motion blur and rolling readout are integrated by the Rust sensor.
fn request(dir: &Path) -> Result<Value> {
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
            "camera":"/World/Lead","range_type":0, "fps":HZ as usize,
            "start_frame":FIRST,"end_frame":LAST,"capture_every_nth_frames":1,
            "res_width":WIDTH,"res_height":HEIGHT,"spp_per_iteration":2,
            "path_trace_spp":2, "ptmb_subframes_per_frame":1, "ptmb_fso":0., "ptmb_fsc":0.,
            "output_folder":text(dir)?, "file_name":"lead","file_name_num_pattern":".####",
            "file_type":".png","save_alpha":false,"hdr_output":false,
            "overwrite_existing_frames":false
        },
        "render_start_delay":3, "bad_frame_size_threshold":0, "max_bad_frame_threshold":0
    }))
}

fn verify_shift(source: &str, layer: &Path, shift: f64) -> Result<()> {
    let composed = usdcat(layer, Some(MASK))?;
    fn compare<const N: usize>(
        source: &str,
        layer: &str,
        prim: &str,
        attr: &str,
        shift: f64,
    ) -> Result<()> {
        let samples =
            |s: &str| channel::<N>(s.split_once(prim).ok_or("missing animated prim")?.1, attr);
        let a = samples(source)?;
        let b = samples(layer)?;
        if a.is_empty()
            || a.len() != b.len()
            || a.iter()
                .zip(b)
                .any(|(&(t, p), (u, q))| (t + shift - u).abs() > 1e-8 || p != q)
        {
            return Err(format!("retimed layer changed {prim} {attr}"));
        }
        Ok(())
    }
    compare::<3>(
        source,
        &composed,
        r#"def Sphere "ShotBall""#,
        "translate",
        shift,
    )?;
    compare::<3>(
        source,
        &composed,
        r#"def Xform "Equipment""#,
        "translate",
        shift,
    )?;
    compare::<4>(
        source,
        &composed,
        r#"def Xform "Equipment""#,
        "orient",
        shift,
    )
}

fn check_or_write(path: &Path, bytes: &[u8], create: bool) -> Result<()> {
    if create {
        use std::io::Write;
        fs::File::create_new(path)
            .and_then(|mut f| f.write_all(bytes))
            .map_err(err)
    } else if read(path)? == bytes {
        Ok(())
    } else {
        Err(format!("stale Kit request or layer: {}", path.display()))
    }
}

pub(super) struct Batch {
    pub passes: Vec<(PathBuf, Value)>,
}

impl Batch {
    pub fn open(
        folder: &Path,
        spec: &Value,
        shutter: &Shutter,
        root: &Path,
        create: bool,
    ) -> Result<Self> {
        let source = folder.join("scene.usda");
        let original = if create {
            Some(usdcat(&source, Some(MASK))?)
        } else {
            None
        };
        if create {
            let mut private = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                private.mode(0o700);
            }
            private
                .create(root)
                .map_err(|e| format!("expected new Kit batch directory: {e}"))?;
        }
        if !root.symlink_metadata().map_err(err)?.is_dir() {
            return Err("expected a Kit batch directory".into());
        }
        let root = root.canonicalize().map_err(err)?;
        let n = shutter.bins.len();
        let mut passes = Vec::with_capacity(n);
        let mut entries = Vec::with_capacity(n);
        for i in 0..n {
            let dir = root.join(format!("bin-{i:03}"));
            let shift = FIRST as f64 - shutter.ticks[i];
            if shutter
                .ticks
                .iter()
                .skip(i)
                .step_by(n)
                .enumerate()
                .any(|(k, &t)| (t + shift - (FIRST + k) as f64).abs() > 1e-7)
            {
                return Err("unsupported nonuniform Kit sample intervals".into());
            }
            if create {
                fs::create_dir(&dir).map_err(err)?;
            }
            if !dir.symlink_metadata().map_err(err)?.is_dir() {
                return Err("expected a Kit pass directory".into());
            }
            let stage = layer(&source, shift)?;
            let path = dir.join("scene.usda");
            check_or_write(&path, stage.as_bytes(), create)?;
            if let Some(original) = &original {
                verify_shift(original, &path, shift)?;
            }
            let args = request(&dir)?;
            let bytes = serde_json::to_vec_pretty(&args).map_err(err)?;
            check_or_write(&dir.join("request.json"), &bytes, create)?;
            entries.push(json!({"bin":i,"offset_ticks":shift,
                "layer_sha256":digest(stage.as_bytes()),"request_sha256":digest(&bytes)}));
            passes.push((dir, args));
        }
        let index = json!({"schema":"dimple-lead-kit-batch-v1","review_only":true,
            "source":REVISION,"clip_id":spec["clip_id"],"scene_sha256":digest(&read(&folder.join("scene.json"))?),
            "stage_sha256":spec["stage_sha256"],"function":"render.run","passes":entries});
        check_or_write(
            &root.join("batch.json"),
            &serde_json::to_vec_pretty(&index).map_err(err)?,
            create,
        )?;
        Ok(Self { passes })
    }

    pub fn capture(&self, out: &Path, spec: &Value, shutter: &Shutter) -> Result<PathBuf> {
        let mut index = 0;
        for (dir, _) in &self.passes {
            let count = fs::read_dir(dir)
                .map_err(err)?
                .try_fold(0, |count, x| {
                    x.map(|x| count + usize::from(x.path().extension().is_some_and(|s| s == "png")))
                })
                .map_err(err)?;
            if count != COUNT {
                return Err(format!(
                    "expected exactly {COUNT} Kit frames in {}",
                    dir.display()
                ));
            }
        }
        sensor::capture(out, spec, shutter, |tick| {
            let frame = FIRST + index / self.passes.len();
            let (dir, _) = &self.passes[index % self.passes.len()];
            index += 1;
            let path = dir.join(format!("lead.{frame:04}.png"));
            png_rgb(&path).map_err(|e| format!("Kit sample at {tick} in {}: {e}", path.display()))
        })
    }
}

pub(super) fn png_rgb(path: &Path) -> Result<Vec<[u8; 3]>> {
    let meta = path.symlink_metadata().map_err(err)?;
    if !meta.is_file() || meta.len() > (WIDTH * HEIGHT * 8) as u64 {
        return Err("expected regular, bounded PNG file".into());
    }
    let mut decoder = png::Decoder::new(BufReader::new(Cursor::new(read(path)?)))
        .read_info()
        .map_err(err)?;
    let info = decoder.info();
    if (info.width, info.height) != (WIDTH as u32, HEIGHT as u32)
        || info.bit_depth != png::BitDepth::Eight
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
        || info.animation_control.is_some()
    {
        return Err("expected a single 960x540 RGB or RGBA 8-bit Kit frame".into());
    }
    let mut buf = vec![0; decoder.output_buffer_size().ok_or("oversized frame")?];
    let frame = decoder.next_frame(&mut buf).map_err(err)?;
    Ok(buf[..frame.buffer_size()]
        .chunks_exact(frame.color_type.samples())
        .map(|c| [c[0], c[1], c[2]])
        .collect())
}
