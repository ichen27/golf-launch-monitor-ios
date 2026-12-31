//! Historical 2026-12-22 three-view, 960 × 540 study. This reproduction is
//! separate from the 1× Main Lead camera and its original-resolution pixels.
use super::*;
use crate::launch::RADIUS;

const OUTFITS: [[[f64; 3]; 3]; 5] = [
    [[0.58, 0.62, 0.68], [0.036, 0.044, 0.065], [0.7, 0.71, 0.72]],
    [
        [0.11, 0.19, 0.33],
        [0.24, 0.19, 0.13],
        [0.045, 0.048, 0.055],
    ],
    [[0.024, 0.15, 0.095], [0.50, 0.41, 0.29], [0.78, 0.76, 0.70]],
    [[0.43, 0.047, 0.04], [0.19, 0.2, 0.22], [0.14, 0.12, 0.08]],
    [
        [0.036, 0.038, 0.04],
        [0.072, 0.068, 0.071],
        [0.029, 0.03, 0.031],
    ],
];

pub(super) struct Appearance {
    pub(super) stationary: bool,
    outfit: Option<usize>,
    tee: f64,
    clutter: usize,
}
impl Appearance {
    pub(super) fn wardrobe(&self, out: &mut String) -> Result<()> {
        let Some(index) = self.outfit else {
            return Ok(());
        };
        let [jersey, trousers, shoes] = OUTFITS[index];
        out.push_str("over \"Looks\" {\n");
        for (name, [r, g, b]) in [
            ("Jersey", jersey),
            ("Cap", jersey),
            ("Trousers", trousers),
            ("Canvas", shoes),
            ("Cord", shoes),
        ] {
            writeln!(out,"over \"{name}\" {{\nover \"Surface\" {{\ncolor3f inputs:diffuseColor = ({r}, {g}, {b})\n}}\n}}")?;
        }
        out.push_str("}\n");
        Ok(())
    }
    pub(super) fn props(&self, out: &mut String, anchor: V) -> Result<()> {
        out.push_str("def Xform \"Props\" {\n");
        let tee = self.tee;
        if tee > 0. {
            let [x, y, z] = (anchor + V::Z * (tee / 2. - RADIUS)).to_array();
            writeln!(
                out,
                r#"def Cylinder "Tee" {{
    double height = {tee}
    double radius = 0.003
    double3 xformOp:translate = ({x}, {y}, {z})
    uniform token[] xformOpOrder = ["xformOp:translate"]
}}"#
            )?;
        }
        for i in 0..self.clutter {
            let [x, y, z] = (anchor
                + V::new(-0.18 - 0.08 * i as f64, -0.18 - 0.05 * (i % 2) as f64, 0.))
            .to_array();
            writeln!(
                out,
                r#"def Sphere "Spare{i}" (prepend apiSchemas = ["MaterialBindingAPI"]) {{
    rel material:binding = </World/BallPaint>
    double radius = {RADIUS}
    double3 xformOp:translate = ({x}, {y}, {z})
    uniform token[] xformOpOrder = ["xformOp:translate"]
}}"#
            )?;
        }
        out.push_str("}\n");
        Ok(())
    }
}
use crate::{
    npz::Writer,
    pilot::layer as pilot_layer,
    venue::flight_study::{digest, expansion::Motion},
};
mod run;
mod scenario;
pub use run::run;

pub const SCHEMA: &str = "dimple-rtx-sweep-v1";

pub fn checked(root: &Path, lead: bool) -> Result<(String, Value)> {
    let family = if lead {
        check::Collection::Lead
    } else {
        check::Collection::Sweep
    };
    let (hash, plan) = check::checked_plan(root, family)?;
    let shots = list(&plan["shots"])?;
    if shots.len() != 52 {
        return Err("expected a full 52-motion bag".into());
    }
    let mut ids = BTreeSet::new();
    let mut clubs = BTreeSet::new();
    for shot in shots {
        let id = string(&shot["id"])?;
        let club = string(&shot["club"])?;
        if !ids.insert(id)
            || number(&shot["max_wrist_gap_mm"])? > 0.4
            || number(&shot["min_sole_mm"])? < 0.
        {
            return Err("duplicate motion or unsolved club contact".into());
        }
        clubs.insert(club);
    }
    if clubs.len() != 13 {
        return Err("expected 13 clubs".into());
    }
    Ok((hash, plan))
}

struct Take {
    appearance: Appearance,
    seed: u32,
    read: f64,
    spec: Value,
    cameras: Value,
}

/// The registers used to check archived manifests include the exact camera
/// draw and all sensor parameters, without reading any labels or frames.
pub fn scenario(venue: &str, index: usize, rows: &[Value]) -> Result<Value> {
    let mut take = scenario::draw(venue, index, rows)?;
    take.spec["cameras"] = take.cameras;
    Ok(take.spec)
}

impl Take {
    fn name(&self) -> Result<String> {
        Ok(format!(
            "{}-{}-take{:06}",
            string(&self.spec["venue"])?,
            string(&self.spec["id"])?,
            self.seed
        ))
    }
    fn bins(&self) -> Result<Vec<local::Bin>> {
        Ok(local::schedule(
            540,
            number(&self.spec["exposure_s"])?,
            number(&self.spec["readout_s"])?,
            3,
        )?)
    }
    fn receipt(&self, scene: &Value, motion: &Motion, probe: bool) -> Result<Value> {
        let bins = self.bins()?;
        let contacts = if self.appearance.stationary {
            None
        } else {
            motion.contact
        };
        let records = expansion::clock(probe)
            .into_iter()
            .map(|t| {
                let mid = 324. + t as f64;
                let ticks = bins
                    .iter()
                    .map(|b| mid + 240. * b.offset)
                    .collect::<Vec<_>>();
                let pos = motion.center(if self.appearance.stationary {
                    324.
                } else {
                    mid
                }) + V::Z * self.appearance.tee;
                json!({"ticks":ticks,"center_m":pos.to_array()})
            })
            .collect::<Vec<_>>();
        Ok(
            json!({"scene":scene,"spec":self.spec,"cameras":self.cameras,"probe":probe,"first_contact_tick":contacts,"views":VIEWS,
            "sensor_wh":expansion::SENSOR,"samples_per_pixel":2,"records":records}),
        )
    }
    fn clip(&self, receipt: &Value, view: &str) -> Result<Value> {
        let mut clip = self.spec.clone();
        clip["view"] = json!(view);
        clip["camera"] = self.cameras[view].clone();
        clip["first_contact_tick"] = receipt["first_contact_tick"].clone();
        clip["centers_m"] = json!(list(&receipt["records"])?
            .iter()
            .map(|r| &r["center_m"])
            .collect::<Vec<_>>());
        clip["file"] = if receipt["probe"] == true {
            Value::Null
        } else {
            json!(format!("{}-{view}.npz", self.name()?))
        };
        clip["sha256"] = Value::Null;
        Ok(clip)
    }
    fn capture(&self, batch: &passes::Batch, dir: &Path) -> Result<Vec<Value>> {
        let bins = self.bins()?;
        let mut clips = Vec::new();
        let probe = batch.receipt["probe"] == true;
        for (vi, view) in VIEWS.into_iter().enumerate() {
            let mut clip = self.clip(&batch.receipt, view)?;
            let mut luma = Vec::new();
            for (i, t) in expansion::clock(probe).into_iter().enumerate() {
                let total = expansion::expose(batch, view, i, &bins)?;
                if probe {
                    let rgb = total.into_iter().map(local::integrated).collect::<Vec<_>>();
                    save_rgb(
                        &dir.join(format!("{}-{view}-{t}.png", self.name()?)),
                        expansion::SENSOR,
                        &rgb,
                    )?;
                } else {
                    luma.extend(local::sensor_codes(
                        &total,
                        [self.seed, vi as u32, (t + 2) as u32, 722],
                        self.read,
                        0.018 * self.read,
                    ));
                }
            }
            if !probe {
                let path = dir.join(string(&clip["file"])?);
                let mut writer = Writer::create(&path)?;
                writer.bytes("frames", &[27, 540, 960], &luma)?;
                writer.finish()?;
                clip["sha256"] = json!(digest(&path)?);
            }
            clips.push(clip);
        }
        Ok(clips)
    }
}

#[cfg(test)]
mod tests;

pub mod components;
pub mod lead;
pub mod pack;

pub mod native;

pub mod transfer;
