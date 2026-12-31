use super::*;
const USAGE:&str="expected lead-rtx PACKAGE OUTPUT VENUE [--probe] [--rgb] [--dense-shutter] [--start I --size N --groups G | --indices LIST] (--prepare | --check-only | --from BATCH | --kit-port PORT)";
struct Study<'a> {
    root: &'a Path,
    venue: &'a str,
    plan: &'a Value,
    turf: String,
    anchor: V,
    probe: bool,
    color: bool,
    dense: bool,
}
struct Prepared {
    clip: Value,
    label: String,
    layer: String,
    receipt: Value,
    bins: Vec<local::Bin>,
    ticks: Vec<i32>,
}
impl Study<'_> {
    fn prepare(&self, index: usize) -> Result<Prepared> {
        let rows = list(&self.plan["shots"])?;
        let mut clip = scenario(self.venue, index, rows, self.dense)?;
        let row = rows
            .iter()
            .find(|v| v["id"] == clip["id"])
            .ok_or("missing shot")?;
        let id = string(&row["id"])?;
        let seed = clip["seed"].as_u64().ok_or("missing seed")?;
        let label = format!("{}-{id}-take{seed:06}-lead", self.venue);
        let tee = number(&row["tee_m"])?;
        let extras = Appearance {
            stationary: clip["stationary"] == true,
            tee,
            outfit: Some(number(&clip["outfit"])? as usize),
            clutter: number(&clip["clutter"])? as usize,
        };
        let motion = Motion::sweep(
            &self.root.join("Variants"),
            self.venue,
            id,
            self.anchor + tee * V::Z,
        )?;
        let color = audit::COLORS
            .iter()
            .position(|&n| clip["ball_color"] == n)
            .ok_or("unknown paint")?;
        let layer = expansion::ViewSet {
            root: self.root,
            venue: self.venue,
            id,
            anchor: self.anchor,
            cameras: &json!({"lead":clip["camera"]}),
            level: number(&clip["level"])?,
            turf: &self.turf,
        }
        .custom_scene(&motion, Some(&extras), PAINT[color], &["lead"])?;
        let ticks = if self.probe {
            PROBE.to_vec()
        } else {
            ultrawide::ticks().to_vec()
        };
        let labels = annotations(self.root, &clip, &motion, self.anchor, &ticks)?;
        clip.as_object_mut()
            .unwrap()
            .extend(labels.as_object().unwrap().clone());
        clip["ticks"] = json!(ticks);
        clip["delivery"] = row["delivery"].clone();
        clip["launch"] = if extras.stationary {
            Value::Null
        } else {
            row["launch"].clone()
        };
        let phase = number(&clip["impact_tick"])?;
        clip["first_contact_tick"] = json!(motion
            .contact
            .filter(|_| !extras.stationary)
            .map(|tick| tick + phase));
        clip["file"] = if self.probe {
            Value::Null
        } else {
            json!(format!("{label}.npz"))
        };
        clip["sha256"] = Value::Null;
        clip["chroma_format"] = if self.color && !self.probe {
            json!("bt601-full-centered-420")
        } else {
            Value::Null
        };
        if !self.probe {
            audit::check_geometry(&clip)?;
        }
        let bins = local::schedule(
            540,
            number(&clip["exposure_s"])?,
            number(&clip["readout_s"])?,
            number(&clip["shutter_samples"])? as usize,
        )?;
        let records = ticks
            .iter()
            .map(|&t| {
                let mid = 324. + t as f64 - phase;
                json!({"ticks":bins.iter().map(|b|mid+240.*b.offset).collect::<Vec<_>>()})
            })
            .collect::<Vec<_>>();
        let receipt = json!({"scene":self.plan["scene"],"clip":clip,"views":["lead"],"probe":self.probe,"sensor_wh":expansion::SENSOR,"samples_per_pixel":2,"records":records});
        Ok(Prepared {
            clip,
            label,
            layer,
            receipt,
            bins,
            ticks,
        })
    }
}
impl Prepared {
    fn batch(&self, dir: &Path, create: bool) -> Result<passes::Batch> {
        passes::Batch::open(
            &dir.join(&self.label),
            create,
            &self.layer,
            self.receipt.clone(),
        )
    }
    fn capture(mut self, dir: &Path, batch: &passes::Batch) -> Result<Value> {
        let seed = u32::try_from(self.clip["seed"].as_u64().ok_or("invalid seed")?)?;
        let mut y = Vec::new();
        let mut uv = Vec::new();
        for (i, &t) in self.ticks.iter().enumerate() {
            let total = expansion::expose(batch, "lead", i, &self.bins)?;
            if self.receipt["probe"] == true {
                let pixels = total.into_iter().map(local::integrated).collect::<Vec<_>>();
                save_rgb(
                    &dir.join(format!("{}-{t}.png", self.label)),
                    expansion::SENSOR,
                    &pixels,
                )?;
            } else {
                y.extend(local::sensor_codes(
                    &total,
                    [seed, 2, (t + 12) as u32, 722],
                    number(&self.clip["read_noise"])?,
                    number(&self.clip["shot_noise"])?,
                ));
                if !self.clip["chroma_format"].is_null() {
                    let pixels = total.into_iter().map(local::integrated).collect::<Vec<_>>();
                    uv.extend(chroma(&pixels, 960)?);
                }
            }
        }
        if !y.is_empty() {
            let path = dir.join(string(&self.clip["file"])?);
            let mut archive = Writer::create(&path)?;
            archive.bytes("frames", &[self.ticks.len(), 540, 960], &y)?;
            if !uv.is_empty() {
                archive.bytes("chroma", &[self.ticks.len(), 270, 480, 2], &uv)?;
            }
            archive.finish()?;
            self.clip["sha256"] = json!(digest(&path)?);
        }
        Ok(self.clip)
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let [root, out, venue, flags @ ..] = args else {
        return Err(USAGE.into());
    };
    let (root, out) = (Path::new(root), Path::new(out));
    let (mut probe, mut dense, mut color) = (false, false, false);
    let (mut indices, mut start, mut size, mut groups, mut mode) = (None, 0, None, 1, None);
    let mut it = flags.iter().map(String::as_str);
    while let Some(flag) = it.next() {
        match flag {
            "--probe" => probe = true,
            "--dense-shutter" => dense = true,
            "--rgb" => color = true,
            "--indices" => indices = Some(it.next().ok_or(USAGE)?),
            "--start" => start = it.next().ok_or(USAGE)?.parse()?,
            "--size" => size = Some(it.next().ok_or(USAGE)?.parse()?),
            "--groups" => groups = it.next().ok_or(USAGE)?.parse()?,
            _ if mode.is_none() => {
                mode = Some(match flag {
                    "--check-only" => Mode::Check,
                    "--prepare" => Mode::Prepare,
                    "--kit-port" => Mode::Port(it.next().ok_or(USAGE)?.parse()?),
                    "--from" => Mode::From(PathBuf::from(it.next().ok_or(USAGE)?)),
                    _ => return Err(USAGE.into()),
                })
            }
            _ => return Err(USAGE.into()),
        }
    }
    let mode = mode.ok_or(USAGE)?;
    if !VENUES.contains(&venue.as_str()) {
        return Err(USAGE.into());
    }
    face_table()?;
    let (hash, plan) = checked(root, true)?;
    let blocks = batches(&hash, indices, start, size, groups)?;
    if mode == Mode::Check {
        for i in blocks.into_iter().flatten() {
            println!("{}", scenario(venue, i, list(&plan["shots"])?, dense)?);
        }
        return Ok(());
    }
    let study = Study {
        root,
        venue,
        plan: &plan,
        turf: pilot_layer::address(root)?,
        anchor: Stage::open(&root.join("Release"), venue)?.origin,
        probe,
        color,
        dense,
    };
    let service = if let Mode::Port(port) = mode {
        Some(kit::Service::connect(port)?)
    } else {
        None
    };
    let create = !matches!(mode, Mode::From(_));
    fs::create_dir_all(out)?;
    if out.is_symlink() || !out.is_dir() {
        return Err("expected direct output directory".into());
    }
    for r in &blocks {
        let dest = out.join(format!("{venue}-{:06}", r.start));
        if dest.try_exists()? || dest.is_symlink() {
            return Err("batch already exists".into());
        }
    }
    for block in blocks {
        let group = format!("{venue}-{:06}", block.start);
        let dest = out.join(&group);
        let kit = match &mode {
            Mode::Prepare => dest.clone(),
            Mode::Port(_) => out.join(format!("{group}.kit")),
            Mode::From(path) => path.join(&group),
            Mode::Check => unreachable!(),
        };
        if create {
            fs::create_dir(&kit)?;
        }
        let folder = if mode == Mode::Prepare {
            None
        } else {
            Some(tempfile::tempdir_in(out)?)
        };
        let mut clips = Vec::new();
        for i in block {
            let prepared = study.prepare(i)?;
            let mut batch = prepared.batch(&kit, create)?;
            if let Some(service) = &service {
                for request in &batch.requests {
                    service.run(request)?;
                }
                batch = prepared.batch(&kit, false)?;
            }
            if let Some(dir) = &folder {
                clips.push(prepared.capture(dir.path(), &batch)?);
            }
        }
        if let Some(dir) = folder {
            let data = json!({"schema":ultrawide::SOURCE,"scene":plan["scene"],"expansion_sha256":hash,"face_sha256":check::LEAD_FACE_HASH,"probe":probe,"clips":clips,"clock_hz":240,"renderer":"PathTracing","spp":2});
            for name in ["manifest.json", "complete.json"] {
                write(&dir.path().join(name), &data)?;
            }
            if checked(root, true)?.0 != hash {
                return Err("motion family changed while rendering".into());
            }
            fs::rename(dir.path(), &dest)?;
            println!("DONE {group} {}", digest(&dest.join("complete.json"))?);
        }
    }
    Ok(())
}
