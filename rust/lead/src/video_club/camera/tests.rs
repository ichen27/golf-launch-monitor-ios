use super::*;
use crate::{impact::contact::random::Rng, npz::Writer};
fn camera(yaw: f64) -> Value {
    let r = M::from_rotation_z((-7_f64).to_radians())
        * M::from_rotation_x(11_f64.to_radians())
        * M::from_rotation_y(yaw.to_radians());
    json!({"right":r.row(0).to_array(),"up":r.row(1).to_array(),"toward":r.row(2).to_array(),"scale":243.2,"center":[671,602]})
}
fn samples() -> Result<(Vec<[V; 13]>, Vec<Observations>)> {
    let mut rng = Rng::new(482);
    let mut points = vec![];
    let mut observations = vec![];
    for _ in 0..7 {
        let row = [
            1.4, 1.4, 1.1, 1.1, 0.85, 0.85, 0.89, 0.89, 0.49, 0.49, 0.08, 0.08, 1.61,
        ]
        .map(|y| V::from_array(from_fn(|_| rng.normal() * 0.14)) + y * V::Y);
        let uv = projection::project(&row, &camera(35.), false)?;
        let mut observed = [[0.; 7]; 33];
        for p in &mut observed {
            p[5..].fill(1.);
        }
        for (index, &id) in LANDMARKS.iter().enumerate() {
            observed[id][3..5].copy_from_slice(&uv[index].to_array());
        }
        for p in &mut observed[7..=8] {
            p[3..5].copy_from_slice(&uv[12].to_array());
        }
        points.push(row);
        observations.push(observed);
    }
    Ok((points, observations))
}
#[test]
fn orthography_and_camera_recovery() -> Result<()> {
    let axis = json!({"right":[1,0,0],"up":[0,1,0],"scale":10,"center":[700,500]});
    assert_eq!(
        projection::project(&[V::Z, V::X + V::Y], &axis, false)?,
        [P::new(700., 500.), P::new(710., 490.)]
    );
    let (points, _) = samples()?;
    let x = points.as_flattened();
    let weights = vec![1.; x.len()];
    for yaw in [-90., 19., 89., 171.] {
        let expected = camera(yaw);
        let pixels = projection::project(x, &expected, false)?;
        let view = fit_camera(x, &pixels, &weights, 370., None)?;
        for k in ["right", "up", "toward"] {
            assert!(vector(&view[k])?.abs_diff_eq(vector(&expected[k])?, 1e-6));
        }
        assert!((number(&view["scale"])? - 243.2).abs() < 1e-6);
        assert!(point(&view["center"])?.abs_diff_eq(P::new(671., 602.), 1e-6));
        assert!(vector(&view["right"])?
            .cross(vector(&view["up"])?)
            .abs_diff_eq(vector(&view["toward"])?, 1e-8));
    }
    Ok(())
}
#[test]
fn optional_floor_changes_only_low_view() -> Result<()> {
    let (points, _) = samples()?;
    let x = points.as_flattened();
    let weights = vec![1.; x.len()];
    for low in [false, true] {
        let mut expected = camera(28.);
        if low {
            for k in ["up", "toward"] {
                expected[k] = json!((-vector(&expected[k])?).to_array());
            }
        }
        let pixels = projection::project(x, &expected, false)?;
        let fit = fit_camera(x, &pixels, &weights, 350., Some(2.))?;
        let eye = vector(&fit["toward"])?;
        if low {
            assert!((eye.y - 2_f64.to_radians().sin()).abs() < 1e-7);
        } else {
            assert!(eye.abs_diff_eq(vector(&expected["toward"])?, 1e-7));
        }
        assert!(fit_camera(x, &pixels, &weights, 350., Some(90.)).is_err());
    }
    Ok(())
}
#[test]
fn noise_missing_frames_and_unpaired_wrist() -> Result<()> {
    let (points, mut obs) = samples()?;
    let x = points.as_flattened();
    let uv = projection::project(x, &camera(-28.), false)?;
    let mut pixels = uv.clone();
    let mut weights = vec![1.; x.len()];
    for p in &mut pixels[..3] {
        *p += 600.;
    }
    pixels[4] = P::NAN;
    weights[5..10].fill(0.);
    for p in &mut pixels[5..10] {
        *p -= 80.;
    }
    let fit = fit_camera(x, &pixels, &weights, 375., None)?;
    assert!(
        percentile(
            projection::project(x, &fit, false)?
                .iter()
                .zip(uv)
                .map(|(p, q)| p.distance(q))
                .collect(),
            0.5
        )? < 2.
    );
    obs[1] = [[f64::NAN; 7]; 33];
    obs[3][15][5] = 0.01;
    let keys = [0, 2, 4, 6, 8, 10, 12];
    let fit = fit_motion(&points, &obs, &keys, 6, None)?;
    assert_eq!(fit["samples"], 6);
    assert_eq!(fit["wrist_samples"], 5);
    assert!(fit["impact_wrist_px"].is_null());
    assert!(number(&fit["p90_px"])? < 1e-5);
    assert!(fit_motion(&points, &obs, &[6, 5, 4, 3, 2, 1, 0], 6, None).is_err());
    assert!(fit_camera(&[V::ZERO; 9], &[P::ZERO; 9], &[1.; 9], 200., None).is_err());
    for p in obs.iter_mut().flatten() {
        p[5] = 0.;
    }
    assert!(fit_motion(&points, &obs, &keys, 6, None).is_err());
    Ok(())
}
#[test]
fn aligned_source_frames_and_crop() -> Result<()> {
    let (points, obs) = samples()?;
    let tmp = tempfile::tempdir().map_err(error)?;
    let path = tmp.path().join("observed.npz");
    let mut w = Writer::create(&path)?;
    let keys = [0, 2, 4, 6, 8, 10, 12];
    w.float_array("obs", &[7, 33, 7], obs.as_flattened().as_flattened())?;
    w.integers("frame", &keys.map(|i| i as i64 + 173))?;
    w.integers("crop", &[180, 20, 1000, 719])?;
    w.finish()?;
    let fit = |n| {
        fit_clip_with(
            &json!({"source_start":173,"frames":n,"impact_key":8}),
            &path,
            [1280, 720],
            None,
            |k| {
                assert_eq!(k, keys);
                Ok(points.clone())
            },
        )
    };
    let row = fit(13)?;
    assert!(point(&row["center"])?.abs_diff_eq(P::new(671., 602.), 1e-5));
    assert!(number(&row["impact_wrist_px"])? < 1e-5);
    assert_eq!(row["crop"], json!([180, 20, 1000, 719]));
    assert!(fit(12).is_err());
    Ok(())
}
