use super::{
    scenario, BTreeSet, Result, Trial, Value, COLORS, GROUNDS, KINDS, LIGHTS, MIN_MOTION,
    MIN_PAIRS, MIN_VIDEO, NAMES, NETS, TEMPOS, VENUES, VERSION,
};
use serde_json::json;

fn same(value: &Value, expected: &Value) -> bool {
    match expected {
        Value::Array(items) => value.as_array().is_some_and(|list| {
            list.len() == items.len() && list.iter().zip(items).all(|(a, b)| same(a, b))
        }),
        Value::Number(n) if n.is_f64() => value.as_f64().is_some_and(|v| {
            let target = n.as_f64().unwrap();
            (target - v).abs() <= 1e-10 * (1. + target.abs())
        }),
        _ => value == expected,
    }
}

impl Trial {
    /// Extra render metadata is allowed, but every physical input must
    /// match the independently regenerated scenario for this exact seed.
    pub fn verify(&self, info: &Value, split: &str, seed: u32) -> Result<()> {
        let mut expected = self.scenario(split, seed);
        if expected["miss"] == true {
            expected["shot"] = Value::Null;
        }
        verify_fields(info, &expected, split, seed)
    }
}
pub(super) fn verify_fields(info: &Value, expected: &Value, split: &str, seed: u32) -> Result<()> {
    for key in ["empirical", "private_plate"] {
        if info
            .get(key)
            .is_some_and(|v| !v.is_null() && v != false && v != 0 && v != "")
        {
            return Err("unexpected empirical clip or private plate".into());
        }
    }
    for (key, value) in expected.as_object().ok_or("expected scenario object")? {
        if !info.get(key).is_some_and(|v| same(v, value)) {
            return Err(format!(
                "missing, stale or mismatched {split} scenario {seed}, field {key}"
            ));
        }
    }
    Ok(())
}
pub fn verify_row(info: &Value, split: &str, seed: u32) -> Result<()> {
    let mut expected = scenario(split, seed)?;
    if expected["miss"] == true {
        expected["shot"] = Value::Null;
    }
    verify_fields(info, &expected, split, seed)
}

pub fn check_cache(
    version: &str,
    counts: &[usize],
    seeds: &[u32],
    x: usize,
    y: usize,
) -> Result<()> {
    if version != VERSION {
        return Err("stale curriculum cache".into());
    }
    if counts.is_empty()
        || counts.contains(&0)
        || counts.len() != seeds.len()
        || seeds.iter().collect::<BTreeSet<_>>().len() != seeds.len()
        || counts.iter().try_fold(0usize, |a, &b| a.checked_add(b)) != Some(x)
        || x != y
    {
        return Err("missing training samples or inconsistent shard".into());
    }
    Ok(())
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    (values[(values.len() - 1) / 2] + values[values.len() / 2]) * 0.5
}

pub fn validate(rows: &[Trial], images: bool, misses: bool) -> Result<()> {
    let minimum = if misses {
        MIN_VIDEO
    } else if images {
        MIN_MOTION
    } else {
        MIN_PAIRS
    };
    if rows.len() < minimum {
        return Err(format!(
            "need at least {minimum} rows for complete club and shot coverage"
        ));
    }
    let mut clubs = vec![Vec::new(); NAMES.len()];
    let mut sites = [[false; 4]; 4];
    for row in rows {
        let a = row.assignment;
        if a.club >= clubs.len() {
            return Err("unknown club".into());
        }
        clubs[a.club].push(row);
        let venue = VENUES
            .iter()
            .position(|&v| v == a.venue)
            .ok_or("unknown venue")?;
        let net = NETS.iter().position(|&v| v == a.net).ok_or("unknown net")?;
        sites[venue][net] = true;
        if ![
            row.nominal,
            row.full,
            row.fraction,
            row.speed,
            row.backswing,
            row.downswing,
            row.path,
            row.attack,
            row.face,
            row.loft,
            row.side,
            row.height,
            row.length,
            row.tee,
            row.loss,
            row.grams,
            row.diameter,
            row.rebound,
            row.stiffness,
            row.strain,
            row.recovery,
            row.damping,
            row.absorbed_j,
            row.texture,
            row.decay,
            row.air_forward,
            row.air_right,
        ]
        .into_iter()
        .chain(row.normal)
        .chain(row.practice)
        .chain(row.regulation)
        .chain(row.observation)
        .all(f64::is_finite)
        {
            return Err("nonfinite curriculum value".into());
        }
        if (row.contact == "leading-edge") != (a.kind == "thin")
            || (row.contact == "hosel") != (a.kind == "shank")
        {
            return Err("incorrect contact geometry".into());
        }
        if (a.kind == "chunk" && row.loss >= 1.) || (a.kind == "open-face" && row.face <= row.path)
        {
            return Err("invalid turf loss or open-face delivery".into());
        }
        for launch in [row.practice, row.regulation] {
            if match a.kind {
                "draw" | "hook" => launch[4] >= 0.,
                "fade" | "slice" => launch[4] <= 0.,
                _ => false,
            } {
                return Err("incorrect spin axis".into());
            }
            if a.kind == "shank" && launch[2] - row.path <= 20. {
                return Err("unrealistic hosel direction".into());
            }
        }
    }
    let mut kinds = KINDS.to_vec();
    if misses {
        kinds.push("whiff");
    }
    for (i, club) in clubs.iter().enumerate() {
        for &foam in if images {
            &[false, true][..]
        } else {
            &[false][..]
        } {
            let group = club
                .iter()
                .filter_map(|r| (r.assignment.foam == foam).then_some(r.assignment))
                .collect::<Vec<_>>();
            macro_rules! coverage {
                ($key:ident,$values:expr) => {
                    if !$values.iter().all(|&v| group.iter().any(|r| r.$key == v))
                        || group.iter().any(|r| !$values.contains(&r.$key))
                    {
                        return Err(format!(
                            "incomplete {} coverage for {}, foam={foam}",
                            stringify!($key),
                            NAMES[i]
                        ));
                    }
                };
            }
            coverage!(kind, kinds);
            coverage!(tempo, TEMPOS);
            coverage!(venue, VENUES);
            coverage!(ground, GROUNDS);
            coverage!(net, NETS);
            coverage!(color, COLORS);
            coverage!(light, LIGHTS);
            coverage!(clutter, [false, true]);
            coverage!(material, [0, 1, 2, 3]);
        }
        let spread = |field: fn(&Trial) -> f64| {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for r in club {
                lo = lo.min(field(r));
                hi = hi.max(field(r));
            }
            hi - lo
        };
        if spread(|r| r.speed) < 10.
            || spread(|r| r.path) < 8.
            || spread(|r| r.attack) < 2.
            || spread(|r| r.downswing) < 0.06
            || ![0.5, 0.75, 1.]
                .iter()
                .all(|&v| club.iter().any(|r| r.backswing == v))
        {
            return Err(format!("insufficient delivery diversity for {}", NAMES[i]));
        }
    }
    if !sites.into_iter().flatten().all(|v| v) {
        return Err("missing venue and net combination".into());
    }
    for foam in [false, true] {
        let angle = |kind: &str| {
            median(
                rows.iter()
                    .filter(|r| r.assignment.kind == kind)
                    .map(|r| if foam { r.practice[1] } else { r.regulation[1] })
                    .collect(),
            )
        };
        if angle("high") <= angle("stinger") {
            return Err("missing high and low launch contrast".into());
        }
    }
    Ok(())
}

pub fn counts(rows: &[Trial], images: bool) -> Result<Value> {
    let mut cells = std::collections::BTreeMap::new();
    let mut soft = [0; 6];
    for r in rows {
        let a = r.assignment;
        *cells.entry((a.club, a.kind, a.foam)).or_insert(0usize) += 1;
        if (16..22).contains(&a.club)
            && a.material == 1
            && (r.grams - 7.).abs() <= 1.
            && (50. ..=65.).contains(&r.observation[0])
            && (28. ..=36.).contains(&r.observation[1])
        {
            soft[a.club - 16] += 1;
        }
    }
    let mut output = json!({"rows":rows.len(),"cells":cells.len(),"minimum_per_cell":cells.values().min().ok_or("empty schedule")?});
    if !images {
        for (i, n) in soft.into_iter().enumerate() {
            output["soft_iron_EVA"][NAMES[i + 16]] = json!(n);
        }
    }
    Ok(output)
}
