//! Atomic transport for the original Ultra Wide archives. Input luma stays
//! full-range through the H.264 encoder. Labels never enter the codec.
use super::*;
use std::{io::Write, process::Stdio, time::Duration};

pub(super) fn ffmpeg() -> Command {
    let mut command = Command::new(std::env::var_os("FFMPEG").unwrap_or_else(|| "ffmpeg".into()));
    command.args(["-hide_banner", "-loglevel", "error"]);
    command
}
pub fn encode(source: &Path, output: &Path, qp: u8) -> Result<Value> {
    if qp > 16 || output.try_exists()? || output.is_symlink() {
        return Err("expected a new movie and QP 0–16".into());
    }
    let y = luma(source)?;
    let mut archive = Reader::open(source)?;
    let color = archive.contains("chroma");
    let uv = if color {
        let (shape, uv) = archive.bytes("chroma")?;
        if shape != [N, 270, 480, 2] {
            return Err("expected centered 4:2:0 chroma".into());
        }
        uv
    } else {
        vec![128; N * NPIXELS / 2]
    };
    let mut child = ffmpeg()
        .args([
            "-n",
            "-f",
            "rawvideo",
            "-pixel_format",
            "yuvj420p",
            "-video_size",
            "960x540",
            "-framerate",
            "240",
            "-i",
            "-",
            "-an",
            "-threads",
            "2",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-qp",
            &qp.to_string(),
            "-color_range",
            "pc",
            "-colorspace",
            "smpte170m",
            "-movflags",
            "+faststart",
        ])
        .arg(output)
        .stdin(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().ok_or("missing encoder pipe")?;
    let mut plane = vec![0; NPIXELS / 4];
    let sent = (|| -> std::io::Result<()> {
        for (luma, chroma) in y
            .as_chunks::<NPIXELS>()
            .0
            .iter()
            .zip(uv.as_chunks::<{ NPIXELS / 2 }>().0)
        {
            input.write_all(luma)?;
            for i in [0, 1] {
                for (dst, p) in plane.iter_mut().zip(chroma.as_chunks::<2>().0) {
                    *dst = p[i];
                }
                input.write_all(&plane)?;
            }
        }
        Ok(())
    })();
    drop(input);
    if !child.wait()?.success() {
        return Err("FFmpeg encoding failed".into());
    }
    sent?;
    let decoded = luma(output)?;
    let (mut total, mut squared, mut peak) = (0u64, 0u64, 0u8);
    for (&a, &b) in decoded.iter().zip(&y) {
        let d = a.abs_diff(b);
        peak = peak.max(d);
        total += d as u64;
        squared += (d as u64).pow(2);
    }
    let mse = squared as f64 / y.len() as f64;
    if mse > 8. || (qp == 0 && mse != 0.) {
        return Err("excessive coding error or shifted luma range".into());
    }
    Ok(
        json!({"file":output.file_name().and_then(|s|s.to_str()).ok_or("invalid filename")?,"encoded_bytes":output.metadata()?.len(),"has_color":color,"qp":qp,
    "sha256":digest(output)?,"decoded_luma_sha256":sha(&decoded),"mae_y":total as f64/y.len() as f64,"max_error_y":peak,"psnr_y_db":(mse>0.).then(||10.*(255.0f64.powi(2)/mse).log10())}),
    )
}

fn parse_batch(path: &Path) -> Option<(&str, &str, usize)> {
    let name = path.file_name()?.to_str()?;
    let (venue, start) = name.split_once('-')?;
    if !super::super::VENUES.contains(&venue)
        || start.len() != 6
        || !start.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((name, venue, start.parse().ok()?))
}
pub fn package(source: &Path, output: &Path, qp: u8) -> Result<PathBuf> {
    let (name, venue, start) = parse_batch(source).ok_or("expected a venue batch")?;
    let index = super::super::VENUES
        .iter()
        .position(|v| *v == venue)
        .ok_or("unknown venue")?;
    let marker = fs::read(source.join("complete.json"))?;
    let mut payload: Value = serde_json::from_slice(&marker)?;
    let n = list(&payload["clips"])?.len();
    if qp > 16
        || payload["schema"] != SOURCE
        || payload["clock_hz"] != 240
        || payload["probe"] != false
        || n == 0
        || payload["renderer"] != "PathTracing"
    {
        return Err("only complete unmarked RTX training captures may be packed".into());
    }
    check::require_receipt(&payload["scene"])?;
    let base = check::Collection::Lead
        .offset(text(&payload["expansion_sha256"])?)
        .ok_or("unapproved motion plan")? as usize;
    if payload["face_sha256"] != check::LEAD_FACE_HASH
        || start < base
        || start + n > base + 10000
        || fs::read(source.join("manifest.json"))? != marker
    {
        return Err("unapproved Lead motion package, face reference or camera batch".into());
    }
    let target = output.join(format!("{name}.tar"));
    if target.try_exists()? || target.is_symlink() {
        return Err("archive already exists".into());
    }
    let temp = tempfile::tempdir_in(output)?;
    let folder = temp.path().join(name);
    fs::create_dir(&folder)?;
    fs::write(folder.join("source.json"), &marker)?;
    let mut details = Vec::new();
    let clock = json!(ticks().as_slice());
    for (i, clip) in payload["clips"]
        .as_array_mut()
        .ok_or("missing clips")?
        .iter_mut()
        .enumerate()
    {
        let filename = text(&clip["file"])?;
        let stem = filename
            .strip_suffix(".npz")
            .ok_or("invalid movie source")?;
        if stem.is_empty()
            || !stem
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            || clip["ticks"] != clock
            || clip["view"] != "lead"
            || clip["venue"] != venue
            || clip["seed"] != 4 * (start + i) + index
        {
            return Err("unexpected movie source".into());
        }
        let input = source.join(filename);
        if input.is_symlink() || digest(&input)? != clip["sha256"] {
            return Err("changed input digest".into());
        }
        let movie = folder.join(format!("{stem}.mp4"));
        let info = encode(&input, &movie, qp)?;
        if digest(&input)? != clip["sha256"] {
            return Err("source changed while encoding".into());
        }
        clip["source_file"] = clip["file"].take();
        clip["source_sha256"] = clip["sha256"].take();
        for k in ["file", "sha256", "decoded_luma_sha256"] {
            clip[k] = info[k].clone();
        }
        details.push(info);
    }
    payload["codec"] = json!("H.264 4:2:0 BT.601 full range");
    let packed = canonical(&payload)?;
    for key in ["manifest.json", "complete.json"] {
        fs::write(folder.join(key), &packed)?;
    }
    let receipt =
        json!({"source_sha256":sha(&marker),"manifest_sha256":sha(&packed),"clips":details});
    fs::write(folder.join("receipt.json"), canonical(&receipt)?)?;
    let archive = temp.path().join(format!("{name}.tar"));
    let done = Command::new("tar")
        .env("COPYFILE_DISABLE", "1")
        .arg("-cf")
        .arg(&archive)
        .arg("-C")
        .arg(temp.path())
        .arg(name)
        .status()?;
    if !done.success() {
        return Err("tar archive failed".into());
    }
    fs::hard_link(&archive, &target)?;
    Ok(target)
}

pub fn run(args: &[String]) -> Result<()> {
    let [source, output, flags @ ..] = args else {
        return Err(
            "expected lead-video SOURCE OUTPUT [--qp 0..16] [--workers 1..8] [--watch]".into(),
        );
    };
    let output = Path::new(output);
    let (mut qp, mut workers, mut watch) = (13u8, 1usize, false);
    let mut opts = flags.iter();
    while let Some(opt) = opts.next() {
        match opt.as_str() {
            "--qp" => qp = opts.next().ok_or("missing QP")?.parse()?,
            "--workers" => workers = opts.next().ok_or("missing worker count")?.parse()?,
            "--watch" => watch = true,
            _ => return Err("unexpected packaging option".into()),
        }
    }
    if !(1..=8).contains(&workers) || qp > 16 {
        return Err("expected 1..8 workers and QP 0..16".into());
    }
    fs::create_dir_all(output)?;
    loop {
        let mut jobs = Vec::new();
        for entry in fs::read_dir(source)? {
            let dir = entry?.path();
            if let Some((name, _, _)) = parse_batch(&dir) {
                if dir.join("complete.json").is_file()
                    && !output.join(format!("{name}.tar")).exists()
                {
                    jobs.push(dir);
                }
            }
        }
        jobs.sort();
        for group in jobs.chunks(workers) {
            std::thread::scope(|scope| -> Result<()> {
                let workers = group
                    .iter()
                    .map(|dir| {
                        scope.spawn(move || package(dir, output, qp).map_err(|e| e.to_string()))
                    })
                    .collect::<Vec<_>>();
                for worker in workers {
                    let path = worker.join().map_err(|_| "archive worker failed")??;
                    println!(
                        "PACKED {} {} {}",
                        path.display(),
                        path.metadata()?.len(),
                        digest(&path)?
                    );
                }
                Ok(())
            })?;
        }
        if !watch || output.join("STOP").exists() {
            break;
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimple_camera_ci::models;
    fn marker(hash: &str) -> Value {
        json!({"schema":SOURCE,"renderer":"PathTracing","clock_hz":240,"probe":false,
            "scene":models::provenance(&[])["scene"],"expansion_sha256":crate::package::PLAN_SHA256,"face_sha256":check::LEAD_FACE_HASH,
            "clips":[{"file":"sample.npz","ticks":ticks().as_slice(),"view":"lead","venue":"Bay","seed":3,"sha256":hash}]})
    }
    fn save(dir: &Path, marker: &Value) -> Result<()> {
        let bytes = canonical(marker)?;
        for name in ["manifest.json", "complete.json"] {
            fs::write(dir.join(name), &bytes)?;
        }
        Ok(())
    }
    #[test]
    fn packaging_rejects_probe_changed_plan_clock_and_bad_rasters() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let batch = temp.path().join("Bay-000000");
        fs::create_dir(&batch)?;
        let input = batch.join("sample.npz");
        let mut out = Writer::create(&input)?;
        out.bytes("frames", &[1, 4, 4], &[0; 16])?;
        out.finish()?;
        let base = marker(&digest(&input)?);
        for (k, v) in [
            ("probe", json!(true)),
            ("renderer", json!("RayTracedLighting")),
            ("schema", json!("old")),
            ("clock_hz", json!(120)),
            ("scene", json!({})),
            ("expansion_sha256", json!(check::EXPANSION_PLAN)),
            ("face_sha256", json!("bad")),
        ] {
            let mut invalid = base.clone();
            invalid[k] = v;
            save(&batch, &invalid)?;
            assert!(package(&batch, temp.path(), 13).is_err());
        }
        for (k, v) in [
            ("file", json!("../sample.npz")),
            ("seed", json!(0)),
            ("ticks", json!([1, 2])),
            ("sha256", json!("bad")),
        ] {
            let mut invalid = base.clone();
            invalid["clips"][0][k] = v;
            save(&batch, &invalid)?;
            assert!(package(&batch, temp.path(), 13).is_err());
        }
        save(&batch, &base)?;
        assert!(luma(&input).is_err());
        assert!(package(&batch, temp.path(), 13).is_err());
        assert!(!temp.path().join("Bay-000000.tar").exists());
        Ok(())
    }
    #[test]
    #[ignore = "requires FFmpeg with libx264 and tar"]
    fn full_range_lossless_transport() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join("Bay-000000");
        fs::create_dir(&source)?;
        let path = source.join("sample.npz");
        let mut pixels = vec![0; N * NPIXELS];
        for (i, row) in pixels.as_chunks_mut::<960>().0.iter_mut().enumerate() {
            row[480..].fill(255);
            if i % 540 < 32 {
                for (k, x) in row[..256].iter_mut().enumerate() {
                    *x = k as u8;
                }
            } else if i % 540 < 64 {
                row.fill((i / 540) as u8);
            }
        }
        let mut file = Writer::create(&path)?;
        file.bytes("frames", &[N, 540, 960], &pixels)?;
        file.finish()?;
        save(&source, &marker(&digest(&path)?))?;
        let archive = package(&source, tmp.path(), 0)?;
        assert!(package(&source, tmp.path(), 0).is_err());
        let unpack = tmp.path().join("read");
        fs::create_dir(&unpack)?;
        assert!(Command::new("tar")
            .arg("-xf")
            .arg(archive)
            .arg("-C")
            .arg(&unpack)
            .status()?
            .success());
        let batch = unpack.join("Bay-000000");
        assert_eq!(
            fs::read(source.join("complete.json"))?,
            fs::read(batch.join("source.json"))?
        );
        let clip = read(&batch.join("manifest.json"))?["clips"][0].clone();
        let movie = batch.join(text(&clip["file"])?);
        assert_eq!(clip["source_sha256"], digest(&path)?);
        assert_eq!(clip["sha256"], digest(&movie)?);
        assert!(luma(&movie)? == pixels);
        Ok(())
    }
}
