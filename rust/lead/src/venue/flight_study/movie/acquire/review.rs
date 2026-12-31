//! Historical four-venue review. Every Kit request uses the checked native
//! rig and venue-specific swing at its authored time. A complete receipt
//! appears only after every requested frame has been read back.
use super::*;
use crate::venue::{variants::scenes::PAINTS, VIEWS as REVIEW_VIEWS};
use std::time::Instant;
const USAGE:&str="expected omni-swing-capture RELEASE OUT [--venues NAMES...] [--views NAMES...] [--detail] [--probe] [--spp 1..128] (--check-only | --prepare | --from BATCH | --kit-port PORT)";

struct Options<'a> {
    release: &'a Path,
    out: &'a Path,
    venues: Vec<&'a str>,
    views: Vec<&'a str>,
    detail: bool,
    probe: bool,
    spp: u64,
    mode: Mode,
}

impl<'a> Options<'a> {
    fn parse(args: &'a [String]) -> Result<Self> {
        let [release, out, flags @ ..] = args else {
            return Err(USAGE.into());
        };
        let (mut mode, mut spp, mut detail, mut probe) = (None, 12, false, false);
        let (mut venues, mut views) = (None, None);
        let mut it = flags.iter().map(String::as_str).peekable();
        while let Some(flag) = it.next() {
            match flag {
                "--venues" | "--views" => {
                    let values = std::iter::from_fn(|| it.next_if(|arg| !arg.starts_with("--")))
                        .collect::<Vec<_>>();
                    let target = if flag == "--views" {
                        &mut views
                    } else {
                        &mut venues
                    };
                    if values.is_empty()
                        || values.iter().collect::<BTreeSet<_>>().len() != values.len()
                        || target.replace(values).is_some()
                    {
                        return Err("expected unique named selections".into());
                    }
                }
                "--spp" => spp = it.next().ok_or(USAGE)?.parse()?,
                "--detail" => detail = true,
                "--probe" => probe = true,
                _ if mode.is_none() => {
                    mode = Some(match flag {
                        "--check-only" => Mode::Check,
                        "--prepare" => Mode::Prepare,
                        "--kit-port" => Mode::Port(it.next().ok_or(USAGE)?.parse()?),
                        "--from" => Mode::From(it.next().ok_or(USAGE)?.into()),
                        _ => return Err(USAGE.into()),
                    })
                }
                _ => return Err(USAGE.into()),
            }
        }
        let venues = venues.unwrap_or_else(|| PAINTS.map(|p| p.0).to_vec());
        let views = views.unwrap_or_else(|| REVIEW_VIEWS.to_vec());
        if !(1..=128).contains(&spp)
            || venues.iter().any(|k| !VENUES.contains(k))
            || views
                .iter()
                .any(|v| !REVIEW_VIEWS.contains(v) && !matches!(*v, "Detail" | "Follow"))
        {
            return Err(USAGE.into());
        }
        if views.contains(&"Follow") && (views.len() != 1 || detail) {
            return Err("capture Follow separately on its own flight clock".into());
        }
        if (views.contains(&"Detail") || views.contains(&"Follow")) && venues != ["Fairway"] {
            return Err("Detail and Follow require the fairway alone".into());
        }
        Ok(Self {
            release: Path::new(release),
            out: Path::new(out),
            views,
            venues,
            spp,
            detail,
            probe,
            mode: mode.ok_or(USAGE)?,
        })
    }
    fn keys(&self) -> Result<Vec<f64>> {
        if self.views == ["Follow"] {
            let arc = read(&self.release.join("physics.json"))?;
            let keys = check::flight_keys(&arc)?;
            if !self.probe {
                return Ok(keys);
            }
            let strike = keys[0];
            let first = (strike + number(&arc["summary"]["hang_s"])? * number(&arc["fps"])?)
                .round_ties_even();
            return Ok(vec![
                strike,
                strike + 80.,
                ((strike + first) / 2.).floor(),
                first,
                first + 56.,
                *keys.last().unwrap(),
            ]);
        }
        if self.probe {
            return Ok(if self.detail {
                vec![324., 324.5, 325., 326., 332., 372.]
            } else {
                vec![4., 252., 324., 332.]
            });
        }
        Ok(check::ticks(self.detail))
    }
}
fn directory(root: &Path) -> Result<()> {
    fs::create_dir_all(root)?;
    if fs::read_dir(root)?.next().is_some() {
        return Err("expected fresh output directory".into());
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<()> {
    let options = Options::parse(args)?;
    let release = options.release;
    let receipt = check::preflight(release)?;
    let info = read(&release.join("venues.json"))?;
    let keys = options.keys()?;
    let records = keys
        .iter()
        .map(|k| json!({"ticks":[k]}))
        .collect::<Vec<_>>();
    let mut cameras = Vec::new();
    for &name in &options.views {
        let id = name.to_lowercase();
        let sensor = &info["cameras"][&id];
        let size = [
            sensor["width"].as_u64().ok_or("missing camera width")?,
            sensor["height"].as_u64().ok_or("missing camera height")?,
        ];
        if size.contains(&0) {
            return Err("invalid camera".into());
        }
        cameras.push((name, id, size));
    }
    for &venue in &options.venues {
        let src = release.join(venue);
        if !src.join("Swing.usdc").is_file() {
            return Err(format!("missing coupled swing for {venue}").into());
        }
        let stage=tool::usdcat(&src.join("Views.usda"),Some("/World/ShotBall,/World/Behind,/World/Trail,/World/Lead,/World/Detail,/World/Follow,/World/Actor/PlayerIron/Equipment"))?;
        let nodes = crate::local::geometry::prims(&stage)?;
        let ball = nodes
            .iter()
            .find(|p| p.path == "/World/ShotBall")
            .ok_or("missing ball")?;
        if (ball.get("radius")?.parse::<f64>()? - 0.021335).abs() > 1e-8
            || cameras.iter().any(|(view, _, _)| {
                !nodes
                    .iter()
                    .any(|n| n.kind == "Camera" && n.path == format!("/World/{view}"))
            })
        {
            return Err("invalid camera or ball".into());
        }
    }
    let out = options.out;
    if options.mode == Mode::Check {
        println!(
            "{}",
            json!({"scene":receipt,"ticks":keys,"views":options.views,"venues":options.venues})
        );
        return Ok(());
    }
    let (batch_dir, service) = match &options.mode {
        Mode::Check => unreachable!(),
        Mode::Prepare => (out.to_owned(), None),
        Mode::From(path) => (path.clone(), None),
        Mode::Port(port) => {
            let name = out
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("expected named capture directory")?;
            (
                out.with_file_name(format!("{name}.kit")),
                Some(kit::Service::connect(*port)?),
            )
        }
    };
    let prepare = options.mode == Mode::Prepare;
    let make = !matches!(options.mode, Mode::From(_));
    if make {
        directory(&batch_dir)?;
    }
    if !prepare {
        directory(out)?;
    }
    let mut scenes = Vec::new();
    for venue in options.venues {
        let start = Instant::now();
        for (view, id, size) in &cameras {
            let name = format!("{venue}-{view}");
            let mut layer = layer::start(release, venue)?;
            if *view == "Follow" {
                layer = layer.replace(
                    "endTimeCode = 592",
                    &format!("endTimeCode = {}", keys.last().unwrap()),
                );
            }
            writeln!(
                layer,
                "over \"{view}\" {{\ndouble shutter:open = 0\ndouble shutter:close = 0\n}}\n}}"
            )?;
            let plan = json!({"scene":receipt,"venue":venue,"views":[id],"sensor_wh":size,"samples_per_pixel":options.spp,"records":records,"probe":options.probe});
            let batch = passes::Batch::open(&batch_dir.join(&name), make, &layer, plan)?;
            if prepare {
                continue;
            }
            if let Some(service) = &service {
                for request in &batch.requests {
                    service.run(request)?;
                }
            }
            let folder = out.join(name);
            fs::create_dir(&folder)?;
            for (i, &k) in keys.iter().enumerate() {
                let image = batch.frame(id, i, 0)?;
                save_rgb(
                    &folder.join(check::frame_name(k)),
                    image.size(),
                    &image.pixels,
                )?;
            }
        }
        if !prepare {
            let row = json!({"venue":venue,"ticks":keys,"views":options.views,"seconds":start.elapsed().as_secs_f64()});
            write(&out.join(format!("{venue}.json")), &row)?;
            scenes.push(row);
        }
    }
    if !prepare {
        write(
            &out.join("complete.json"),
            &json!({"rig_id":info["rig_id"],"spp":options.spp,"renderer":"PathTracing","fps":30,"probe":options.probe,"scenes":scenes,"scene":receipt}),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(flags: &[&str]) -> Result<Vec<f64>> {
        let args = ["release", "out", "--check-only"]
            .into_iter()
            .chain(flags.iter().copied())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        Options::parse(&args)?.keys()
    }
    #[test]
    fn probe_clocks_and_exclusive_views() -> Result<()> {
        let keys = parse(&[])?;
        assert_eq!(keys.len(), 74);
        for t in parse(&["--probe"])? {
            assert!(keys.contains(&t));
        }
        let detail = parse(&["--detail"])?;
        for t in parse(&["--detail", "--probe"])? {
            assert!(detail.contains(&t));
        }
        for bad in [
            &["--views", "Behind", "Behind"][..],
            &["--venues", "Range", "Home", "--views", "Follow"],
            &["--venues", "Fairway", "--views", "Follow", "--detail"],
            &["--spp", "129"],
            &["--views", "Detail"],
        ] {
            assert!(parse(bad).is_err());
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires LEAD_PACKAGE and native OpenUSD"]
    fn checked_review_passes_reopen_release_without_gpu() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let package = PathBuf::from(std::env::var("LEAD_PACKAGE")?);
        let release = package.join("Release");
        let output = tmp.path().join("review");
        let args = [
            passes::text(&release)?,
            passes::text(&output)?,
            "--prepare",
            "--probe",
            "--views",
            "Follow",
            "--venues",
            "Fairway",
        ]
        .map(str::to_owned);
        run(&args)?;
        let first = read(&output.join("Fairway-Follow/follow-0000-000/request.json"))?;
        assert_eq!(first["render_settings"]["camera"], "/World/Follow");
        assert!(run(&args).is_err());
        Ok(())
    }
}
