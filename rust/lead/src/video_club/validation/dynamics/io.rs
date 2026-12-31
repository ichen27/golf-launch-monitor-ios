use super::*;
use crate::npz::{Reader, Writer};

pub(super) fn load(folder: &Path) -> Result<Vec<Frame>> {
    let mut labels = manifest(folder)?;
    labels.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let mut out = vec![];
    let mut clubs = BTreeMap::new();
    for row in &labels {
        let track = stage::read(folder, row)?;
        let asset = format!("{}_{}", text(&row["model"])?, text(&row["hand"])?);
        if !clubs.contains_key(&asset) {
            clubs.insert(asset.clone(), stage::Tool::open(folder, row)?.face);
        }
        let face = clubs[&asset];
        for (key, (center, club)) in track.tool.into_iter().enumerate() {
            let p = track.rig.points[key];
            out.push(Frame {
                id: text(&row["id"])?.into(),
                key,
                top: index(&row["top_key"])?,
                hit: index(&row["impact_key"])?,
                fps: number(&row["fps"])?,
                joints: track.rig.local[key],
                club,
                pos: [p[8], p[12], center + club * face],
            });
        }
    }
    Ok(out)
}
fn pack(m: M) -> [f64; 9] {
    m.transpose().to_cols_array()
}
fn unpack(v: &[f64]) -> Result<M> {
    let m = M::from_cols_slice(v).transpose();
    stage::rigid(m)?;
    Ok(m)
}
pub(super) fn archive(path: &Path) -> Result<Vec<Frame>> {
    let mut input = Reader::open(path)?;
    let ids = input.strings("id")?;
    let n = ids.len();
    let [keys, hit, top] = ["key", "hit", "top"].map(|k| input.integers(k));
    let (keys, hit, top) = (keys?, hit?, top?);
    let fps = input.vector("fps")?;
    let (a, club) = input.float_array("club")?;
    let (b, joints) = input.float_array("joints")?;
    let (c, points) = input.float_array("pos")?;
    if input.strings("names")? != NAMES
        || a != [n, 3, 3]
        || b != [n, 21, 3, 3]
        || c != [n, 3, 3]
        || [keys.len(), hit.len(), top.len(), fps.len()]
            .iter()
            .any(|&v| v != n)
        || points.iter().any(|v| !v.is_finite())
    {
        return Err("comparison mismatch in archive shape or joints".into());
    }
    let mut out = vec![];
    for (i, id) in ids.into_iter().enumerate() {
        let mut local = [M::IDENTITY; 21];
        for (j, x) in local.iter_mut().enumerate() {
            *x = unpack(&joints[9 * (21 * i + j)..])?;
        }
        out.push(Frame {
            id,
            key: keys[i].try_into().map_err(error)?,
            hit: hit[i].try_into().map_err(error)?,
            top: top[i].try_into().map_err(error)?,
            fps: fps[i],
            club: unpack(&club[i * 9..])?,
            joints: local,
            pos: from_fn(|j| V::from_slice(&points[9 * i + 3 * j..])),
        });
    }
    Ok(out)
}

pub(super) fn save(stem: &Path, rows: &[Frame], s: &[Step]) -> Result<()> {
    let n = rows.len();
    let mut a = Writer::create(&stem.with_extension("npz"))?;
    a.strings("names", &NAMES.map(str::to_owned))?;
    a.strings("id", &rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>())?;
    for (j, k) in ["key", "hit", "top"].into_iter().enumerate() {
        a.integers(
            k,
            &rows
                .iter()
                .map(|r| [r.key, r.hit, r.top][j] as i64)
                .collect::<Vec<_>>(),
        )?;
    }
    a.floats("fps", &rows.iter().map(|r| r.fps).collect::<Vec<_>>())?;
    a.float_array(
        "joints",
        &[n, 21, 3, 3],
        &rows
            .iter()
            .flat_map(|r| r.joints.into_iter().flat_map(pack))
            .collect::<Vec<_>>(),
    )?;
    a.float_array(
        "club",
        &[n, 3, 3],
        &rows.iter().flat_map(|r| pack(r.club)).collect::<Vec<_>>(),
    )?;
    a.float_array(
        "pos",
        &[n, 3, 3],
        &rows
            .iter()
            .flat_map(|r| r.pos.iter().flat_map(|p| p.to_array()))
            .collect::<Vec<_>>(),
    )?;
    a.finish()?;
    let mut file = csv::Writer::from_path(stem.with_extension("csv")).map_err(error)?;
    let mut header: Vec<_> = [
        "id",
        "key",
        "impact_key",
        "top_key",
        "away",
        "flags",
        "peak_joint",
        "flip_joints",
        "signed_roll_deg",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    for (j, name) in METRICS.iter().enumerate() {
        header.push(format!("{name}_{}", if j < 4 { "deg" } else { "mm" }));
    }
    for name in ["left", "right", "face"] {
        for axis in ["x", "y", "z"] {
            header.push(format!("{name}_{axis}_m"));
        }
    }
    header.extend(NAMES.map(|k| format!("{k}_deg")));
    file.write_record(header).map_err(error)?;
    for (r, v) in rows.iter().zip(s) {
        let labels = |names: &[&str], flags: &[bool]| {
            names
                .iter()
                .zip(flags)
                .filter_map(|(&k, &yes)| yes.then_some(k))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let peak = (0..21)
            .min_by(|&a, &b| v.joint[b].total_cmp(&v.joint[a]))
            .unwrap();
        let mut line = vec![
            r.id.clone(),
            r.key.to_string(),
            r.hit.to_string(),
            r.top.to_string(),
            u8::from(r.away()).to_string(),
            labels(&FLAGS, &v.flags),
            if r.key == 0 {
                String::new()
            } else {
                NAMES[peak].into()
            },
            labels(&NAMES, &v.flip),
            format!("{:.4}", v.twist),
        ];
        line.extend(v.values.map(|x| format!("{x:.4}")));
        line.extend(
            r.pos
                .iter()
                .flat_map(|v| v.to_array().map(|x| format!("{x:.7}"))),
        );
        line.extend(v.joint.map(|x| format!("{x:.4}")));
        file.write_record(line).map_err(error)?;
    }
    file.flush().map_err(error)
}
