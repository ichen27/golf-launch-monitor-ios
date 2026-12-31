use super::*;
fn lens() -> Result<Camera> {
    Camera::read(
        &json!({"eye":[-2,0,1],"width":960,"height":540,"matrix":[[0,1,0],[0,0,1],[1,0,0]],"focal":600}),
    )
}
#[test]
fn coordinate_signs_and_fractional_keys() -> Result<()> {
    let c = lens()?;
    for (point, pixel, depth) in [
        ([0., 0., 1.], [479.5, 269.5], 2.),
        ([0., 0.2, 1.2], [539.5, 209.5], 2.),
        ([2., 0., 0.], [479.5, 419.5], 4.),
        ([0., -2., 1.], [-120.5, 269.5], 2.),
    ] {
        let p = V::from_array(point);
        assert!(c.project(p)?.abs_diff_eq(P::from_array(pixel), 1e-8));
        assert_eq!(c.axes.z_axis.dot(p - c.eye), depth)
    }
    assert!(c.project(-V::X * 2.).is_err());
    assert!(
        P::from_array(angles(V::new(1., 1., -2f64.sqrt()))).abs_diff_eq(P::new(45., -45.), 1e-10)
    );
    let mut bad = c.json();
    bad["matrix"] = json!([[-1, 0, 0], [0, -1, 0], [0, 0, -1]]);
    assert!(Camera::read(&bad).is_err());
    let offsets: [f64; 8] = std::array::from_fn(|i| (i as f64 - 3.5) * 0.00025);
    let times = clock(offsets)?;
    assert_eq!([times[0].0, times[12].0, times[24].0], [-0.05, 0., 0.05]);
    assert_eq!(times[12].1, offsets);
    for bad in [
        [0.; 8],
        offsets.map(|x| x * 8.),
        [f64::NAN; 8],
        offsets.map(|x| -x),
    ] {
        assert!(clock(bad).is_err())
    }
    let scene = Scene::parse(
        json!({"impact":20,"fps":240,"ball_m":[1,RADIUS,0.8],"velocity_mps":[35,10,2]}),
        r#"#usda 1.0
(
startTimeCode = 0
endTimeCode = 40
timeCodesPerSecond = 240
metersPerUnit = 1
upAxis = "Y"
)
def Xform "Equipment" {
double3 xformOp:translate.timeSamples = {
0: (-1, 1, 0.8),
40: (3, 1, 0.8)
}
    def Xform "Head" {
        def Mesh "Grooves" {
point3f[] points = [(0,-0.02,-0.02),(0,0.02,-0.02),(0,0.02,0.02),(0,-0.02,0.02)]
        }
    }
    def Xform "Shaft" {
        def Mesh "Butt" {
point3f[] points = [(0,0,0.1)]
        }
        def Mesh "Grip" {
point3f[] points = [(0,0,-0.15)]
        }
        def Mesh "Hosel" {
point3f[] points = [(0,0,-0.8)]
        }
    }
}
"#,
    )?;
    let hit = scene.row(c, 12, -1, 0.)?;
    for (key, x) in [
        ("clubhead_x_m", 0.),
        ("clubhead_speed_mps", 24.),
        ("face_deg", 0.),
        ("grip_end_y_m", -0.15),
        ("ball_z_m", RADIUS),
        ("ball_vy_mps", 2.),
    ] {
        assert!((number(&hit[key])? - x).abs() < 1e-7)
    }
    let sample = scene.row(c, 12, 0, offsets[0])?;
    assert!((number(&sample["clubhead_x_m"])? - 24. * offsets[0]).abs() < 1e-7);
    assert_eq!(scene.row(c, 12, 3, offsets[3])?["ball_speed_mps"], 0.);
    assert!(number(&scene.row(c, 12, 4, offsets[4])?["ball_speed_mps"])? > 0.);
    assert!(
        (number(&scene.row(c, 13, -1, 1. / FPS)?["ball_vz_mps"])? - 10. + 9.81 / FPS).abs() < 1e-8
    );
    Ok(())
}
fn verify(path: &Path, made: &[Value]) -> Result<()> {
    let expected = read_csv(path)?;
    assert_eq!(made.len(), expected.len());
    let mut gaps = [0f64; 4];
    for (a, b) in made.iter().zip(&expected) {
        for k in KEYS.split(',') {
            let gap = (number(&a[k])? - number(&b[k])?).abs();
            let unit = if k.ends_with("_px") {
                0
            } else if k.ends_with("_deg") {
                1
            } else if k.ends_with("_mps") {
                2
            } else {
                3
            };
            gaps[unit] = gaps[unit].max(gap);
        }
    }
    eprintln!(
        "{} label rows max differences px/deg/mps/other {gaps:?}",
        made.len()
    );
    assert!(gaps[0] < 0.0002 && gaps[1] < 0.0001 && gaps[2] < 0.00005 && gaps[3] < 1e-6);
    Ok(())
}
#[test]
#[ignore = "private landscape, matched portrait and USD stages"]
fn archived_labels() -> Result<()> {
    let root = rig::pose::archive()?.0;
    let dir = root.with_file_name("range-camera-20261218");
    let temp = tempfile::tempdir().map_err(error)?;
    let centers = export(&dir, &read(&dir.join("plan.json"))?, temp.path())?;
    verify(&dir.join("answers/labels.csv"), &centers)?;
    verify(
        &dir.join("answers/samples.csv"),
        &read_csv(&temp.path().join("samples.csv"))?,
    )?;
    let folder = root.with_file_name("range-matched-20261218");
    let scene = Scene::open(&folder)?;
    let cameras = read(&folder.join("cameras.json"))?;
    for style in STYLES {
        let burst = scene.burst(&cameras[style], &schedule(&scene.shot, style, false)?)?;
        verify(&folder.join(style).join("burst.csv"), &burst)?;
    }
    Ok(())
}
