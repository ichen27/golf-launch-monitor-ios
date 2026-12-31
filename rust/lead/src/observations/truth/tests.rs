use super::*;

fn delivery() -> Delivery {
    Delivery {
        club_mph: 90.,
        attack_deg: 0.,
        path_deg: 0.,
        face_deg: 0.,
        loft_deg: 10.,
        toe_mm: 5.,
        high_mm: -2.,
    }
}

#[test]
fn named_front_rim_and_material_point_use_the_same_axes() {
    for name in ["tsi3", "stealth_plus", "pro241"] {
        let h = Head::new(name, delivery()).unwrap();
        let get = |name: &str| h.points.iter().find(|p| p.0 == name).unwrap().1;
        assert!((get("toe") - get("heel")).dot(-h.axes.y_axis) > 0.08);
        assert!((get("top_edge") - get("leading_edge")).dot(h.axes.z_axis) > 0.04);
        assert!((h.axes.transpose() * (h.strike - h.center))
            .abs_diff_eq(DVec3::new(0., -0.005, -0.002), 1e-10));
        assert!((h.butt - h.hosel).normalize().abs_diff_eq(DVec3::Z, 1e-10));
        assert!(h
            .rim
            .iter()
            .all(|p| (*p - h.center).dot(h.axes.x_axis).abs() < 1e-8));
    }
    assert!(Head::new("other", delivery()).is_err());
}

#[test]
fn rolling_rows_and_phase_shifts_are_incompatible() {
    let mut f = json!({"tick":0,"hit":true,"readout_s":0.0,"exposure_s":0.0,
        "time_s":0.0,"club_row_s":0.0,"ball_row_s":0.0});
    clock(&f, 0).unwrap();
    assert!(clock(&f, 1).is_err());
    for k in [
        "time_s",
        "club_row_s",
        "ball_row_s",
        "readout_s",
        "exposure_s",
    ] {
        f[k] = json!(0.00001);
        assert!(clock(&f, 0).is_err());
        f[k] = json!(0.);
    }
}

#[test]
fn projection_alone_never_labels_visibility() {
    let old = json!({"view":"lead","landscape":true,"lens":"ultraWide","sensor_size":[1920,1080],
          "clock_hz":240,"width":960,"height":540,"cx":479.5,"cy":269.5,
          "focal":360.38961669234845,"horizontal_fov_deg":106.20069885253906,
          "eye":[0.25,0.8,0.95],"matrix":[[1,0,0],[0,-0.8,0.6],[0,-0.6,-0.8]],"roll_deg":0.});
    let c = Camera::new(&camera_main::configure(&old).unwrap()).unwrap();
    let front = point(&c, DVec3::ZERO);
    assert_eq!(front["in_frame"], true);
    assert!(front["visible"].is_null());
    let behind = point(&c, DVec3::Z * 10.);
    assert!(behind["px"].is_null());
    assert_eq!(behind["in_frame"], false);
    assert_eq!(angle(Some([50., 100.]), Some([50., 20.])), Some(-90.));
    assert_eq!(angle(Some([50., 100.]), None), None);
    let f = json!({"club_px":front["px"],"club_m":front["world_m"]});
    check(&c, &f, "club", DVec3::ZERO, 2).unwrap();
    assert!(check(&c, &f, "club", DVec3::X * 0.001, 2).is_err());
}
