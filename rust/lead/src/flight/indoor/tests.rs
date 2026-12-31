use super::*;
use crate::flight::position;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[test]
fn subframe_bounce_energy_and_return_to_rest() {
    for surface in [HOME, BAY] {
        let start = 336.3;
        let path = Return::solve(
            start,
            V::new(2., -0.8, 1.02),
            V::new(36., 0., 12.),
            -V::X,
            surface,
            0.02,
        )
        .unwrap();
        let v = 12. * surface.tangent_retained;
        let fall = (v + (v * v + 2. * G).sqrt()) / G;
        assert!((path.contacts[1].tick - start - fall * FPS).abs() < 1e-10);
        assert!(path.contacts.last().unwrap().tick < path.tick);
        assert_eq!(path.samples.len(), path.tick.ceil() as usize - 337 + 2);
        assert_eq!(path.samples.last(), Some(&path.p));
        assert_eq!(path.samples[path.samples.len() - 2], path.p);
        assert_eq!(path.p.z, 0.02);
        assert!(path.samples.windows(2).all(|p| p[1].x <= p[0].x));
        assert!(path
            .contacts
            .iter()
            .all(|c| c.after.length() < c.before.length()));
        assert!(Return::solve(start, V::Z, V::X, V::X, surface, 0.02).is_err());
        assert!(Return::solve(start, V::ZERO, V::X, -V::X, surface, 0.02).is_err());
    }
}

fn package() -> PathBuf {
    PathBuf::from(env::var_os("LEAD_PACKAGE").expect("set LEAD_PACKAGE"))
}

#[test]
#[ignore = "requires original NativeSweep Release in LEAD_PACKAGE and native usdcat"]
fn reference_room_obstacles_and_bowed_screen() {
    let rooms = PilotRooms::load(&package()).unwrap();
    assert!(rooms.anchor("Course").is_err());
    for room in [&rooms.home, &rooms.bay] {
        let path = &room.reference;
        let (first, mesh) = room.first_hit(path).unwrap();
        let returned = room.rebound(path).unwrap();
        let hit = &returned.contacts[0];
        assert!(hit.after.x < 0. && hit.after.x > -2.);
        assert_eq!(returned.p.z, room.floor + R);
        assert!(returned.samples.iter().all(|p| p.z >= returned.p.z - 1e-8));
        if room.surface.barrier == HOME.barrier {
            assert_eq!(mesh.name, "Side_rail");
            assert!(hit.tick < first);
            assert!((hit.position.x + R - 2.).abs() < 1e-8);
            assert!(returned.samples.iter().all(|p| p.x + R <= 2. + 1e-8));
        } else {
            assert_eq!(mesh.name, "Projected_fairway");
            assert_eq!(first, hit.tick);
            assert!(((first - IMPACT as f64) / FPS - 0.090).abs() < 0.0005);
            let (_, normal) = room.wall(path).unwrap();
            assert!(normal.x < -0.9 && normal.distance(-V::X) > 0.001);
        }
    }
}

fn read(file: &Path) -> Value {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

// Recompute each trajectory from the archived launch and fit. The expected
// trajectory is loaded after prediction and never supplies a collision time.
#[test]
#[ignore = "requires LEAD_PACKAGE, native usdcat and original Lead pilot in LEAD_RUNS"]
fn four_venue_pilot() {
    let rooms = PilotRooms::load(&package()).unwrap();
    let runs = PathBuf::from(env::var_os("LEAD_RUNS").expect("set LEAD_RUNS"));
    let bundle = read(&runs.join("lead-fit-02/fit.json"));
    let pilot = runs.join("lead-scenes-01");
    let mut counts = [0; 5];
    let mut samples = 0;
    let mut max_error = [0_f64; 5];
    for entry in read(&pilot.join("collection.json"))["cases"]
        .as_array()
        .unwrap()
    {
        let id = entry["id"].as_str().unwrap();
        let dir = pilot.join("scenes").join(id);
        let scene = read(&dir.join("scene.json"));
        let venue = scene["venue"].as_str().unwrap();
        let hit = scene["hit"].as_bool().unwrap();
        counts[if hit {
            ["Fairway", "Range", "Home", "Bay"]
                .iter()
                .position(|&v| v == venue)
                .unwrap()
        } else {
            4
        }] += 1;
        let shot = hit.then(|| {
            serde_json::from_value(scene["club"]["separation_mph_deg_deg_rpm_deg"].clone()).unwrap()
        });
        let got = rooms
            .path_for(&bundle, &scene, shot)
            .unwrap_or_else(|why| panic!("{id}: {why}"));
        let expected = read(&dir.join("trajectory.json"));
        assert_eq!(got["phases"], expected["phases"], "{id}");
        assert_eq!(got["materials"], expected["materials"], "{id}");
        for field in ["surface", "ground_model", "air_model", "net_m"] {
            assert_eq!(
                got["environment"][field], expected["environment"][field],
                "{id}"
            );
        }
        for key in ["times_s", "positions_m", "events"] {
            let actual = got[key].as_array().unwrap();
            let wanted = expected[key].as_array().unwrap();
            assert_eq!(actual.len(), wanted.len(), "{id} {key}");
            for (a, b) in actual.iter().zip(wanted) {
                if key == "times_s" {
                    max_error[0] =
                        max_error[0].max((a.as_f64().unwrap() - b.as_f64().unwrap()).abs());
                    samples += 1;
                } else if key == "positions_m" {
                    max_error[1] =
                        max_error[1].max(vector(a).unwrap().distance(vector(b).unwrap()));
                } else {
                    assert_eq!(a["object"], b["object"], "{id}");
                    assert_eq!(a["kind"], b["kind"], "{id}");
                    max_error[0] = max_error[0]
                        .max((a["time_s"].as_f64().unwrap() - b["time_s"].as_f64().unwrap()).abs());
                    max_error[1] = max_error[1].max(
                        vector(&a["position_m"])
                            .unwrap()
                            .distance(vector(&b["position_m"]).unwrap()),
                    );
                    for field in ["incoming_mps", "outgoing_mps"] {
                        max_error[2] = max_error[2].max(
                            vector(&a[field])
                                .unwrap()
                                .distance(vector(&b[field]).unwrap()),
                        );
                    }
                }
            }
        }
        if hit {
            let a = &got["summary"];
            let b = &expected["summary"];
            max_error[3] = max_error[3]
                .max((a["rest_s"].as_f64().unwrap() - b["rest_s"].as_f64().unwrap()).abs());
            max_error[1] = max_error[1].max(
                vector(&a["rest_m"])
                    .unwrap()
                    .distance(vector(&b["rest_m"]).unwrap()),
            );
        }
        for frame in scene["frames"].as_array().unwrap() {
            let p = position(&got, frame["ball_row_s"].as_f64().unwrap()).unwrap();
            max_error[4] =
                max_error[4].max(V::from_array(p).distance(vector(&frame["ball_m"]).unwrap()));
        }
    }
    eprintln!("Fairway, Range, Home, Bay, practice {counts:?}, {samples} keys, maximum differences in event s, position m, impulse velocity m/s, rest s, camera row m: {max_error:?}");
    assert_eq!(counts, [7, 6, 7, 4, 8]);
    for (diff, limit) in max_error.into_iter().zip([1e-7, 1e-7, 1e-7, 1e-7, 1e-8]) {
        assert!(diff < limit);
    }
}

#[test]
#[ignore = "requires the archived NativeSweep delivery offsets and rebound paths in LEAD_PACKAGE"]
fn all_coupled_indoor_variants() {
    let rooms = PilotRooms::load(&package()).unwrap();
    assert!(rooms.rebound("Range", None, 0.).is_err());
    assert!(rooms.rebound("Bay", Some(&[[0.; 3]; 372]), 0.).is_err());
    assert!(rooms.indoor_contact("Fairway").unwrap().is_none());
    let variants = package().join("Variants");
    let plan = read(&variants.join("plan.json"));
    let mut cases = 0;
    let mut max_error = [0_f64; 3];
    for row in plan["shots"].as_array().unwrap() {
        let id = row["id"].as_str().unwrap();
        let flight = read(&variants.join(format!("{id}-flight.json")));
        let offsets: Vec<[f64; 3]> = serde_json::from_value(flight["positions_m"].clone()).unwrap();
        for venue in ["Home", "Bay"] {
            let file = variants.join(format!("{id}-{venue}.json"));
            if !file.exists() {
                continue;
            }
            let actual = rooms
                .rebound(
                    venue,
                    Some(&offsets),
                    row["tee_m"].as_f64().unwrap_or_default(),
                )
                .unwrap_or_else(|e| panic!("{id} {venue}: {e}"));
            let expected = read(&file);
            for field in ["fps", "impact", "materials", "changed_objects", "floor_z_m"] {
                assert_eq!(actual[field], expected[field], "{id} {venue} {field}");
            }
            max_error[0] = max_error[0].max(
                (actual["rest_tick"].as_f64().unwrap() - expected["rest_tick"].as_f64().unwrap())
                    .abs(),
            );
            for field in ["positions_m", "contacts"] {
                let a = actual[field].as_array().unwrap();
                let b = expected[field].as_array().unwrap();
                assert_eq!(a.len(), b.len(), "{id} {venue} {field}");
                for (a, b) in a.iter().zip(b) {
                    if field == "positions_m" {
                        max_error[1] =
                            max_error[1].max(vector(a).unwrap().distance(vector(b).unwrap()));
                    } else {
                        assert_eq!(a["object"], b["object"]);
                        max_error[0] = max_error[0]
                            .max((a["tick"].as_f64().unwrap() - b["tick"].as_f64().unwrap()).abs());
                        for key in ["before_mps", "after_mps"] {
                            max_error[2] = max_error[2]
                                .max(vector(&a[key]).unwrap().distance(vector(&b[key]).unwrap()));
                        }
                    }
                }
            }
            cases += 1;
        }
    }
    eprintln!("{cases} room returns, max tick, position m, velocity m/s error {max_error:?}");
    assert_eq!(cases, 84);
    assert!(max_error[0] < 1e-5 && max_error[1] < 1e-7 && max_error[2] < 1e-7);
}
