//! Fit a measured clubhead on a mixed-club fold. The learned quantities are
//! residual impulses. All launch proposals use the shared contact and recoil
//! bounds in the parent module. See docs/CLUBHEADS.md for the specimen limits.

use super::*;

pub const VARIANTS: [&str; 11] = [
    "inertia",
    "flat",
    "profile",
    "pitch_low",
    "pitch_high",
    "registered",
    "radii_low",
    "radii_high",
    "restrained",
    "speed",
    "speed_flat",
];
const NAME: &str = "contact_gear";

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Model {
    pub key: String,
    pub variant: String,
    pub fractions: [f64; 2],
    pub(super) control: Option<Kernel>,
    pub(super) residual: Kernel,
}

fn speed_only(variant: &str) -> bool {
    matches!(variant, "speed" | "speed_flat")
}

fn restrained(variant: &str) -> bool {
    variant == "restrained" || speed_only(variant)
}

pub(super) fn target(key: &str, variant: &str) -> Result<&'static str, String> {
    if !VARIANTS.contains(&variant) {
        return Err("unknown clubhead experiment".into());
    }
    match key {
        "tsi3" | "stealth_plus" => Ok("Driver"),
        "pro241" => Ok("7Iron"),
        _ => Err("unknown head scenario".into()),
    }
}

// CG to strike in the local normal, toe, up frame, in metres. The supplied
// face angles already include curvature. Only the lever rotates.
fn lever(key: &str, variant: &str, offset_mm: V2) -> Result<V3, String> {
    let head = Head::from_key(key)?;
    let radii = match (key, variant) {
        (_, "inertia" | "flat" | "speed_flat") => None,
        ("tsi3", "radii_low") => Some(V2::new(270., 225.)),
        ("tsi3", "radii_high") => Some(V2::new(320., 275.)),
        ("stealth_plus", "radii_low") => Some(V2::new(270., 360.)),
        ("stealth_plus", "radii_high") => Some(V2::new(285., 405.)),
        _ => head.radii_mm,
    };
    let mut p = offset_mm / 1000.;
    let slope = radii.map_or(V2::ZERO, |r| offset_mm / r);
    let depth = head.depth_mm / 1000. - 0.5 * p.dot(slope);
    // This sensitivity changes only the strike origin, after evaluating sag.
    if variant == "registered" {
        p.y -= match key {
            "tsi3" => 35.2 - 56.6 / 2.,
            "stealth_plus" => 34.1 - 56.4 / 2.,
            _ => 0.,
        } / 1000.;
    }
    let cosine = 1. / (1. + slope.length_squared()).sqrt();
    let side = slope * cosine;
    let projection = side.dot(p);
    let tangent = p - side * (depth + projection / (1. + cosine));
    Ok(V3::new(depth * cosine + projection, tangent.x, tangent.y))
}

fn mobility(key: &str, variant: &str, offset_mm: V2, fractions: [f64; 2]) -> Result<Mat, String> {
    target(key, variant)?;
    let head = Head::from_key(key)?;
    let factors = if restrained(variant) {
        if fractions.iter().any(|x| !(0.0..=1.0).contains(x)) {
            return Err("invalid angular mobility fractions".into());
        }
        fractions
    } else {
        [1.; 2]
    };
    if matches!(variant, "profile" | "speed" | "restrained") {
        return Ok(head.mobility(offset_mm, factors));
    }
    let [depth, toe, high] = lever(key, variant, offset_mm)?.to_array();
    let yaw = head.yaw_g_cm2 * 1e-7;
    let pitch = head
        .pitch_g_cm2
        .map_or(yaw * (38_f64 / 50.).powi(2), |p| p * 1e-7)
        * match variant {
            "pitch_low" => 0.75,
            "pitch_high" => 1.25,
            _ => 1.,
        };
    let arms = Mat::from_cols(
        V3::new(toe, -depth, 0.) * (factors[0] / yaw).sqrt(),
        V3::new(high, 0., -depth) * (factors[1] / pitch).sqrt(),
        V3::ZERO,
    );
    Ok(Mat::IDENTITY * (1000. / head.mass_g) + arms * arms.transpose())
}

fn basis<'a>(
    shot: &'a Shot,
    key: &str,
    variant: &str,
    fractions: [f64; 2],
) -> Result<Basis<'a>, String> {
    let m = mobility(key, variant, shot.offset, fractions)?;
    // Isolate the normal inverse mass while retaining the nominal tangent law.
    Ok(shot.basis(if variant == "inertia" {
        Mat::IDENTITY * m.x_axis.x
    } else {
        m
    }))
}

pub(super) struct Row<'a> {
    pub(super) club: &'a str,
    pub(super) family: usize,
    pub(super) mass: f64,
    pub(super) shot: Shot,
}

fn numbered(club: &str, suffix: &str) -> Option<u8> {
    let prefix = club.strip_suffix(suffix)?;
    let n = prefix.parse::<u8>().ok()?;
    (prefix == n.to_string()).then_some(n)
}

pub(super) fn read(input: &Value) -> Option<Row<'_>> {
    if input.get("hand")? != "Right" {
        return None;
    }
    let club = input.get("club")?.as_str()?;
    let (family, mass) = match club {
        "Driver" => (0, 0.203),
        "2Wood" => (1, 0.215),
        "3Wood" => (1, 0.216),
        "5Wood" => (1, 0.222),
        "PitchingWedge" | "GapWedge" | "SandWedge" | "LobWedge" => (4, 0.291),
        _ if matches!(numbered(club, "Hybrid"), Some(1..=9)) => (2, 0.235),
        _ if matches!(numbered(club, "Wedge"), Some(48..=64)) => (4, 0.291),
        _ => {
            let n @ 1..=9 = numbered(club, "Iron")? else {
                return None;
            };
            (3, 0.245 + 0.007 * (f64::from(n) - 4.))
        }
    };
    let delivery = crate::source::Delivery::deserialize(input.get("delivery")?).ok()?;
    let shot = Shot::new(delivery.values(), family == 0).ok()?;
    Some(Row {
        club,
        family,
        mass,
        shot,
    })
}

impl Row<'_> {
    pub(super) fn nominal(&self) -> Basis<'_> {
        let inverse = (1. + (self.shot.offset / V2::new(50., 38.)).length_squared()) / self.mass;
        self.shot.basis(Mat::IDENTITY * inverse)
    }

    pub(super) fn gear(&self) -> Result<Launch, String> {
        let b = self.nominal();
        let mut p = b.contact([0.; 5])?;
        p[3] = (p[3] - 17.5 * self.shot.offset.y).max(0.);
        p[4] -= self.shot.offset.x * if self.family <= 1 { 0.25 } else { 0.06 };
        Ok(b.encode(p))
    }

    pub(super) fn gear_target(&self, y: Launch) -> Result<Launch, String> {
        let encoded = self.nominal().encode(y);
        let gear = self.gear()?;
        Ok(std::array::from_fn(|i| encoded[i] - gear[i]))
    }

    pub(super) fn control(&self, kernel: &Kernel) -> Result<Option<Launch>, String> {
        if kernel.name != NAME {
            return Err("unexpected control kernel".into());
        }
        let mut d = kernel::predict(kernel, self.shot.delivery, self.family)?;
        for (v, g) in d.iter_mut().zip(self.gear()?) {
            *v += g;
        }
        Ok(self.nominal().contact(d).ok())
    }
}

// Robust bounded least squares for the yaw and pitch mobility fractions.
// The two regularization terms pull toward the free-head response. These are
// effective fractions, not measured shaft or material properties.
fn restraint(key: &str, variant: &str, selected: &[(&Shot, Launch)]) -> Result<[f64; 2], String> {
    let residual = |p: V2| -> Result<Vec<f64>, String> {
        let mut r = Vec::with_capacity(2 * selected.len() + 2);
        for &(shot, launch) in selected {
            let delta = basis(shot, key, variant, p.to_array())?.encode(launch);
            r.extend([delta[3] / 0.008, delta[4] / 0.008]);
        }
        r.extend(((p - V2::ONE) / 0.5).to_array());
        if !r.iter().all(|x| x.is_finite()) {
            return Err("invalid angular response residual".into());
        }
        Ok(r)
    };
    let loss = |r: &[f64]| r.iter().map(|x| x.hypot(1.) - 1.).sum::<f64>();
    let mut p = V2::splat(0.5);
    let mut r = residual(p)?;
    for _ in 0..100 {
        let column = |axis: V2| -> Result<Vec<f64>, String> {
            let lo = (p - axis * 1e-6).max(V2::ZERO);
            let hi = (p + axis * 1e-6).min(V2::ONE);
            let width = (hi - lo).dot(axis);
            Ok(residual(hi)?
                .into_iter()
                .zip(residual(lo)?)
                .map(|(a, b)| (a - b) / width)
                .collect())
        };
        let mut g = V2::ZERO;
        let mut diagonal = V2::ZERO;
        let mut cross = 0.;
        for ((a, b), &v) in column(V2::X)?.into_iter().zip(column(V2::Y)?).zip(&r) {
            let j = V2::new(a, b);
            let w = 1. / v.hypot(1.);
            g += j * (v * w);
            diagonal += j * j * w.powi(3);
            cross += a * b * w.powi(3);
        }
        // Minimize the local soft-L1 quadratic on the box. Check the interior
        // and all four edges, including one-sided solutions at exact zero.
        let det = diagonal.x * diagonal.y - cross * cross;
        let clip = |s: V2| (p + s).clamp(V2::ZERO, V2::ONE) - p;
        let value = |s: V2| g.dot(s) + 0.5 * diagonal.dot(s * s) + cross * s.x * s.y;
        let mut step =
            clip((V2::new(g.y, g.x) * cross - g * V2::new(diagonal.y, diagonal.x)) / det);
        for bound in [0., 1.] {
            let x = bound - p.x;
            let y = bound - p.y;
            for s in [
                clip(V2::new(x, -(g.y + cross * x) / diagonal.y)),
                clip(V2::new(-(g.x + cross * y) / diagonal.x, y)),
            ] {
                if value(s) < value(step) {
                    step = s
                }
            }
        }
        if !step.is_finite() {
            return Err("invalid angular response step".into());
        }
        let old = loss(&r);
        loop {
            if step.abs().max_element() < 1e-10 {
                return Ok(p.to_array());
            }
            let next = (p + step).clamp(V2::ZERO, V2::ONE);
            let updated = residual(next)?;
            if loss(&updated) < old {
                p = next;
                r = updated;
                break;
            }
            step *= 0.5;
        }
    }
    Err("angular response did not converge".into())
}

/// Refit the full fold, changing the contact prior only for the target club.
/// Labels use mph, launch and direction degrees, rpm and spin-axis degrees.
pub fn fit(key: &str, variant: &str, rows: &[Value], labels: &[Launch]) -> Result<Model, String> {
    let club = target(key, variant)?;
    if rows.len() != labels.len() {
        return Err("mismatched launch labels".into());
    }
    let data: Vec<_> = rows
        .iter()
        .zip(labels)
        .filter_map(|(row, &y)| Some((read(row)?, y)))
        .collect();
    if data.is_empty() || data.iter().any(|(_, y)| !y.iter().all(|v| v.is_finite())) {
        return Err("expected complete launch labels on supported deliveries".into());
    }
    let inputs: Vec<_> = data
        .iter()
        .map(|(r, _)| (r.shot.delivery, r.family))
        .collect();
    let mut delta = Vec::with_capacity(data.len());
    let mut selected = vec![];
    for (r, y) in &data {
        delta.push(r.gear_target(*y)?);
        if r.club == club {
            selected.push((&r.shot, *y));
        }
    }
    // The control must be fitted before any head substitutions.
    let control = speed_only(variant)
        .then(|| kernel::fit(NAME, &inputs, &delta))
        .transpose()?;
    let fractions = if restrained(variant) && !selected.is_empty() {
        restraint(key, variant, &selected)?
    } else {
        [1.; 2]
    };
    for ((r, y), d) in data.iter().zip(&mut delta) {
        if r.club != club {
            continue;
        }
        *d = basis(&r.shot, key, variant, fractions)?.encode(*y);
        if variant == "inertia" {
            for (v, g) in d.iter_mut().zip(r.gear()?) {
                *v -= g;
            }
        }
    }
    Ok(Model {
        key: key.into(),
        variant: variant.into(),
        fractions,
        control,
        residual: kernel::fit(NAME, &inputs, &delta)?,
    })
}

fn launch(model: &Model, r: &Row<'_>) -> Result<Option<Launch>, String> {
    let b = basis(&r.shot, &model.key, &model.variant, model.fractions)?;
    let mut change = kernel::predict(&model.residual, r.shot.delivery, r.family)?;
    if model.variant == "inertia" {
        for (v, g) in change.iter_mut().zip(r.gear()?) {
            *v += g;
        }
    }
    let bound = |d| b.contact(d).and_then(|y| b.budget(y)).ok();
    let Some(actual) = bound(change) else {
        return Ok(None);
    };
    let Some(control) = model.control.as_ref() else {
        return Ok(Some(actual));
    };
    let Some(mut proposed) = r.control(control)? else {
        return Ok(None);
    };
    proposed[0] = actual[0];
    Ok(bound(b.encode(proposed)))
}

/// A missing or unrelated row keeps its position in the output.
pub fn predict(model: &Model, rows: &[Value]) -> Result<Vec<Option<Launch>>, String> {
    let club = target(&model.key, &model.variant)?;
    if model.residual.name != NAME
        || speed_only(&model.variant) != model.control.is_some()
        || model.control.as_ref().is_some_and(|k| k.name != NAME)
        || model.fractions.iter().any(|x| !(0.0..=1.0).contains(x))
    {
        return Err("invalid clubhead residual or control".into());
    }
    rows.iter()
        .map(|row| match read(row) {
            Some(r) if r.club == club => launch(model, &r),
            _ => Ok(None),
        })
        .collect()
}

/// Hold an existing generic contact_gear kernel fixed while changing the head.
pub fn swap(key: &str, control: &Value, rows: &[Value]) -> Result<Vec<Option<Launch>>, String> {
    let residual = Kernel::deserialize(control).map_err(|e| format!("bad control kernel: {e}"))?;
    predict(
        &Model {
            key: key.into(),
            variant: "profile".into(),
            control: None,
            residual,
            fractions: [1.; 2],
        },
        rows,
    )
}

/// Unfitted mechanical prediction. No learned weights or launch references.
pub fn prior(key: &str, rows: &[Value]) -> Result<Vec<Option<Launch>>, String> {
    let club = target(key, "profile")?;
    rows.iter()
        .map(|row| {
            let Some(r) = read(row).filter(|r| r.club == club) else {
                return Ok(None);
            };
            let b = basis(&r.shot, key, "profile", [1.; 2])?;
            Ok(b.contact([0.; 5]).and_then(|y| b.budget(y)).ok())
        })
        .collect()
}

#[cfg(test)]
#[path = "clubhead_tests.rs"]
pub(super) mod tests;
