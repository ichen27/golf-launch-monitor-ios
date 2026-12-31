//! Offline reproduction of the retired low-light experiment. Both arms
//! learn on generated patches only. Separate synthetic windows calibrate
//! the velocity fit. Coupled reference images enter only after freezing.
use super::{
    digest, fs, geometry, inventory, io, json,
    optics::{self, Camera, Candidates, Example, Offer, Sensor},
    splits, string, velocity, write, Path, Result, Value, Write, ARMS, DETECTOR, VIEWS,
};
use crate::{
    impact::contact::forest::{ForestSpec, Regression},
    venue::{
        check,
        reference::{self, Reference},
    },
};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Serialize)]
struct Arm {
    classifier: Regression<1>,
    refiner: Regression<3>,
    counts: Value,
}

impl Arm {
    fn fit(rows: &[Example]) -> Result<Self> {
        let (x, class): (Vec<_>, Vec<_>) =
            rows.iter().map(|&(x, y)| (x, (y.is_some(), 1.))).unzip();
        let (positive, offsets): (Vec<_>, Vec<_>) =
            rows.iter().filter_map(|&(x, y)| Some((x, y?))).unzip();
        let n = positive.len();
        if n.min(rows.len() - n) < 50 {
            return Err("need 50 moving disks and 50 negatives per exposure arm".into());
        }
        let mut spec = ForestSpec {
            size: 48,
            seed: 73,
            leaf_size: 4,
            depth: 15,
            candidates: 17_usize.isqrt(),
        };
        let classifier = spec.classify(&x, &class)?;
        spec.candidates = 17;
        Ok(Self {
            classifier,
            refiner: spec.fit(&positive, &offsets)?,
            counts: json!({"candidates":rows.len(),"disks":n}),
        })
    }

    fn detect(&self, pixels: &Candidates) -> Result<Vec<[f64; 5]>> {
        let offers = pixels
            .iter()
            .map(|(tick, item)| {
                Ok(Offer {
                    tick: *tick,
                    center: item.pixel,
                    diameter: item.diameter,
                    probability: self.classifier.predict(&item.features)?[0],
                    correction: self.refiner.predict(&item.features)?,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(optics::observe(&offers))
    }
}

#[derive(Serialize)]
struct Detectors {
    day: Arm,
    mixed: Arm,
}

struct ExampleRequest {
    request: Value,
    label: Value,
}

impl Detectors {
    fn fit(train: &[Value]) -> Result<Self> {
        if !inventory()
            .iter()
            .filter(|row| row["split"] == "train")
            .eq(train)
        {
            return Err("unrecognized optical training inventory".into());
        }
        let groups = optics::optical_groups(DETECTOR)?;
        Ok(Self {
            day: Arm::fit(&groups.day)?,
            mixed: Arm::fit(&groups.mixed)?,
        })
    }

    fn requests(
        &self,
        row: &Value,
        camera: &Camera,
        (pixels, selected): (Candidates, &str),
        truth: Value,
    ) -> Result<Vec<ExampleRequest>> {
        let day = self.day.detect(&pixels)?;
        let mixed = self.mixed.detect(&pixels)?;
        let auto = match selected {
            "day" => &day,
            "mixed" => &mixed,
            _ => return Err("invalid exposure arm".into()),
        };
        let n = auto.partition_point(|r| r[0] <= 16. / 240.);
        let mut items = Vec::new();
        for (arm, points) in ARMS
            .into_iter()
            .zip([&day[..], &mixed[..], auto, &auto[..n]])
        {
            if row["split"] == "train" && arm != "auto" {
                continue;
            }
            let token = format!(
                "{}-{}-{}-{arm}",
                string(&row["event_id"])?,
                string(&row["view"])?,
                string(&row["variant"])?
            );
            let request = camera.mount(&token, points)?;
            let mut label = row.clone();
            label["arm"] = json!(arm);
            label["selected"] = json!(selected);
            for field in ["positions", "velocity", "camera", "control"] {
                label[field] = truth[field].clone();
            }
            items.push(ExampleRequest { request, label });
        }
        Ok(items)
    }

    fn variant(&self, row: &Value, development: Option<&Reference>) -> Result<Vec<ExampleRequest>> {
        let seed: u32 = serde_json::from_value(row["seed"].clone())?;
        let view = string(&row["view"])?;
        let light = string(&row["variant"])?;
        if row["dataset"] == "divot" {
            let reference = development.ok_or("reference data cannot be used for fitting")?;
            let image = reference.views.get(view).ok_or("missing coupled camera")?;
            let camera = Camera::read(&image.camera)?;
            let (frames, extra) = image.luma.as_chunks::<{ optics::NPIXELS }>();
            if !extra.is_empty() {
                return Err("partial reference exposure".into());
            }
            let frames = frames.iter();
            let detections = if light == "original" {
                optics::candidates(&camera, &image.ticks, frames)?
            } else {
                let index = VIEWS
                    .iter()
                    .position(|&name| name == view)
                    .ok_or("unknown view")?;
                let mut sensor = Sensor::new(seed, index, light)?;
                optics::candidates(&camera, &image.ticks, frames.map(|f| sensor.apply(f)))?
            };
            let truth = json!({"camera":image.camera,"positions":reference.positions_m.map(|v|v.to_array()),
                "velocity":reference.velocity_mps.to_array(),"control":false});
            return self.requests(row, &camera, detections, truth);
        }
        let control = row["dataset"] == "sensor" && seed.is_multiple_of(5);
        let mut burst = optics::burst(seed, view, light, control)?;
        let ticks = optics::CLOCK.collect::<Vec<_>>();
        let Camera { eye, matrix, focal } = burst.sample.camera;
        let camera = Camera { eye, matrix, focal };
        let detections = optics::candidates(&camera, &ticks, &mut burst)?;
        let truth = json!({"camera":{"eye":eye.to_array(),"matrix":matrix.transpose().to_cols_array_2d(),
             "focal":focal,"width":960,"height":540},"positions":burst.sample.shutter.map(|s|s[2].to_array()),
             "velocity":burst.sample.velocity.to_array(),"control":control});
        self.requests(row, &camera, detections, truth)
    }

    fn measure<'a>(
        &self,
        rows: impl Iterator<Item = &'a Value>,
        binary: &Path,
        dev: Option<&Reference>,
    ) -> Result<Vec<(ExampleRequest, Value)>> {
        let mut examples = vec![];
        for row in rows {
            examples.extend(self.variant(row, dev)?);
        }
        let requests = examples
            .iter()
            .map(|v| v.request.clone())
            .collect::<Vec<_>>();
        let outputs = geometry(binary, &requests)?;
        Ok(examples.into_iter().zip(outputs).collect())
    }
}

fn predictions(
    out: &Path,
    results: Vec<(ExampleRequest, Value)>,
    correction: &Value,
) -> Result<()> {
    let mut rows = Vec::with_capacity(results.len());
    let mut labels = Vec::with_capacity(results.len());
    for (input, native) in results {
        let mut label = input.label;
        let request = input.request;
        let corrected = if string(&request["id"])?.ends_with("-auto") {
            velocity::predict(correction, &request, &native)?.map(|v| v.to_array())
        } else {
            None
        };
        label["id"] = request["id"].clone();
        rows.push(json!({"input":request,"native":native,"corrected":corrected}));
        labels.push(label);
    }
    let path = out.join("predictions.jsonl");
    splits::save(&path, &rows)?;
    write(
        &out.join("predictions.json"),
        &json!({"sha256":digest(&path)?,"count":rows.len()}),
    )?;
    splits::save(&out.join("labels.jsonl"), &labels)
}

fn sources() -> Value {
    let mut sources = json!({});
    macro_rules! pin {
        ($($path:literal),+) => { $(
            sources[$path] = json!(format!("{:x}", Sha256::digest(include_bytes!($path))));
        )+ }
    }
    pin!(
        "archive.rs",
        "../flight_study.rs",
        "optics.rs",
        "optics/proposal.rs",
        "optics/raster.rs",
        "../reference.rs",
        "velocity.rs",
        "../../impact/contact/forest.rs"
    );
    sources
}

/// Reproduce only the historical, fixed development experiment. The library
/// accepts no training images or user-defined splits. Output is intentionally
/// a new offline Rust forest archive, never a detector for the app.
pub fn reproduce_archived(scenes: &Path, frames: &Path, binary: &Path, out: &Path) -> Result<()> {
    let rows = inventory();
    let audit = splits::check(
        &rows,
        &splits::Options {
            three_views: true,
            ..Default::default()
        },
    )?;
    let release = check::preflight(scenes)?;
    let bridge = digest(binary)?;
    fs::create_dir(out)?;
    write(&out.join("split.json"), &audit)?;
    splits::save(&out.join("inventory.jsonl"), &rows)?;
    write(&out.join("release.json"), &release)?;
    let train = rows
        .iter()
        .filter(|row| row["split"] == "train")
        .cloned()
        .collect::<Vec<_>>();
    let detectors = Detectors::fit(&train)?;
    let mut file = io::BufWriter::new(fs::File::create_new(out.join("observations.json"))?);
    serde_json::to_writer(&mut file, &detectors)?;
    file.flush()?;
    let measured = detectors.measure(
        train.iter().filter(|r| r["dataset"] == "velocity"),
        binary,
        None,
    )?;
    let correction = velocity::fit(
        measured
            .iter()
            .map(|(e, output)| (&e.request, output, &e.label["velocity"])),
    )?;
    write(&out.join("velocity.json"), &correction)?;
    let mut artifacts = json!({});
    for name in ["observations.json", "velocity.json", "inventory.jsonl"] {
        artifacts[name] = json!(digest(&out.join(name))?);
    }
    if bridge != digest(binary)? {
        return Err("solver changed before freeze".into());
    }
    write(
        &out.join("freeze.json"),
        &json!({
            "schema":"low-light-rust-1","bridge":bridge,"artifacts":artifacts,"source":sources(),
            "detectors":{"day":detectors.day.counts,"mixed":detectors.mixed.counts}
        }),
    )?;
    let dev = reference::reference(scenes, frames)?;
    let results = detectors.measure(
        rows.iter().filter(|r| r["split"] == "dev"),
        binary,
        Some(&dev),
    )?;
    if bridge != digest(binary)? {
        return Err("solver changed after freeze".into());
    }
    predictions(out, results, &correction)
}

#[cfg(test)]
mod tests;
