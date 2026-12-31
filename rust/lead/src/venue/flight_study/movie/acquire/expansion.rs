//! Four enrolled delivery variants in the original sensor frame. The
//! reference divot is held at address for every non-reference motion.
use super::*;
use crate::{
    npz::Writer,
    pilot::layer as pilot_layer,
    venue::flight_study::{
        digest,
        expansion::{self, Motion, IDS},
        optics,
    },
};

const USAGE:&str="usage: lead expansion-rtx PACKAGE OUTPUT [--venues VENUE...] [--probe] (--check-only | --prepare | --from BATCH | --kit-port PORT)";
pub(super) const SENSOR: [usize; 2] = [960, 540];

pub(super) struct ViewSet<'a> {
    pub(super) root: &'a Path,
    pub(super) venue: &'a str,
    pub(super) id: &'a str,
    pub(super) anchor: V,
    pub(super) cameras: &'a Value,
    pub(super) level: f64,
    pub(super) turf: &'a str,
}

pub(super) fn clock(probe: bool) -> Vec<i32> {
    if probe {
        vec![-2, 0, 2, 6, 12, 22]
    } else {
        optics::CLOCK.collect()
    }
}

struct Study<'a> {
    root: &'a Path,
    plan: Value,
    cameras: Value,
    turf: String,
    ticks: Vec<i32>,
    probe: bool,
}
impl<'a> Study<'a> {
    fn checked(root: &'a Path, probe: bool) -> Result<Self> {
        let (plan, cameras) = expansion::inputs(root)?;
        let turf = pilot_layer::address(root)?;
        let ticks = clock(probe);
        Ok(Self {
            root,
            plan,
            cameras,
            turf,
            ticks,
            probe,
        })
    }
}
impl ViewSet<'_> {
    pub(super) fn scene(
        &self,
        motion: &Motion,
        extras: Option<&sweep::Appearance>,
    ) -> Result<String> {
        self.custom_scene(motion, extras, [0.96; 3], &VIEWS)
    }
    pub(super) fn custom_scene(
        &self,
        motion: &Motion,
        extras: Option<&sweep::Appearance>,
        [r, g, b]: [f64; 3],
        views: &[&str],
    ) -> Result<String> {
        let (venue, id, anchor) = (self.venue, self.id, self.anchor);
        let mut out = layer::start(&self.root.join("Release"), venue)?;
        let src = self
            .root
            .join("Variants")
            .join(format!("{id}.usdc"))
            .canonicalize()?;
        let path = passes::text(&src)?;
        writeln!(
            out,
            r#"over "Actor" {{
over "PlayerIron" {{"#
        )?;
        if extras.is_some_and(|a| a.stationary) {
            out.push_str("double3 xformOp:translate = (0, 0, -0.21)\nuniform token[] xformOpOrder = [\"xformOp:transform\",\"xformOp:translate\"]\n");
        }
        writeln!(out, r#"over "Golfer" (references = @{path}@</Golfer>) {{"#)?;
        if let Some(a) = extras {
            a.wardrobe(&mut out)?;
        }
        writeln!(
            out,
            r#"}}
over "Equipment" (references = @{path}@</Equipment>) {{}}
}}
}}
over "BallPaint" {{
over "Surface" {{
color3f inputs:diffuseColor = ({r}, {g}, {b})
}}
}}"#
        )?;
        if let Some(a) = extras {
            a.props(&mut out, anchor)?;
        }
        pilot_layer::venue(&mut out, venue, self.level, self.turf)?;
        for &view in views {
            let mut camera = self.cameras[view].clone();
            if camera["width"] != 960 || camera["height"] != 540 {
                return Err("wrong expansion camera size".into());
            }
            camera["width"] = json!(1920);
            camera["height"] = json!(1080);
            camera["focal"] = json!(2. * number(&camera["focal"])?);
            layer::camera(&mut out, view, &camera, anchor)?;
        }
        let mut keys = (320..=349)
            .map(|t| (t as f64, motion.at(t as f64).to_array()))
            .collect::<Vec<_>>();
        if extras.is_some_and(|a| a.stationary) {
            keys = vec![
                (320., motion.at(324.).to_array()),
                (349., motion.at(324.).to_array()),
            ];
        } else if let Some(room) = &motion.room {
            keys = keyed_centers(room)?
                .into_iter()
                .filter(|p| (320.0..=349.0).contains(&p.0))
                .collect();
        }
        layer::path(&mut out, &keys)?;
        out.push_str("}\n");
        Ok(out)
    }
}
impl Study<'_> {
    fn batch(
        &self,
        root: &Path,
        make: bool,
        venue: &str,
        id: &str,
        anchor: V,
    ) -> Result<passes::Batch> {
        let motion = Motion::open(&self.root.join("Variants"), venue, id, anchor)?;
        let level = match expansion::lighting(id, venue)? {
            "day" => 1.,
            "dim" => 0.25,
            "dark" => 0.0625,
            _ => return Err("invalid light".into()),
        };
        let layer = ViewSet {
            root: self.root,
            venue,
            id,
            anchor,
            level,
            cameras: &self.cameras,
            turf: &self.turf,
        }
        .scene(&motion, None)?;
        let weights = local::schedule(540, 0.001, 0., 3)?;
        let records = self
            .ticks
            .iter()
            .map(|&t| {
                let mid = 324. + t as f64;
                let ticks = weights
                    .iter()
                    .map(|b| mid + 240. * b.offset)
                    .collect::<Vec<_>>();
                json!({"ticks":ticks,"center_m":motion.center(mid).to_array()})
            })
            .collect::<Vec<_>>();
        let receipt = json!({"scene":self.plan["scene"],"venue":venue,"id":id,"probe":self.probe,"first_contact_tick":motion.contact,
            "views":VIEWS,"samples_per_pixel":2,"sensor_wh":SENSOR,"records":records});
        passes::Batch::open(&root.join(format!("{venue}-{id}")), make, &layer, receipt)
    }
    fn capture(&self, batch: &passes::Batch, dir: &Path, shot: &Value) -> Result<Vec<Value>> {
        let venue = string(&batch.receipt["venue"])?;
        let id = string(&shot["id"])?;
        let centers = list(&batch.receipt["records"])?
            .iter()
            .map(|r| &r["center_m"])
            .collect::<Vec<_>>();
        let mut clips = Vec::new();
        let bins = local::schedule(540, 0.001, 0., 3)?;
        for view in VIEWS {
            let name = format!("{venue}-{id}-{view}");
            let mut luma = Vec::with_capacity(self.ticks.len() * optics::NPIXELS);
            for (i, t) in self.ticks.iter().enumerate() {
                let total = expose(batch, view, i, &bins)?;
                let rgb = total.into_iter().map(local::integrated);
                if self.probe {
                    save_rgb(
                        &dir.join(format!("{name}-{t}.png")),
                        SENSOR,
                        &rgb.collect::<Vec<_>>(),
                    )?;
                } else {
                    luma.extend(rgb.map(|[r, g, b]| {
                        (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32).round_ties_even()
                            as u8
                    }));
                }
            }
            if !self.probe {
                let file = format!("{name}.npz");
                let path = dir.join(&file);
                let mut output = Writer::create(&path)?;
                output.bytes("frames", &[27, 540, 960], &luma)?;
                output.finish()?;
                let clip = json!({"id":id,"club":shot["club"],"venue":venue,"light":expansion::lighting(id,venue)?,
                    "view":view,"file":file,"sha256":digest(&path)?,"camera":self.cameras[view],"centers_m":centers,
                    "first_contact_tick":batch.receipt["first_contact_tick"]});
                if expansion::frames(dir, &clip)? != luma {
                    return Err("changed sensor data".into());
                }
                clips.push(clip);
            }
        }
        Ok(clips)
    }
}
pub(super) fn expose(
    batch: &passes::Batch,
    view: &str,
    i: usize,
    bins: &[local::Bin],
) -> Result<Vec<[f32; 3]>> {
    let mut total = vec![[0f32; 3]; optics::NPIXELS];
    for (k, bin) in bins.iter().enumerate() {
        let frame = batch.frame(view, i, k)?;
        if spread(&frame) < 2. {
            return Err("uniform RTX buffer".into());
        }
        local::accumulate(&mut total, &frame.pixels, &bin.weights)?;
    }
    Ok(total)
}
fn spread(frame: &Frame) -> f64 {
    let (mut n, mut sum, mut ss) = (0., 0., 0.);
    for row in frame.pixels.chunks_exact(frame.width).step_by(16) {
        for p in row.iter().step_by(16) {
            for &v in p {
                n += 1.;
                sum += v as f64;
                ss += (v as f64).powi(2);
            }
        }
    }
    (ss / n - (sum / n).powi(2)).max(0.).sqrt()
}

pub fn run(args: &[String]) -> Result<()> {
    let [source, out, rest @ ..] = args else {
        return Err(USAGE.into());
    };
    let mut args = rest.iter().map(String::as_str).peekable();
    let mut probe = false;
    let mut venues = Vec::new();
    let mut mode = None;
    while let Some(flag) = args.next() {
        match flag {
            "--probe" => probe = true,
            "--venues" => {
                while args.peek().is_some_and(|s| !s.starts_with("--")) {
                    venues.push(args.next().unwrap());
                }
                if venues.is_empty() {
                    return Err(USAGE.into());
                }
            }
            _ if mode.is_none() => {
                mode = Some(match flag {
                    "--check-only" => Mode::Check,
                    "--prepare" => Mode::Prepare,
                    "--from" => Mode::From(args.next().ok_or(USAGE)?.into()),
                    "--kit-port" => Mode::Port(args.next().ok_or(USAGE)?.parse()?),
                    _ => return Err(USAGE.into()),
                })
            }
            _ => return Err(USAGE.into()),
        }
    }
    if venues.is_empty() {
        venues.extend(VENUES);
    }
    if venues.iter().any(|v| !VENUES.contains(v))
        || venues.iter().collect::<BTreeSet<_>>().len() != venues.len()
    {
        return Err(USAGE.into());
    }
    let mode = mode.ok_or(USAGE)?;
    let study = Study::checked(Path::new(source), probe)?;
    let out = Path::new(out);
    if mode == Mode::Check {
        println!(
            "{}",
            json!({"scene":study.plan["scene"],"venues":venues,"motions":IDS,"frames":study.ticks.len()})
        );
        return Ok(());
    }
    if out.try_exists()? {
        return Err("output already exists".into());
    }
    let (root, service) = match &mode {
        Mode::Prepare => (out.to_path_buf(), None),
        Mode::From(path) => (path.clone(), None),
        Mode::Port(port) => {
            let name = out
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("expected named directory")?;
            (
                out.with_file_name(format!("{name}.kit")),
                Some(kit::Service::connect(*port)?),
            )
        }
        Mode::Check => unreachable!(),
    };
    let create = !matches!(mode, Mode::From(_));
    if create {
        fs::create_dir(&root)?;
    }
    let temp = if mode == Mode::Prepare {
        None
    } else {
        Some(tempfile::tempdir_in(
            out.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?)
    };
    for venue in venues {
        let anchor = Stage::open(&study.root.join("Release"), venue)?.origin;
        let site = temp.as_ref().map(|d| d.path().join(venue));
        if let Some(path) = &site {
            fs::create_dir(path)?;
        }
        let mut clips = Vec::new();
        for shot in list(&study.plan["shots"])? {
            let id = string(&shot["id"])?;
            let mut batch = study.batch(&root, create, venue, id, anchor)?;
            if let Some(service) = &service {
                for request in &batch.requests {
                    service.run(request)?;
                }
                batch = study.batch(&root, false, venue, id, anchor)?;
            }
            if let Some(dir) = &site {
                clips.extend(study.capture(&batch, dir, shot)?);
            }
        }
        if let Some(dir) = site {
            let manifest = json!({"schema":"dimple-rtx-expansion-v1","scene":study.plan["scene"],"expansion_sha256":check::EXPANSION_PLAN,
                "probe":probe,"clips":clips,"renderer":"PathTracing","spp":2,"shutter_samples":3,"exposure_s":0.001,"clock_hz":240,"readout_s":0.});
            let path = dir.join("complete.json");
            write(&path, &manifest)?;
            println!("DONE {venue} {}", digest(&path)?);
        }
    }
    if let Some(dir) = temp {
        if expansion::inputs(study.root)?.0 != study.plan {
            return Err("scene changed while rendering".into());
        }
        fs::rename(dir.path(), out)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probe_and_complete_manifests_stay_separate() {
        assert!(run(&[
            "package".into(),
            "out".into(),
            "--venues".into(),
            "Bay".into(),
            "Bay".into(),
            "--prepare".into()
        ])
        .is_err());
        let mut image = Frame::blank([64, 64], [15; 3]);
        assert_eq!(spread(&image), 0.);
        image.pixels[0] = [255; 3];
        assert!(spread(&image) > 2.);
    }
    #[test]
    #[ignore = "requires LEAD_PACKAGE, private expansion and native OpenUSD"]
    fn approved_kit_layers_match_enrolled_delivery_and_shutter() -> Result<()> {
        let root =
            PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap()).join("../../Expansion/Scene");
        let study = Study::checked(&root, false)?;
        let tmp = tempfile::tempdir()?;
        for (venue, id) in VENUES.into_iter().zip(IDS) {
            let anchor = Stage::open(&root.join("Release"), venue)?.origin;
            let batch = study.batch(tmp.path(), true, venue, id, anchor)?;
            assert_eq!(batch.requests.len(), 9);
            assert_eq!(batch.requests[0]["render_settings"]["end_frame"], 27);
            let layer = tmp.path().join(format!("{venue}-{id}/camera.usda"));
            let ball = tool::usdcat(&layer, Some("/World/ShotBall"))?;
            let path = tool::channel::<3>(&ball, "translate")?;
            let motion = Motion::open(&root.join("Variants"), venue, id, anchor)?;
            for row in list(&batch.receipt["records"])? {
                for tick in list(&row["ticks"])? {
                    let t = number(tick)?;
                    assert!(
                        interpolate(&path, t).abs_diff_eq(motion.at(t), 1e-8),
                        "{venue} {id} {t}"
                    );
                }
            }
            let equipment = tool::usdcat(&layer, Some("/World/Actor/PlayerIron/Equipment"))?;
            let source = tool::usdcat(
                &root.join("Variants").join(format!("{id}.usdc")),
                Some("/Equipment"),
            )?;
            let keys = |s: &str| {
                tool::channel::<3>(
                    s.split_once("def Xform \"Equipment\"").unwrap().1,
                    "translate",
                )
            };
            assert_eq!(keys(&equipment)?, keys(&source)?);
        }
        Ok(())
    }
}
