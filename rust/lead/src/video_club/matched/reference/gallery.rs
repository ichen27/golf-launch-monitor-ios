use super::*;
use media::{title, SKY};
use range::{LIGHTS, MODES};

const POSE: [&str; 11] = [
    "ball_u_px",
    "ball_v_px",
    "ball_diameter_paraxial_px",
    "clubhead_u_px",
    "clubhead_v_px",
    "butt_u_px",
    "butt_v_px",
    "hosel_u_px",
    "hosel_v_px",
    "clubhead_speed_mps",
    "ball_speed_mps",
];
const PHOTO: [&str; 4] = [
    "diameter_px",
    "edge_width_px",
    "setup_count",
    "flight_count",
];

pub fn payload(root: &Path) -> Result<Value> {
    let names: Vec<_> = LIGHTS
        .iter()
        .flat_map(|light| MODES.map(|mode| format!("{light}-{mode}")))
        .collect();
    let rows = read_csv(&root.join("answers/labels.csv"))?;
    if rows.len() != 25 {
        return Err("expected 25 frame centres".into());
    }
    let mut poses = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if index(&r["frame"])? != i
            || number(&r["sample"])? != -1.
            || (number(&r["t_s"])? - time(i)).abs() > 1e-7
        {
            return Err("expected ordered centre poses at 240 Hz about frame 12".into());
        }
        let mut row = json!({});
        for k in POSE {
            row[k] = json!(number(&r[k])?)
        }
        poses.push(row);
    }
    let mut metrics = json!({});
    for row in read_csv(&root.join("comparison/metrics.csv"))? {
        let name = text(&row["condition"])?;
        if metrics.get(name).is_some() {
            return Err("duplicate condition".into());
        }
        for k in PHOTO {
            metrics[name][k] = if row[k] == "" {
                Value::Null
            } else {
                json!(number(&row[k])?)
            }
        }
    }
    if metrics.as_object().unwrap().len() != 21
        || metrics.get("iPhone").is_none()
        || names.iter().any(|n| metrics.get(n).is_none())
    {
        return Err("expected the phone and every lighting and shutter combination".into());
    }
    let report = read(&root.join("comparison/metrics.json"))?;
    let hero = text(&report["hero"])?;
    if !names.iter().any(|n| n == hero) {
        return Err("unknown hero clip".into());
    }
    let plan = read(&root.join("plan.json"))?;
    let mut exposure = json!({});
    for mode in MODES {
        exposure[mode] = json!(number(&plan["shutter"][mode]["exposure_s"])? * 1000.)
    }
    Ok(
        json!({"names":names,"poses":poses,"metrics":metrics,"hero":hero,"exposure":exposure,"readout":1000.*number(&plan["shutter"]["rolling"]["readout_s"])?}),
    )
}
fn sheet(root: &Path, data: &Value, mut get: impl FnMut(&str) -> Result<Frame>) -> Result<Frame> {
    let rows = read_csv(&root.join("comparison/metrics.csv"))?;
    let percent = |name: &str, empty: &str| -> Result<String> {
        let value = &rows
            .iter()
            .find(|r| r["condition"] == name)
            .ok_or("missing condition")?["impact_area_ratio"];
        if value == "" {
            return Ok(empty.into());
        }
        Ok(format!("{:0.0}%", 100. * number(value)?))
    };
    let mut result = Frame::blank([1800, 1380], BG);
    let f = Fonts::load()?;
    f.write(
        &mut result,
        (36, 47),
        "7-iron   /   At contact",
        (42, 1, WHITE),
        false,
    );
    f.write(
        &mut result,
        (1764, 47),
        "ONE STRIKE     /     240 FPS     /     FRAME 12",
        (22, 1, MINT),
        true,
    );
    f.write(&mut result,(36,103),"Rows change sunlight. Columns change shutter timing. Each percentage compares the orange area at contact with the resting ball.",(24,0,GREY),false);
    f.write(
        &mut result,
        (36, 167),
        "Baseline view",
        (25, 1, WHITE),
        false,
    );
    let order = ["short", "baseline", "long", "rolling"];
    for (i, mode) in order.into_iter().enumerate() {
        let x = 430 + 336 * i;
        f.write(
            &mut result,
            (x, 167),
            &title(mode),
            (25, 1, if mode == "baseline" { MINT } else { WHITE }),
            false,
        );
        let exposure = number(&data["exposure"][mode])?;
        f.write(
            &mut result,
            (x + 318, 167),
            &format!("{} ms", (exposure * 1e4).round() / 1e4),
            (22, 0, GREY),
            true,
        );
    }
    for (j, light) in LIGHTS.into_iter().enumerate() {
        let y = 198 + j * 222;
        for (i, mode) in order.into_iter().enumerate() {
            let name = format!("{light}-{mode}");
            let frame = get(&name)?;
            if mode == "baseline" {
                result.paste(&frame.resize([368, 207]), 36, y);
                result.rect(36, y, 151, 37, BG);
                f.write(
                    &mut result,
                    (44, y + 17),
                    &title(light),
                    (21, 1, SKY),
                    false,
                );
            }
            let x = 430 + i * 336;
            let patch = pair::crop(&frame, P::new(537., 410.), [106, 69])?;
            result.paste(&patch.resize([318, 207]), x, y);
            result.rect(x + 244, y + 166, 74, 41, BG);
            f.write(
                &mut result,
                (x + 259, y + 186),
                &percent(&name, "—")?,
                (22, 1, WHITE),
                false,
            );
        }
    }
    let phone = percent("iPhone", "unmeasured")?;
    f.write(
        &mut result,
        (36, 1336),
        &format!(
            "Indoor iPhone reference    /    {phone} at estimated contact in a different swing"
        ),
        (23, 1, SKY),
        false,
    );
    f.write(
        &mut result,
        (1764, 1336),
        "3× crops    /    Rolling readout simulated",
        (22, 0, GREY),
        true,
    );
    Ok(result)
}
pub fn export(root: &Path, out: &Path) -> Result<()> {
    let data = payload(root)?;
    let mut html = include_str!("../../../../../../vision/range_review.html")
        .replace("__RANGE_DATA__", &data.to_string());
    if let Some(p) = out.parent() {
        fs::create_dir_all(p).map_err(error)?
    }
    fs::create_dir(out).map_err(error)?;
    let clips = out.join("clips");
    let frames = out.join("frames");
    fs::create_dir(&clips).map_err(error)?;
    fs::create_dir(&frames).map_err(error)?;
    for name in list(&data["names"])? {
        let id = text(name)?;
        let path = clips.join(format!("{id}.mp4"));
        fs::copy(root.join("conditions").join(id).join("clip.mp4"), &path).map_err(error)?;
        let info = measure::probe(&path, "stream=width,height,nb_frames,avg_frame_rate")?;
        let s = &info["streams"][0];
        if s["width"] != 960
            || s["height"] != 540
            || index(&s["nb_frames"])? != 25
            || s["avg_frame_rate"] != "240/1"
        {
            return Err(format!("unexpected dimensions or clock for {id}"));
        }
        review::tile(&path, &frames, id, 25, 5)?;
    }
    for (dir, name) in [("comparison", "Reference.mp4"), ("answers", "Overlay.mp4")] {
        fs::copy(root.join(dir).join(name), out.join(name)).map_err(error)?;
    }
    let grid = sheet(root, &data, |id| {
        Ok(clip(&clips.join(format!("{id}.mp4")))?.swap_remove(12))
    })?;
    poster(&out.join("Grid.jpg"), &grid).map_err(error)?;
    if root.join("Swing.mp4").is_file() {
        fs::copy(root.join("Swing.mp4"), out.join("Swing.mp4")).map_err(error)?;
        html = html.replace(
            "href=\"Range.jpg\">Wide view",
            "href=\"Swing.mp4\">Full swing",
        );
    }
    fs::write(out.join("index.html"), html).map_err(error)
}
pub fn run(args: &[String]) -> Result<()> {
    let [study, out] = args else {
        return Err("range-review STUDY NEW_FOLDER".into());
    };
    export(Path::new(study), Path::new(out))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_fields_order_and_missing_areas() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(error)?;
        let root = tmp.path();
        fs::create_dir(root.join("answers")).map_err(error)?;
        fs::create_dir(root.join("comparison")).map_err(error)?;
        let mut plan = json!({});
        let mut table=String::from("condition,diameter_px,edge_width_px,setup_count,flight_count,impact_area_ratio\niPhone,,1.28,12,3,\n");
        for light in LIGHTS {
            for (mode, (e, r)) in MODES
                .into_iter()
                .zip([(1., 0.), (0.5, 0.), (2., 0.), (1., 1.)])
            {
                plan["shutter"][mode] = json!({"exposure_s":0.0008*e,"readout_s":0.0008*r});
                table.push_str(&format!("{light}-{mode},,1.28,12,3,\n"));
            }
        }
        let input = root.join("comparison/metrics.csv");
        let poses = root.join("answers/labels.csv");
        let mut csv = format!("frame,sample,t_s,{},unused\n", POSE.join(","));
        for i in 0..25 {
            csv.push_str(&format!(
                "{i},-1,{},{},private\n",
                time(i),
                vec![(i + 1).to_string(); 11].join(",")
            ))
        }
        save_json(&root.join("plan.json"), &plan)?;
        save_json(
            &root.join("comparison/metrics.json"),
            &json!({"hero":"sun-baseline"}),
        )?;
        fs::write(&input, &table).map_err(error)?;
        fs::write(&poses, &csv).map_err(error)?;
        let data = payload(root)?;
        assert!(
            !data.to_string().contains("private")
                && data["metrics"]["sun-short"]["diameter_px"].is_null()
        );
        assert_eq!(data["poses"][12]["ball_u_px"], 13.);
        assert_eq!(data["exposure"]["short"], 0.4);
        assert_eq!(data["readout"], 0.8);
        if Fonts::load().is_ok() {
            let mut seen = Vec::new();
            let sheet = sheet(root, &data, |id| {
                seen.push(id.to_owned());
                let (a, b) = id.split_once('-').unwrap();
                let i = LIGHTS.iter().position(|&v| v == a).unwrap();
                let j = MODES.iter().position(|&v| v == b).unwrap();
                Ok(Frame::blank([960, 540], [i as u8 * 40, 0, j as u8 * 60]))
            })?;
            assert_eq!(seen.len(), 20);
            for (i, m) in [1u8, 0, 2, 3].into_iter().enumerate() {
                for j in 0..5 {
                    assert_eq!(
                        sheet.pixels[(298 + j * 222) * 1800 + 550 + 336 * i],
                        [40 * j as u8, 0, 60 * m]
                    )
                }
            }
        }
        fs::write(&poses, csv.replace("12,-1,", "12,0,")).map_err(error)?;
        assert!(payload(root).is_err());
        fs::write(&poses, &csv).map_err(error)?;
        fs::write(&input, format!("{table}sun-short,14,1,1,0,\n")).map_err(error)?;
        assert!(payload(root).is_err());
        fs::write(&input, table.trim_end().rsplit_once('\n').unwrap().0).map_err(error)?;
        assert!(payload(root).is_err());
        Ok(())
    }
}
