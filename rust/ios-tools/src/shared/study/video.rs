//! Projection for out-of-family estimates from the aligned RGB comparison.
//! No simulated confidence, spin estimates or reference fields enter x.
use super::*;
pub const PROFILES: [&str; 13] = CLUBS;
pub const INPUT: [&str; 10] = [
    "ball_mph",
    "elevation_deg",
    "direction_deg",
    "club_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "lateral_mm",
    "height_mm",
];
pub const OUTPUT: [&str; 9] = [
    "club_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "lateral_mm",
    "height_mm",
    "spin_rpm",
    "axis_deg",
];

fn example(i: usize, row: &Value) -> Result<Example> {
    let view = VIEWS[..3]
        .iter()
        .position(|&v| row["view"] == v)
        .ok_or("invalid position")?;
    let club = CLUBS
        .iter()
        .position(|&v| row["club"] == v)
        .ok_or("unsupported exact profile")?;
    let mut values = [0.; 10];
    for (v, k) in values.iter_mut().zip(INPUT) {
        *v = row["values"][k]
            .as_f64()
            .ok_or("incomplete video estimate")?;
    }
    let evidence = Case {
        view,
        club,
        values,
        source: ["estimated"; 10],
        sigma: [f64::NAN; 10],
        weights: [f64::NAN; 10],
        quality: None,
    };
    Ok(Example {
        event: u32::try_from(i)?,
        position: VIEWS[view],
        club: CLUBS[club],
        truth: None,
        evidence,
    })
}
pub fn fit(
    rows: &[&Value],
    targets: &[[f64; 9]],
    correction: &[bool],
    fit: impl FnMut(&Samples, usize, i64) -> Result<Value>,
) -> Result<(Value, Accepted)> {
    if rows.is_empty()
        || rows.len() != targets.len()
        || rows.len() != correction.len()
        || !targets.iter().flatten().all(|x| x.is_finite())
    {
        return Err("expected aligned complete video estimates".into());
    }
    let mut panel = Vec::new();
    for (i, &r) in rows.iter().enumerate() {
        let mut row = example(i, r)?;
        let mut truth = [0.; 12];
        truth[3..].copy_from_slice(&targets[i]);
        row.truth = Some(truth);
        panel.push(row);
    }
    train_examples(&panel, 1, 32, |r| !correction[r.event as usize], fit)
}
pub fn predict(model: &Value, rows: &[&Value]) -> Result<Vec<Option<[f64; 9]>>> {
    schema::shared(model)?;
    let net: Net = serde_json::from_value(model.clone())?;
    if net.version != 1 {
        return Err("expected archived v1 model".into());
    }
    let panel = rows
        .iter()
        .enumerate()
        .map(|(i, r)| example(i, r))
        .collect::<Result<Vec<_>>>()?;
    let physical = forward(&panel, &net, |_| true)?;
    Ok(panel
        .iter()
        .zip(physical)
        .map(|(r, p)| {
            let (x, d, b) = p?;
            r.evidence.predict(&net, x, d, b)
        })
        .collect())
}
#[test]
fn no_spin_or_synthetic_confidence() -> Result<()> {
    let mut row = json!({"view":"lead","club":"7 iron","values":{"axis_deg":null,"spin_rpm":null}});
    let y = [101., 15., 0., 80., 1., -2., 0., 20., 1., -5.];
    for (k, v) in INPUT.into_iter().zip(y) {
        row["values"][k] = json!(v);
    }
    let e = example(0, &row)?.evidence;
    assert_eq!(e.values, y);
    assert_eq!(e.source, ["estimated"; 10]);
    assert!(e.sigma.iter().all(|v| v.is_nan()));
    assert!(e.quality.is_none());
    assert_eq!(e.features(1).unwrap().len(), 57);
    row["club"] = json!("GW 50°");
    assert!(example(0, &row).is_err());
    Ok(())
}
