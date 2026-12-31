//! Export the private, offline four-case review. Deliberately copy a fixed
//! allowlist of fields and files, including no paths from the source manifest.
use super::*;
use std::process::Command;
const CLOCKS: [(&str, usize, usize); 3] =
    [("Phone", 30, 61), ("Render", 30, 61), ("Fast", 240, 25)];
const FILES: [&str; 5] = [
    "Phone.mp4",
    "Render.mp4",
    "Fast.mp4",
    "Pair.mp4",
    "Impact.jpg",
];
const TEMPLATE: &str = include_str!("../../../../../vision/matched_review.html");
pub(super) fn width(style: &str) -> Result<usize> {
    match style {
        "daylight" | "overcast" => Ok(540),
        "olive" | "dusk" => Ok(720),
        _ => Err("unknown range style".into()),
    }
}
fn field(row: &Value, k: &str, maximum: f64, optional: bool) -> Result<Value> {
    let v = row.get(k).ok_or_else(|| format!("missing {k}"))?;
    if optional && v.is_null() || v.as_f64().is_some_and(|x| (0.0..=maximum).contains(&x)) {
        return Ok(v.clone());
    }
    Err(format!("invalid numeric field {k}"))
}
pub fn scene(style: &str, row: &Value) -> Result<Value> {
    let w = width(style)?;
    if row["style"] != style
        || !row["reference"]
            .as_str()
            .is_some_and(|id| id.len() == 8 && id.bytes().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err("unexpected recording or scene".into());
    }
    let diagonal = 960_f64.hypot(w as f64);
    let mut data = json!({"style":style,"width":w,"reference":row["reference"],"marker_s":field(row,"marker_s",86400.,false)?,"offset_px":field(row,"offset_px",diagonal,true)?});
    if row.get("foot_rmse_px").is_some() {
        data["foot_rmse_px"] = field(row, "foot_rmse_px", diagonal, false)?
    }
    for name in ["phone", "render"] {
        let p = &row[name];
        data[name] = json!({"u":field(p,"u",w as f64-1.,false)?,"v":field(p,"v",959.,false)?,"diameter_px":field(p,"diameter_px",w as f64,true)?,"luma":field(p,"luma",255.,true)?});
        if p.get("coverage").is_some() || p.get("observations").is_some() {
            let hits: usize = parse(&p["coverage"])?;
            let total: usize = parse(&p["observations"])?;
            if total == 0 || hits > total {
                return Err("invalid sample coverage".into());
            }
            data[name]["coverage"] = json!(hits);
            data[name]["observations"] = json!(total)
        }
    }
    Ok(data)
}
fn check_clip(info: &Value, width: usize, fps: usize, count: usize) -> Result<()> {
    let rate = info["avg_frame_rate"]
        .as_str()
        .ok_or("missing average frame rate")?;
    let (n, d) = rate.split_once('/').unwrap_or((rate, "1"));
    let rate = n.parse::<f64>().map_err(error)? / d.parse::<f64>().map_err(error)?;
    if info["width"] != width
        || info["height"] != 960
        || index(&info["nb_frames"])? != count
        || !rate.is_finite()
        || (rate - fps as f64).abs() > 0.002 * rate.max(fps as f64)
        || info["side_data_list"].as_array().is_some_and(|v| {
            v.iter()
                .any(|s| s.get("rotation").is_some_and(|r| r.as_f64() != Some(0.)))
        })
    {
        return Err("unexpected raster, rotation or comparison clock".into());
    }
    Ok(())
}
fn strips(target: &Path, name: &str, w: usize, fps: usize, count: usize) -> Result<()> {
    let clip = target.join(format!("{name}.mp4"));
    let info = measure::probe(
        &clip,
        "stream=width,height,nb_frames,avg_frame_rate:stream_side_data=rotation",
    )?;
    check_clip(&info["streams"][0], w, fps, count)?;
    let dst = target.join("frames");
    tile(&clip, &dst, name, count, 4)
}
pub(super) fn tile(clip: &Path, dst: &Path, name: &str, count: usize, height: usize) -> Result<()> {
    measure::checked(
        Command::new("ffmpeg")
            .args(["-v", "error", "-nostdin", "-threads", "1", "-i"])
            .arg(clip)
            .args([
                "-an",
                "-filter_threads",
                "1",
                "-vf",
                &format!("format=yuvj420p,tile=1x{height}"),
                "-threads",
                "1",
                "-fps_mode",
                "passthrough",
                "-q:v",
                "2",
                "-start_number",
                "0",
            ])
            .arg(dst.join(format!("{name}-%d.jpg"))),
    )?;
    for i in 0..count.div_ceil(height) {
        if fs::metadata(dst.join(format!("{name}-{i}.jpg")))
            .map_err(error)?
            .len()
            == 0
        {
            return Err("empty preview strip".into());
        }
    }
    Ok(())
}
fn export(
    study: &Path,
    out: &Path,
    mut build: impl FnMut(&Path, &str, usize, usize, usize) -> Result<()>,
) -> Result<()> {
    let cases = STYLES
        .iter()
        .map(|&key| scene(key, &read(&study.join(key).join("metrics.json"))?))
        .collect::<Result<Vec<_>>>()?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(error)?
    }
    fs::create_dir(out).map_err(error)?;
    for key in STYLES {
        let dst = out.join(key);
        fs::create_dir_all(dst.join("frames")).map_err(error)?;
        for file in FILES {
            fs::copy(study.join(key).join(file), dst.join(file)).map_err(error)?;
        }
        let data = cases.iter().find(|r| r["style"] == key).unwrap();
        save_json(&dst.join("metrics.json"), data)?;
        for (name, fps, count) in CLOCKS {
            build(&dst, name, width(key)?, fps, count)?
        }
    }
    fs::write(
        out.join("index.html"),
        TEMPLATE.replace("__MATCHED_CASES__", &json!(cases).to_string()),
    )
    .map_err(error)
}
pub fn run(args: &[String]) -> Result<()> {
    let [src, out] = args else {
        return Err("matched-review STUDY NEW_FOLDER".into());
    };
    export(Path::new(src), Path::new(out), strips)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample(style: &str) -> Value {
        let b = json!({"u":345,"v":802,"diameter_px":12.3,"luma":122,"observations":30,"coverage":25,"path":"private-source.mov"});
        let mut data = json!({"style":style,"reference":"AB123456","marker_s":12.3,"offset_px":0.5,"phone":b,"render":b,"extra":"private-source.mov"});
        data["render"]["diameter_px"] = Value::Null;
        data
    }
    #[test]
    fn sanitize_and_reject_unsafe_values() -> Result<()> {
        let data = scene("olive", &sample("olive"))?;
        assert_eq!(data["width"], 720);
        assert!(data["render"]["diameter_px"].is_null());
        assert_eq!(data["phone"]["coverage"], 25);
        assert!(!data.to_string().contains("private-source"));
        for (key, val) in [
            ("style", json!("dusk")),
            ("reference", json!("</script>")),
            ("marker_s", Value::Null),
            ("u", json!(540)),
            ("v", json!(-1)),
            ("luma", json!(true)),
            ("diameter_px", json!("15")),
            ("coverage", json!(31)),
            ("observations", json!(0)),
        ] {
            let mut d = sample("daylight");
            if d.get(key).is_some() {
                d[key] = val
            } else {
                d["phone"][key] = val
            }
            assert!(scene("daylight", &d).is_err());
        }
        Ok(())
    }
    #[test]
    fn clip_counts_and_clock() -> Result<()> {
        let info = json!({"width":540,"height":960,"nb_frames":"61","avg_frame_rate":"30000/1001"});
        check_clip(&info, 540, 30, 61)?;
        check_clip(
            &json!({"width":540,"height":960,"nb_frames":"25","avg_frame_rate":"240/1"}),
            540,
            240,
            25,
        )?;
        for (key, v) in [
            ("width", json!(720)),
            ("height", json!(540)),
            ("nb_frames", json!(60)),
            ("avg_frame_rate", json!("240/1")),
            ("side_data_list", json!([{"rotation":-90}])),
        ] {
            let mut bad = info.clone();
            bad[key] = v;
            assert!(check_clip(&bad, 540, 30, 61).is_err())
        }
        Ok(())
    }
    #[test]
    fn clean_offline_gallery() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(error)?;
        let root = tmp.path();
        for key in STYLES {
            let dir = root.join(key);
            fs::create_dir(&dir).map_err(error)?;
            save_json(&dir.join("metrics.json"), &sample(key))?;
            for file in FILES.into_iter().chain(["private-source.mov"]) {
                fs::write(dir.join(file), format!("{key}{file}")).map_err(error)?
            }
        }
        let dest = root.join("site");
        let mut calls = 0;
        export(root, &dest, |dir, _, w, _, _| {
            assert_eq!(width(dir.file_name().unwrap().to_str().unwrap())?, w);
            calls += 1;
            Ok(())
        })?;
        assert_eq!(calls, 12);
        for key in STYLES {
            let dir = dest.join(key);
            assert_eq!(fs::read_dir(&dir).map_err(error)?.count(), 7);
            for file in FILES {
                assert_eq!(
                    fs::read_to_string(dir.join(file)).map_err(error)?,
                    format!("{key}{file}")
                )
            }
            assert!(!read(&dir.join("metrics.json"))?
                .to_string()
                .contains("private-source"));
        }
        let html = fs::read_to_string(dest.join("index.html")).map_err(error)?;
        assert!(
            html.contains("AB123456")
                && html.contains("href=\"Study.zip\"")
                && !html.contains("__MATCHED_CASES__")
                && !html.contains("private-source")
        );
        assert!(export(root, &dest, strips).is_err());
        Ok(())
    }
}
