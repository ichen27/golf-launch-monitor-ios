//! Infer speed, loft and strike location from the original pose, optical
//! cues and a robust launch model. Keep face, path and attack fixed.
use super::*;

pub(super) struct Model {
    report: Value,
    coeff: [f64; 5],
    ids: BTreeSet<String>,
    through: String,
}
struct Pose {
    attack: f64,
    relative_cos: f64,
}
impl Pose {
    fn new(d: &Value) -> Self {
        // Always called after original() validates a complete delivery.
        let relative = d["face"].as_f64().unwrap() - d["path"].as_f64().unwrap();
        Self {
            attack: d["attack"].as_f64().unwrap(),
            relative_cos: relative.to_radians().cos(),
        }
    }
    fn forward(
        &self,
        [speed, loft, toe, high]: [f64; 4],
        [centered, lateral, vertical, shear, gear]: [f64; 5],
    ) -> [f64; 2] {
        let (sa, ca) = loft.to_radians().sin_cos();
        let (sb, cb) = self.attack.to_radians().sin_cos();
        let cosine = sa * sb + ca * cb * self.relative_cos;
        let transfer = centered - lateral * (toe / 25.).powi(2) - vertical * (high / 14.).powi(2);
        [
            speed * transfer * cosine,
            loft - shear * (loft - self.attack) + gear * high,
        ]
    }
}
struct Strike {
    d: Pose,
    x: [f64; 4],
    y: [f64; 2],
}
impl Strike {
    fn errors(&self, p: [f64; 5]) -> [f64; 2] {
        let [v, e] = self.d.forward(self.x, p);
        [(v - self.y[0]) / 4., e - self.y[1]]
    }
}
fn strikes<'a>(
    rows: &'a [Value],
    earlier: &str,
    seen: &mut BTreeSet<String>,
) -> Result<(Vec<Strike>, &'a str)> {
    let mut valid = vec![];
    let mut through = "";
    for r in rows {
        if !seen.insert(id(r)?.to_owned()) || day(r)? <= earlier {
            return Err("overlapping event or day".into());
        }
        through = through.max(day(r)?);
        let d = &r["delivery"];
        if let (Some(y), Some(x)) = (launch(r)?, original(d)) {
            valid.push(Strike {
                d: Pose::new(d),
                x,
                y,
            });
        }
    }
    Ok((valid, through))
}
fn solver<const N: usize>(low: [f64; N], high: [f64; N]) -> Bounded<N> {
    Bounded {
        low,
        high,
        units: [1.; N],
        delta: None,
        ftol: 1e-8,
    }
}
pub(super) fn fit(train: &[Value], dev: &[Value]) -> Result<Model> {
    let mut ids = BTreeSet::new();
    let (valid, through) = strikes(train, "", &mut ids)?;
    if valid.len() < 12 {
        return Err("too few valid historical strikes".into());
    }
    let center = [1.51, 0.07, 0.10, 0.18, 0.12];
    let scale = [0.06, 0.06, 0.06, 0.04, 0.06];
    let fitted = solver([1.25, 0., 0., 0.05, 0.], [1.7, 0.24, 0.25, 0.32, 0.30]).fit_with_limit(
        center,
        500,
        |p| {
            let regularizer = (0..5).map(|i| (p[i] - center[i]) / scale[i]);
            Ok(regularizer
                .chain(valid.iter().flat_map(|s| s.errors(p)))
                .collect())
        },
    )?;
    let (hold, through) = strikes(dev, through, &mut ids)?;
    if hold.is_empty() {
        return Err("no eligible development strikes".into());
    }
    let mix = |a: f64| std::array::from_fn(|i| (1. - a) * center[i] + a * fitted[i]);
    // Select only on launch from later historical days. Spin and phone
    // replay performance are intentionally unavailable to this fit.
    let error = |a: f64| {
        hold.iter()
            .flat_map(|s| s.errors(mix(a)))
            .map(f64::abs)
            .sum::<f64>()
    };
    let strength = (0..=5)
        .map(|i| i as f64 / 5.)
        .min_by(|&a, &b| error(a).total_cmp(&error(b)))
        .unwrap();
    let coeff = mix(strength);
    let report = json!({"coeff":coeff,"fitted":fitted,"strength":strength,"n":valid.len(),"development_n":hold.len(),"through":through,"ids":ids});
    Ok(Model {
        report,
        coeff,
        ids,
        through: through.to_owned(),
    })
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Combined,
    Launch,
    Optics,
}
fn cues(
    row: &Value,
    behind: bool,
    motion: Option<&Value>,
    face: Option<&Value>,
    trace: bool,
) -> Result<Vec<(usize, f64, f64)>> {
    let mut cues = vec![];
    let mut add = |i: usize, v: &Value, sigma: f64| -> Result<()> {
        let v = v
            .as_f64()
            .filter(|n| (LOW[i]..=HIGH[i]).contains(n))
            .ok_or("invalid optical cue")?;
        if !sigma.is_finite() || sigma <= 0. {
            return Err("invalid optical uncertainty".into());
        }
        cues.push((i, v, sigma));
        Ok(())
    };
    if [motion, face]
        .into_iter()
        .flatten()
        .any(|src| src["id"] != row["id"] || behind)
    {
        return Err("wrong Trail capture".into());
    }
    if let Some(m) = motion.filter(|v| !v["clubSpeed"].is_null()) {
        add(
            0,
            &m["clubSpeed"],
            m["sensitivity_mph"]
                .as_f64()
                .ok_or("missing speed uncertainty")?
                .max(5.),
        )?;
    }
    if let Some(f) = face.filter(|v| !v["side"].is_null()) {
        add(
            2,
            &f["side"],
            f["side_scale_mm"]
                .as_f64()
                .ok_or("missing side uncertainty")?
                .max(3.),
        )?;
        add(
            3,
            &f["height"],
            f["height_scale_mm"]
                .as_f64()
                .ok_or("missing height uncertainty")?
                .max(4.),
        )?;
    }
    if trace && !row["trace"].is_null() {
        let points = row["trace"]
            .as_array()
            .filter(|p| behind && p.len() == 7)
            .ok_or("invalid Behind pre-impact trace")?;
        for (i, (column, sigma)) in [(0, 12.), (1, 5.), (5, 13.), (6, 12.)]
            .into_iter()
            .enumerate()
        {
            add(i, &points[column], sigma)?;
        }
    }
    Ok(cues)
}
pub(super) fn reconstruct(
    row: &Value,
    model: &Model,
    motion: Option<&Value>,
    face: Option<&Value>,
    mode: Mode,
) -> Result<Value> {
    let behind = view(row, &model.through, &model.ids)? == "behind";
    let y = launch(row)?;
    let d = &row["delivery"];
    let reason = |input: &Value, s: &str| json!({"id":row["id"],"delivery":input,"reason":s});
    let Some(base) = original(d) else {
        return Ok(reason(&Value::Null, "invalid original delivery"));
    };
    let cues = cues(row, behind, motion, face, mode != Mode::Launch)?;
    if y.is_none() && cues.is_empty() {
        return Ok(reason(d, "no additional evidence"));
    }
    let pose = Pose::new(d);
    let anchor = if behind {
        [3., 1.7, 10., 7.]
    } else {
        [5., 2., 4., 6.]
    };
    let sigma = if behind { [5., 1.8] } else { [3.5, 1.1] };
    let constrained = y.filter(|_| mode != Mode::Optics);
    let fit = solver(LOW, HIGH).fit_with_limit(base, 70, |x| {
        let mut errors = (0..4)
            .map(|i| (x[i] - base[i]) / anchor[i])
            .collect::<Vec<_>>();
        errors.extend(cues.iter().map(|&(i, v, s)| (x[i] - v) / s));
        if let Some(y) = constrained {
            let launch = pose.forward(x, model.coeff);
            errors.extend((0..2).map(|i| (launch[i] - y[i]) / sigma[i]));
        }
        Ok(errors)
    });
    let Ok(fit) = fit else {
        return Ok(reason(d, "fit failed, kept original"));
    };
    let point = bounded(base, fit);
    Ok(json!({"id":row["id"],"delivery":delivery(d,point)?,
        "cues":cues.iter().map(|&(i,_,_)|FIELDS[i]).collect::<Vec<_>>(),
        "launch_constraint":constrained.is_some(),"limited":fit!=point}))
}
fn index(rows: &[Value]) -> Result<BTreeMap<&str, &Value>> {
    let mut map = BTreeMap::new();
    for r in rows {
        if map.insert(id(r)?, r).is_some() {
            return Err("duplicate evidence".into());
        }
    }
    if map.is_empty() {
        return Err("missing observations".into());
    }
    Ok(map)
}
pub(super) fn replay(root: &Path) -> Result<Value> {
    let model = fit(&rows(root, "train")?, &rows(root, "dev")?)?;
    let blind = rows(root, "blind")?;
    let motion_rows = rows(root, "motion")?;
    let face_rows = rows(root, "face")?;
    let motion = index(&motion_rows)?;
    let face = index(&face_rows)?;
    let trail = index(&blind)?
        .into_iter()
        .filter_map(|(k, r)| (r["view"] == "trail").then_some(k))
        .collect::<BTreeSet<_>>();
    if trail.iter().ne(motion.keys()) || trail.iter().ne(face.keys()) {
        return Err("require all Trail attempts including abstentions".into());
    }
    let mut out = json!({"model":model.report});
    for (name, mode) in [
        ("combined", Mode::Combined),
        ("launch_only", Mode::Launch),
        ("optics_only", Mode::Optics),
    ] {
        out[name] = Value::Array(
            blind
                .iter()
                .map(|row| {
                    let key = id(row)?;
                    if mode == Mode::Launch {
                        reconstruct(row, &model, None, None, mode)
                    } else {
                        reconstruct(
                            row,
                            &model,
                            motion.get(key).copied(),
                            face.get(key).copied(),
                            mode,
                        )
                    }
                })
                .collect::<Result<_>>()?,
        );
    }
    Ok(out)
}
