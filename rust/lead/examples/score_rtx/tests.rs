use super::*;

fn scene() -> V {
    json!({
        "id":"p00","camera":{"clock_hz":240,"pitch_deg":42,"roll_deg":3,"mount":"m1",
        "eye":[0,0,1.2],"focal":1300},
        "clip_id":"source_1","source_group":"sourceA","split":"dev","address_x":0.34,
        "address_y":0.61,"venue":"Fairway","carry_yd":5,
        "landing_m":[3.0*YARD, -4.0*YARD,0],"speed_mph":100,
        "frames":[{"tick":0,"ball_in_frame":true,"ball_px":[1.5,2.5]},
                  {"tick":1,"ball_in_frame":true,"ball_px":[15.5,21.5]}],
        "first_frame":42,"last_frame":43,"impact_frame":42
    })
}

#[test]
fn compare_radial_carry_and_signed_landing() {
    let r = json!({"flight":{"carryYards":5,"sideYards":3}});
    let t = scene();
    let e = errors(&r, &t).unwrap();
    assert_eq!(e["carry_yd"], 0.);
    assert!((e["side_yd"] - 7.).abs() < 1e-9);
    assert!((e["forward_yd"] - 1.).abs() < 1e-9);
    assert!((e["landing_2d_yd"] - 50f64.sqrt()).abs() < 1e-9);
    let err = errors(&json!({"flight":{"carryYards":2,"sideYards":3}}), &t);
    assert!(err.is_err());
    assert_eq!(signed_error("direction_deg", 179., -179.), -2.);
    assert_eq!(signed_error("speed_mph", 105., 100.), 5.);
}

#[test]
fn absent_data_and_indoor_endpoints_are_not_zero_errors() {
    let mut t = scene();
    let r = json!({"flight":{"carryYards":5,"sideYards":3},"launch":{"mph":102}});
    t["background_swap"] = json!(true);
    let e = errors(&r, &t).unwrap();
    assert_eq!(e.len(), 1);
    assert_eq!(e["speed_mph"], 2.);
    let truth = Map::from([("p00".to_string(), t)]);
    let a = score_row("wide", "p00", &V::Null, r, &truth).unwrap();
    let b = score_row(
        "wide",
        "p00-2",
        &V::Null,
        json!({"stage":"no_read"}),
        &truth,
    )
    .unwrap();
    let v = report(&[&a, &b]);
    assert_eq!(v["counts"]["n"], 2);
    assert_eq!(v["counts"]["flight"], 1);
    assert_eq!(v["counts"]["endpoints_eligible"], 0);
    assert_eq!(v["errors"]["speed_mph"]["n"], 1);
    assert_eq!(v["errors"]["speed_mph"]["mae"], 2.);
    assert_eq!(v["errors"]["landing_2d_yd"], json!({"n":0}));
}

#[test]
fn native_centers_correct_clock_and_ignore_duplicates() {
    let t = scene();
    let offset = 0.003 * ((10.5 + 0.5) / 540. - 0.5);
    let obs = json!({"pixel":{"x":7.5,"y":10.5},"time":offset});
    let r = json!({"clip_t0":1000.,"impact_frame":0.24,"height_m":1.25,
        "lock":{"x":0.5,"y":1},"live":{"event":1000.+1./240.,"readout":0.003,
        "observations":[obs,obs,{"time":offset+0.0009,"pixel":{"x":18,"y":10.5}}]}});
    assert_eq!(track(&r, &t), Some((1, 0.)));
    let e = errors(&r, &t).unwrap();
    assert_eq!(e["impact_ms"], 1.);
    assert!((e["height_cm"] - 5.).abs() < 1e-9);
    assert_eq!(e["ball_center_px"], 0.);
}

#[test]
fn guard_sensor_and_input_mismatches() {
    let truth = Map::from([("p00".to_string(), scene())]);
    for r in [
        json!({"input_frames":1}),
        json!({"pitch_deg":45.}),
        json!({"roll_deg":0}),
        json!({"focal":1500}),
    ] {
        assert!(score_row("stock", "p00", &V::Null, r, &truth).is_err());
    }
    assert!(score_row("stock", "other", &V::Null, V::Null, &truth).is_err());
}

#[test]
fn negatives_are_not_scored_as_swings() {
    let truth = Map::from([("p00".to_string(), scene())]);
    let r = json!({"launch":{"mph":80.},"triggered":true});
    let s = score_row("stock", "p00-still", &json!({"stationary":true}), r, &truth).unwrap();
    assert!(s.flags["negative"]);
    assert!(s.errors.is_empty());
    assert!(!s.groups().iter().any(|(k, _)| *k == "positive"));
    let view = report(&[&s]);
    assert_eq!(view["counts"]["false_trigger"], 1);
    assert_eq!(view["counts"]["false_launch"], 1);
}

#[test]
fn pair_only_common_cases_and_emitted_metrics() {
    let truth = Map::from([("p00".to_string(), scene())]);
    let make =
        |p: &str, id: &str, r: V| score_row(p, id, &json!({"truth_id":"p00"}), r, &truth).unwrap();
    let a = make("stock", "1", json!({"ready":true,"launch":{"mph":105.}}));
    let b = make("wide", "1", json!({"ready":true,"launch":{"mph":98.}}));
    let c = make("stock", "2", json!({"stage":"missing_result"}));
    let d = make("wide", "2", json!({"ready":true,"launch":{"mph":190.}}));
    let e = make("stock", "3", json!({"ready":true}));
    let f = make("wide", "3", json!({"ready":false}));
    let g = make("wide", "4", json!({"ready":true}));
    let report = matched(&[&a, &c, &e], &[&b, &d, &f, &g]);
    assert_eq!(report["common_n"], 3);
    assert_eq!(report["second_only"], 1);
    assert_eq!(report["counts"]["ready_gained"], 1);
    assert_eq!(report["counts"]["ready_lost"], 1);
    assert_eq!(report["paired_errors"]["speed_mph"]["n"], 1);
    assert_eq!(report["paired_errors"]["speed_mph"]["mae_change"], -3.);
}

#[test]
fn count_active_replay_at_nominal_impact_even_if_initial_input_empty() {
    let r = json!({"clip_t0":1234., "club_head_points":0, "replay":{"frames":[
        {"time":1234., "head":{"x":100,"y":200},"shaftDegrees":90},
        {"time":1234.+1./240., "head":{"x":115,"y":200}},
        {"time":1234.+2./240.}
    ]}});
    let info = replay(&r, &scene());
    assert_eq!((info.head, info.shaft, info.at_impact), (2, 1, true));
}
