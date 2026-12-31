//! Public driver sensitivity check. This is a reconstruction of plots in
//! Lyu et al. (2018), figures 3b and 4b, not the current flight calibration.
use super::{Result, PI, V};
use crate::{
    launch::{simulate, Air, RADIUS},
    portrait::views::offset_strike,
};
use serde_json::{json, Value};

pub fn kk(speed: f64, ratio: f64) -> (f64, f64) {
    let re = (speed * 2. * RADIUS / 1.55e-5).clamp(50000., 200000.);
    let low = 1.29e-10 * re.powi(2) - 2.59e-5 * re + 1.50;
    let high = 1.91e-11 * re.powi(2) - 5.40e-6 * re + 0.56;
    let weight = ((re - 75000.) / 25000.).clamp(0., 1.);
    let s = ratio.min(0.32);
    (low * (1. - weight) + high * weight, 1.99 * s - 3.25 * s * s)
}
fn strike(mm: i32) -> Result<[V; 4]> {
    offset_strike(
        45. * V::X,
        V::X,
        0.203,
        V::new(0.0003, 0.0003, 0.00045),
        V::new(0.04, mm as f64 * 0.001, 0.),
        0.8,
        0.22,
    )
}
fn round(v: f64) -> f64 {
    (v * 100.).round_ties_even() / 100.
}
pub fn benchmark() -> Result<Value> {
    let shots = [
        [71.5 / 0.44704, 6., 0., 3000., 0.],
        [160., 12., 0., 2500., 0.],
        [175., 11., 0., 2400., 0.],
    ];
    let mut carry = json!({});
    for (key, law) in [
        ("default", Air::default()),
        ("kk_reconstruction", Air::Law(&kk)),
    ] {
        let mut meters = vec![];
        for shot in shots {
            meters.push(round(
                simulate(shot, law, 0.01, 0., None)?.landing[0] * 0.9144,
            ))
        }
        carry[key] = json!(meters);
    }
    let mut sweep = vec![];
    for mm in [-20, -10, 0, 10, 20] {
        let [ball, spin, ..] = strike(mm)?;
        sweep.push(json!({"offset_mm":mm,"mph":round(ball.length()/0.44704),"vertical_spin_rpm":round(spin.z*30./PI)}));
    }
    Ok(
        json!({"launch_mph_deg_dir_rpm_axis":shots,"paper_first_case_m":268,"source":"https://doi.org/10.3390/proceedings2060238","carry_m":carry,"strike_sweep":sweep}),
    )
}
pub fn run(args: &[String]) -> Result<()> {
    if !args.is_empty() {
        return Err("field-physics takes no arguments".into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&benchmark()?).map_err(|e| e.to_string())?
    );
    Ok(())
}
#[test]
fn driver_profile_and_conserved_impulses() -> Result<()> {
    let report = benchmark()?;
    let original: Value = serde_json::from_str(include_str!(
        "../../../../../examples/validation/physics.json"
    ))
    .unwrap();
    assert_eq!(report["carry_m"], original["carry_m"]);
    assert_eq!(report["strike_sweep"], original["strike_sweep"]);
    assert!((report["carry_m"]["kk_reconstruction"][0].as_f64().unwrap() - 268.).abs() < 3.);
    for mm in [-20, 20] {
        let [ball, spin, head, omega] = strike(mm)?;
        let arm = V::new(0.04, mm as f64 * 0.001, 0.);
        let impulse = ball * 0.04593;
        let angular = (arm + RADIUS * V::X).cross(impulse)
            + spin * (0.4 * 0.04593 * RADIUS * RADIUS)
            + omega * V::new(0.0003, 0.0003, 0.00045);
        assert!((0.203 * (head - 45. * V::X) + impulse).length() < 1e-10);
        assert!(angular.length() < 1e-10);
        assert!(spin.z * arm.y < 0. && impulse.length() < 0.203 * 45.);
    }
    Ok(())
}
