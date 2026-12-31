//! Require identical recorded windows on both arms, including the attempts
//! that failed to resolve. Draw no guides or annotations into the raw frames.
use super::*;
const TEMPLATE: &str = include_str!("../../../../../../vision/expansion_report.html");

pub(super) struct Panel {
    pub rows: Vec<Value>,
    pub score: Value,
    pub details: Vec<Value>,
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.is_f64() || y.is_f64() => {
            let x = x.as_f64().unwrap();
            let y = y.as_f64().unwrap();
            (x - y).abs() <= 1e-12 * (1. + y.abs())
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, x)| y.get(k).is_some_and(|y| same(x, y)))
        }
        _ => a == b,
    }
}

pub(super) fn panel(folder: &Path, model: &Path) -> Result<Panel> {
    let receipt = read(&folder.join("freeze.json"))?;
    let source = folder.join("predictions.json");
    if digest(&model.join("freeze.json"))? != receipt["model"]
        || digest(&source)? != receipt["predictions"]
    {
        return Err("field run differs from frozen model or predictions".into());
    }
    let rows = list(&read(&source)?)?.to_vec();
    let score = read(&folder.join("score.json"))?;
    let details = list(&read(&folder.join("details.json"))?)?.to_vec();
    let mut ids = rows.iter().map(field::id).collect::<Result<Vec<_>>>()?;
    ids.sort_unstable();
    if score["predictions"] != receipt["predictions"]
        || ids.windows(2).any(|r| r[0] == r[1])
        || details.iter().map(field::id).collect::<Result<Vec<_>>>()? != ids
        || details.iter().any(|r| {
            ["observations", "hits", "reviewed"]
                .iter()
                .any(|&k| !r[k].is_u64())
        })
        || !same(
            &field::summarize(&details.iter().collect::<Vec<_>>())?,
            &score["combined"],
        )
    {
        return Err("field scores do not reconcile".into());
    }
    Ok(Panel {
        rows,
        score,
        details,
    })
}

fn samples(panel: &Panel) -> Result<BTreeMap<i64, [&Value; 8]>> {
    let keys = [
        "view",
        "marker",
        "x",
        "y",
        "setup_sha256",
        "luma_sha256",
        "pts",
        "tee_mm",
    ];
    panel
        .rows
        .iter()
        .map(|row| Ok((field::id(row)?, keys.map(|k| &row[k]))))
        .collect()
}
fn by_view<'a>(panel: &'a Panel, view: &str) -> Result<BTreeMap<i64, &'a Value>> {
    panel
        .details
        .iter()
        .filter(|r| view == "all" || r["view"] == view)
        .map(|r| Ok((field::id(r)?, r)))
        .collect()
}
pub(super) fn paired(left: &Panel, right: &Panel) -> Result<Value> {
    if ["matches", "centers", "attempts", "unfilmed"]
        .iter()
        .any(|&k| left.score[k] != right.score[k])
    {
        return Err("different reference panels".into());
    }
    if samples(left)? != samples(right)? {
        return Err("camera windows differ".into());
    }
    let mut data = json!({});
    for view in std::iter::once("all").chain(VIEWS) {
        let panels = [by_view(left, view)?, by_view(right, view)?];
        if !panels[0].keys().eq(panels[1].keys()) {
            return Err("position pairing changed".into());
        }
        let passed = panels.each_ref().map(|rows| {
            rows.iter()
                .filter(|(_, r)| r["result"] == "resolved")
                .map(|(&id, _)| id)
                .collect::<BTreeSet<_>>()
        });
        let shared = passed[0].intersection(&passed[1]).collect::<Vec<_>>();
        let mut totals = Vec::new();
        let mut common = Vec::new();
        for rows in panels {
            totals.push(field::summarize(
                &rows.values().copied().collect::<Vec<_>>(),
            )?);
            common.push(field::summarize(
                &shared.iter().map(|id| rows[id]).collect::<Vec<_>>(),
            )?);
        }
        data[view] = json!({"totals":totals,"common":common,"gained":passed[1].len()-shared.len(),"lost":passed[0].len()-shared.len()});
    }
    Ok(data)
}

fn save_frame(path: &Path, data: &[u8], portrait: bool) -> Result<()> {
    let (w, h) = if portrait { (540, 960) } else { (960, 540) };
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(fs::File::create_new(path)?), w, h);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    if portrait {
        let mut rotated = vec![0; NPIXELS];
        for (i, &p) in data.iter().enumerate() {
            rotated[(i % 960) * 540 + 539 - i / 960] = p;
        }
        writer.write_image_data(&rotated)?;
    } else {
        writer.write_image_data(data)?;
    }
    writer.finish()?;
    Ok(())
}

pub(super) fn manifests(root: &Path) -> Result<Vec<(PathBuf, String)>> {
    let info = read(&root.join("Model/renders.json"))?;
    let mut renders = Vec::new();
    for venue in VENUES {
        let dir = root.join("batch").join(venue);
        let hash = digest(&dir.join("complete.json"))?;
        renders.push((dir, hash));
    }
    let mut hashes = renders.iter().map(|(_, s)| s).collect::<Vec<_>>();
    hashes.sort_unstable();
    if json!(hashes) != info["manifests"] || info["plan"] != check::EXPANSION_PLAN {
        return Err("expected exact training captures".into());
    }
    Ok(renders)
}
pub(super) fn summary(
    root: &Path,
    baseline: &Path,
    captures: &[(PathBuf, Value)],
) -> Result<Value> {
    let model = root.join("Model");
    let before = panel(&root.join("Field/v2-paired"), baseline)?;
    let after = panel(&root.join("Field/expanded"), &model)?;
    let phone = paired(&before, &after)?;
    let mut optical = Vec::new();
    for dir in [baseline, &model] {
        let mut scores = read(&dir.join("score.json"))?;
        scores
            .as_object_mut()
            .ok_or("invalid optical score")?
            .retain(|k, _| k.starts_with("sensor/") && k.ends_with("/auto"));
        optical.push(scores);
    }
    if captures.len() != 48 {
        return Err("expected all 48 clips".into());
    }
    let clips = captures
        .iter()
        .map(|(_, row)| {
            let mut info = json!({});
            for key in ["venue", "id", "view", "light", "first_contact_tick"] {
                info[key] = row[key].clone();
            }
            info
        })
        .collect::<Vec<_>>();
    Ok(
        json!({"phone":phone,"attempts":before.score["attempts"],"missing":before.score["unfilmed"],"clips":clips,"optical":optical}),
    )
}
pub fn build(root: &Path, baseline: &Path, out: &Path) -> Result<()> {
    let captures = load_renders(&root.join("Scene"), &manifests(root)?)?;
    let result = summary(root, baseline, &captures)?;
    let dir = tempfile::tempdir_in(
        out.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    if out.try_exists()? {
        return Err("output already exists".into());
    }
    let frames_dir = dir.path().join("frames");
    fs::create_dir(&frames_dir)?;
    for (folder, clip) in captures {
        let data = frames(&folder, &clip)?;
        let stem = string(&clip["file"])?.trim_end_matches(".npz");
        for (i, frame) in data.as_chunks::<NPIXELS>().0.iter().enumerate() {
            save_frame(
                &frames_dir.join(format!("{stem}-{i}.png")),
                frame,
                clip["view"] == "behind",
            )?;
        }
    }
    write(&dir.path().join("summary.json"), &result)?;
    let output = TEMPLATE.replace("__STUDY__", &result.to_string().replace('<', "\\u003c"));
    fs::write(dir.path().join("index.html"), output)?;
    fs::rename(dir.path(), out)?;
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [root, baseline, out] = args else {
        return Err("usage: lead expansion-report STUDY BASELINE OUT".into());
    };
    build(Path::new(root), Path::new(baseline), Path::new(out))
}
