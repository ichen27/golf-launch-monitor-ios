//! Score only reads returned by the Swift bridge and verify each against
//! the frozen calibration. Keep failed launches in the attempt counts.
use super::{
    fit::{self, Model},
    *,
};
const NAMES: [&str; 11] = [
    "club_mph",
    "path_deg",
    "face_deg",
    "lateral_mm",
    "height_mm",
    "loft_deg",
    "spin_rpm",
    "axis_deg",
    "ball_mph",
    "elevation_deg",
    "azimuth_deg",
];
fn close(a: f64, b: f64, abs: f64) -> bool {
    (a - b).abs() <= abs + 1e-5 * b.abs()
}
#[derive(Default, Clone, Copy)]
struct Errors {
    reads: usize,
    actual: f64,
    control: f64,
    launch: f64,
}
impl Errors {
    fn report(self, contact: bool) -> Value {
        let mean = |sum: f64| {
            (self.reads > 0).then(|| (1000. * sum / self.reads as f64).round_ties_even() / 1000.)
        };
        let mut row =
            json!({"reads":self.reads,"mae":mean(self.actual),"control_mae":mean(self.control)});
        if contact {
            row["launch_only_mae"] = json!(mean(self.launch));
        }
        row
    }
}
fn panel<'a>(rows: impl Iterator<Item = &'a Value>, model: &Model) -> Result<Value> {
    let mut errors = [Errors::default(); 11];
    let (mut attempts, mut whiffs, mut false_launches, mut launch_pass) = (0, 0, 0, 0);
    let (
        mut paired_contact,
        mut contact_pass,
        mut launch_contact,
        mut center_matched,
        mut center_all,
    ) = (0, 0, 0, 0, 0);
    let (mut paired_spin, mut spin_pass, mut launch_spin) = (0, 0, 0);
    for row in rows {
        let (r, p) = (&row["ref"], &row["pred"]);
        if r["miss"].as_bool().ok_or("missing control flag")? {
            whiffs += 1;
            false_launches += i32::from(p.get("speed_mps").is_some());
            continue;
        }
        attempts += 1;
        let mut truth = [0.; 11];
        truth[..8].copy_from_slice(&fit::targets(r)?);
        for i in 0..3 {
            truth[i + 8] = num(&r["shot"][i])?;
        }
        let centered = truth[3].abs() <= 5. && truth[4].abs() <= 5.;
        center_all += i32::from(centered);
        if p.get("speed_mps").is_none() {
            if ["launch", "trail", "club_mps"]
                .iter()
                .chain(&NAMES[1..8])
                .any(|&k| p.get(k).is_some())
            {
                return Err("delivery without a ball launch".into());
            }
            continue;
        }
        let family = match r["club"].as_str() {
            Some("Driver") => &model.driver,
            Some("7i") => &model.iron,
            _ => return Err("unknown Close Trail club".into()),
        };
        let x = fit::record(p, "launch")?;
        let prior = family.simple.predict(&x)?;
        let mut base = [0.; 11];
        base[..8].copy_from_slice(&prior);
        base[8..].copy_from_slice(&[x[0] / 0.44704, x[1], x[2]]);
        let mut actual = [f64::NAN; 11];
        for (i, name) in NAMES.into_iter().enumerate() {
            let key = match i {
                0 => "club_mps",
                8 => "speed_mps",
                _ => name,
            };
            if let Some(value) = p.get(key) {
                actual[i] = num(value)? / if matches!(i, 0 | 8) { 0.44704 } else { 1. };
            } else if i >= 8 {
                return Err("incomplete launch".into());
            }
        }
        if p.get("trail").is_some() {
            let observed = fit::record(p, "trail")?;
            if (0..3).any(|j| !close(observed[j], x[j], 1e-8)) {
                return Err("control and motion launch disagree".into());
            }
            let motion = family.motion.predict(&observed)?;
            for j in 0..8 {
                if !actual[j].is_finite() {
                    continue;
                }
                if matches!(j, 3 | 4) && !family.enabled[j] {
                    return Err("contact cannot fall back to launch alone".into());
                }
                let expected = if family.enabled[j] {
                    motion[j]
                } else {
                    prior[j]
                };
                if !close(expected, actual[j], 1e-5) {
                    return Err("Swift reading disagrees with calibration".into());
                }
            }
        } else if actual[..8].iter().any(|x| x.is_finite()) {
            return Err("unsupported delivery or spin".into());
        }
        if (8..11).any(|i| {
            !close(
                base[i] * if i == 8 { family.speed_scale } else { 1. },
                actual[i],
                1e-8,
            )
        }) {
            return Err("wrong speed correction or angles".into());
        }
        let distances = |p: [f64; 11]| from_fn::<_, 11, _>(|i| fit::error(i, p[i], truth[i]));
        let e = distances(actual);
        let b = distances(base);
        for i in 0..11 {
            if e[i].is_finite() {
                errors[i].reads += 1;
                errors[i].actual += e[i];
                errors[i].control += if matches!(i, 3 | 4) {
                    truth[i].abs()
                } else {
                    b[i]
                };
                errors[i].launch += b[i];
            }
        }
        launch_pass += i32::from(e[8] <= 3. && e[9] <= 1.5 && e[10] <= 1.5);
        if e[3].is_finite() && e[4].is_finite() {
            paired_contact += 1;
            center_matched += i32::from(centered);
            contact_pass += i32::from(e[3] <= 5. && e[4] <= 5.);
            launch_contact += i32::from(b[3] <= 5. && b[4] <= 5.);
        }
        if e[6].is_finite() && e[7].is_finite() {
            paired_spin += 1;
            spin_pass += i32::from(e[6] <= 300. && e[7] <= 5.);
            launch_spin += i32::from(b[6] <= 300. && b[7] <= 5.);
        }
    }
    let mut report = json!({"attempts":attempts,"whiffs":whiffs,"false_launches":false_launches,"launch_pass":launch_pass,
        "paired_contact":paired_contact,"contact_pass":contact_pass,"launch_only_contact_pass":launch_contact,
        "center_matched":center_matched,"center_all":center_all,"paired_spin":paired_spin,"spin_pass":spin_pass,"launch_only_spin_pass":launch_spin});
    for (i, key) in NAMES.into_iter().enumerate() {
        report["error"][key] = errors[i].report(matches!(i, 3 | 4));
    }
    Ok(report)
}
pub fn summary(rows: &[Value], model: &Model) -> Result<Value> {
    fit::check(rows, "test")?;
    if model.version != 2 {
        return Err("expected TrailFit version 2".into());
    }
    let mut result = json!({});
    for key in ["all", "Driver", "7i"] {
        result[key] = panel(
            rows.iter()
                .filter(|row| key == "all" || row["ref"]["club"] == key),
            model,
        )?;
    }
    Ok(result)
}
