use super::*;
use std::path::PathBuf;
thread_local! {
    static BOUNDS:std::cell::RefCell<Vec<[[usize;2];2]>>=const {std::cell::RefCell::new(Vec::new())};
}
pub(super) fn record_bounds(bounds: [[usize; 2]; 2]) {
    BOUNDS.with_borrow_mut(|rows| rows.push(bounds));
}

#[test]
fn sensor_dims_everywhere_and_repeats() {
    let pixels = vec![sensor::linear(180); 25 * 50];
    for (gain, expected) in [(1., 180.), (0.25, 95.)] {
        let expose = || sensor::expose(&pixels, gain, &mut Rng::new(31), 3);
        let codes = expose();
        assert_eq!(codes, expose());
        assert!(codes.iter().any(|&p| p != codes[0]));
        assert!(
            (codes.iter().map(|&p| p as f64).sum::<f64>() / codes.len() as f64 - expected).abs()
                < 1.
        );
    }
}

fn target(pixel: P, radius: f64) -> Projection {
    Projection {
        pixel,
        radius,
        inside: true,
    }
}

#[test]
fn center_preserved_and_control_reads_independent() -> Result<()> {
    let mut frame = Frame::blank([W, H], [100; 3]);
    frame.pixels[12 * W + 72] = [180; 3];
    frame.pixels[12 * W + 56] = [70; 3];
    let mut data = json!({});
    paired(
        &mut data,
        &frame,
        target(P::new(72., 12.), 0.4),
        &mut Rng::new(4),
    )?;
    let r = &data["original"];
    assert_eq!(r["contrast"], 80.);
    assert_eq!(r["control_hits"], 1);
    assert_eq!(r["control_trials"], 24);
    assert_eq!(r["hit_fraction"], 1.);
    assert!(strip(&frame, P::new(10., 12.)).is_err());
    Ok(())
}

#[test]
fn only_alternate_calibration_sites_set_noise_threshold() {
    let mut r = [40.; 49];
    r[0] = 10.;
    for i in (1..49).step_by(2) {
        r[i] = 0.;
    }
    assert_eq!(measure(&[r])["hit_fraction"], 1.);
    for i in (1..49).step_by(4) {
        r[i] = 5.;
        r[i + 2] = -5.;
    }
    assert_eq!(measure(&[r])["hit_fraction"], 0.);
}

#[test]
fn overlap_breaks_the_prefix_without_removing_trials() {
    let rows=[(33,false,1.),(67,true,1.),(500,false,0.5),(533,false,0.75)].map(|(ms,overlap,fraction)|
        json!({"ms":ms,"club_overlap":overlap,"signal":{"hit_fraction":fraction,"control_hits":1,"control_trials":24}}));
    assert_eq!(
        summarize(&rows, "signal"),
        json!({"frames":4,"hits":2,"continuous_from_launch_ms":33,
        "late_frames":2,"late_hits":1,"control_hits":4,"control_trials":96})
    );
    let points = [P::ZERO, P::X, P::Y, P::ONE];
    for (x, expected) in [(0.5, true), (2.1, true), (2.3, false)] {
        assert_eq!(
            intersects(points.to_vec(), target(P::new(x, 0.5), 0.2)),
            expected
        );
    }
}

#[test]
fn projected_area_and_integrated_shutter() -> Result<()> {
    let path = [P::new(-1.2, 0.08), P::new(0., -0.24), P::new(1.2, 0.31)];
    for r in [0.39, 3.7] {
        let sphere = sensor::coverage(&path.map(|p| (p, r)))?;
        let area = sphere.iter().map(|v| v.0).sum::<f64>();
        assert!((area - std::f64::consts::PI * r * r).abs() < 0.04);
        for (a, l) in sphere {
            assert!((0.0..=1. + 1e-12).contains(&a) && l >= 0. && l <= ALBEDO * a);
        }
    }
    assert!(sensor::coverage(&path.map(|p| (p, 7.8))).is_err());
    Ok(())
}

#[test]
fn separate_ball_lighting_keeps_the_same_plate() -> Result<()> {
    let plate = Frame::blank([W, H], [210; 3]);
    let path = [target(P::new(72.33, 12.1), 0.5); 5];
    let mut row = json!({});
    controlled(&mut row, &plate, &path, &mut Rng::new(51))?;
    assert_eq!(row["lit"]["hit_fraction"], 1.);
    assert!(row["dim_blank"]["hit_fraction"].as_f64().unwrap() < 0.25);
    assert!(row["lit"]["contrast"].as_f64() > row["dim"]["contrast"].as_f64());
    Ok(())
}

fn compare(path: &str, actual: &Value, expected: &Value) {
    match expected {
        Value::Object(obj) => {
            assert_eq!(actual.as_object().unwrap().len(), obj.len(), "{path}");
            for (k, v) in obj {
                // These counts are checked against per-frame bounds below.
                if k != "control_hits" && k != "hit_fraction" {
                    compare(&format!("{path}/{k}"), &actual[k], v);
                }
            }
        }
        Value::Array(arr) => {
            assert_eq!(actual.as_array().unwrap().len(), arr.len(), "{path}");
            for (i, v) in arr.iter().enumerate() {
                compare(&format!("{path}/{i}"), &actual[i], v);
            }
        }
        Value::Number(num) => {
            let err = (num.as_f64().unwrap() - actual.as_f64().unwrap()).abs();
            assert!(err < 1e-8, "{path} got {actual} expected {expected}");
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}

#[test]
#[ignore = "requires LEAD_PACKAGE, LEAD_ROOM_FRAMES and LEAD_VENUE_VISIBILITY"]
fn archived_contrast_and_control_counts() -> Result<()> {
    let path = |var| PathBuf::from(std::env::var_os(var).unwrap());
    BOUNDS.with_borrow_mut(Vec::clear);
    let actual = report(
        &path("LEAD_PACKAGE").join("Release"),
        &path("LEAD_ROOM_FRAMES"),
    )?;
    let expected = super::super::read(&path("LEAD_VENUE_VISIBILITY"))?;
    // Compare both sets of integer counts to the same interval of possible
    // decisions at exact ties. Check each summary against its own frames,
    // keeping shot decisions, timing and every non-tied sample strict.
    let mut bands = BOUNDS.take().into_iter();
    let mut changed = 0usize;
    for venue in ["Fairway", "Range"] {
        for i in 0..33 {
            for (group, conditions) in [
                ("/venues", PAIRS.as_slice()),
                ("/controlled_light/venues", LIGHTS.map(|p| p.0).as_slice()),
            ] {
                for &name in conditions {
                    let [[target_min, target_max], [lo, hi]] = bands.next().unwrap();
                    let key = format!("{group}/{venue}/frames/{i}/{name}");
                    let fraction = |report: &Value| {
                        let frame = report.pointer(&key).unwrap();
                        let fraction = frame["hit_fraction"].as_f64().unwrap();
                        let count =
                            fraction * (frame["control_trials"].as_u64().unwrap() / 24) as f64;
                        assert_eq!(count.fract(), 0.);
                        assert!(
                            (target_min as f64..=target_max as f64).contains(&count),
                            "{key} got {count} outside {target_min}..{target_max}"
                        );
                        fraction
                    };
                    assert_eq!(fraction(&actual) > 0.5, fraction(&expected) > 0.5, "{key}");
                    let key = format!("{group}/{venue}/frames/{i}/{name}/control_hits");
                    let ours = actual.pointer(&key).unwrap().as_u64().unwrap() as usize;
                    let prior = expected.pointer(&key).unwrap().as_u64().unwrap() as usize;
                    assert!(
                        (lo..=hi).contains(&ours) && (lo..=hi).contains(&prior),
                        "{key} got {ours}, expected {prior}, bounds {lo}..{hi}"
                    );
                    changed += ours.abs_diff(prior);
                }
            }
        }
        for (group, conditions) in [
            ("/venues", PAIRS.as_slice()),
            ("/controlled_light/venues", LIGHTS.map(|p| p.0).as_slice()),
        ] {
            let key = format!("{group}/{venue}");
            for &name in conditions {
                for report in [&actual, &expected] {
                    let data = report.pointer(&key).unwrap();
                    let sum = data["frames"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|row| row[name]["control_hits"].as_u64().unwrap())
                        .sum::<u64>();
                    assert_eq!(data["summary"][name]["control_hits"], sum);
                }
            }
        }
    }
    assert!(bands.next().is_none());
    eprintln!("{changed} control count differences at exact intensity ties");
    compare("", &actual, &expected);
    Ok(())
}
