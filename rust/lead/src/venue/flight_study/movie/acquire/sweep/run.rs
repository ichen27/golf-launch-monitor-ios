use super::*;

const USAGE:&str="usage: lead sweep-rtx PACKAGE OUTPUT VENUE [--probe] [--groups N] [--size N] [--start INDEX] (--prepare | --check-only | --kit-port PORT | --from BATCH)";

struct Sweep<'a> {
    root: &'a Path,
    venue: &'a str,
    scene: &'a Value,
    turf: String,
    probe: bool,
    anchor: V,
}
impl Sweep<'_> {
    fn batch(&self, dir: &Path, create: bool, take: &Take) -> Result<passes::Batch> {
        let id = string(&take.spec["id"])?;
        let motion = Motion::sweep(
            &self.root.join("Variants"),
            self.venue,
            id,
            self.anchor + V::Z * take.appearance.tee,
        )?;
        let layer = expansion::ViewSet {
            root: self.root,
            venue: self.venue,
            id,
            anchor: self.anchor,
            cameras: &take.cameras,
            level: number(&take.spec["level"])?,
            turf: &self.turf,
        }
        .scene(&motion, Some(&take.appearance))?;
        let receipt = take.receipt(self.scene, &motion, self.probe)?;
        passes::Batch::open(&dir.join(take.name()?), create, &layer, receipt)
    }
}

pub fn run(args: &[String]) -> Result<()> {
    let [root, out, venue, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let (root, out) = (Path::new(root), Path::new(out));
    let (mut probe, mut groups, mut size, mut start) = (false, 1usize, 2usize, 0usize);
    let mut mode = None;
    let mut args = rest.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        match flag {
            "--probe" => probe = true,
            "--groups" => groups = args.next().ok_or(USAGE)?.parse().map_err(|_| USAGE)?,
            "--size" => size = args.next().ok_or(USAGE)?.parse().map_err(|_| USAGE)?,
            "--start" => start = args.next().ok_or(USAGE)?.parse().map_err(|_| USAGE)?,
            _ if mode.is_none() => {
                mode = Some(match flag {
                    "--prepare" => Mode::Prepare,
                    "--check-only" => Mode::Check,
                    "--kit-port" => {
                        Mode::Port(args.next().ok_or(USAGE)?.parse().map_err(|_| USAGE)?)
                    }
                    "--from" => Mode::From(PathBuf::from(args.next().ok_or(USAGE)?)),
                    _ => return Err(USAGE.into()),
                })
            }
            _ => return Err(USAGE.into()),
        }
    }
    let mode = mode.ok_or(USAGE)?;
    let end = start
        .checked_add(groups.checked_mul(size).ok_or(USAGE)?)
        .ok_or(USAGE)?;
    if !VENUES.contains(&venue.as_str()) || end <= start || end > u32::MAX as usize / 4 + 1 {
        return Err(USAGE.into());
    }
    let (signature, plan) = checked(root, false)?;
    let rows = list(&plan["shots"])?;
    let study = Sweep {
        root,
        scene: &plan["scene"],
        venue,
        probe,
        turf: pilot_layer::address(root)?,
        anchor: Stage::open(&root.join("Release"), venue)?.origin,
    };
    if mode == Mode::Check {
        for index in start..end {
            println!("{}", scenario(venue, index, rows)?);
        }
        return Ok(());
    }
    let service = if let Mode::Port(port) = mode {
        Some(kit::Service::connect(port)?)
    } else {
        None
    };
    let create = !matches!(mode, Mode::From(_));
    if !out.try_exists()? {
        fs::create_dir(out)?;
    }
    if !out.is_dir() || out.is_symlink() {
        return Err("expected a direct output directory".into());
    }
    for first in (start..end).step_by(size) {
        let group = format!("{venue}-{first:06}");
        let dest = out.join(&group);
        if dest.try_exists()? {
            return Err(format!("batch already exists: {group}").into());
        }
        let kit_dir = match &mode {
            Mode::Prepare => dest.clone(),
            Mode::From(path) => path.join(&group),
            Mode::Port(_) => out.join(format!("{group}.kit")),
            Mode::Check => unreachable!(),
        };
        if create {
            fs::create_dir(&kit_dir)?;
        }
        let temp = if mode == Mode::Prepare {
            None
        } else {
            Some(tempfile::tempdir_in(out)?)
        };
        let mut clips = Vec::new();
        for index in first..first + size {
            let take = scenario::draw(venue, index, rows)?;
            let mut batch = study.batch(&kit_dir, create, &take)?;
            if let Some(service) = &service {
                for request in &batch.requests {
                    service.run(request)?;
                }
                batch = study.batch(&kit_dir, false, &take)?;
            }
            if let Some(dir) = &temp {
                clips.extend(take.capture(&batch, dir.path())?);
            }
        }
        if let Some(dir) = temp {
            let data = json!({"schema":SCHEMA,"scene":plan["scene"],"expansion_sha256":signature,"probe":probe,"clips":clips,"clock_hz":240,"renderer":"PathTracing","spp":2});
            let path = dir.path().join("complete.json");
            write(&path, &data)?;
            let hash = digest(&path)?;
            if checked(root, false)?.0 != signature {
                return Err("motion family changed while rendering".into());
            }
            fs::rename(dir.path(), dest)?;
            println!("DONE {group} {hash}");
        }
    }
    Ok(())
}
