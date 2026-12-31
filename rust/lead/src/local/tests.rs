use super::*;
use crate::camera;

#[test]
fn pose_and_sensor_projection() -> Result<()> {
    let origin = [0.025, -0.79, 0.];
    let mut rng = Rng::new(215);
    for close in [false, true] {
        let cam = camera::sample(|| rng.uniform(), 0.01, close)?;
        let project = camera::Camera::new(&cam)?;
        let matrix = lens(&cam, origin)?;
        for p in [[0., 0., 0.031335], [0.1, 0.06, 0.08], [0.01, -0.09, 0.14]] {
            let clip =
                matrix * (DVec3::from_array(origin) + SIGN * DVec3::from_array(p)).extend(1.);
            assert!(clip.z.abs() < clip.w);
            let [x, y, _] = project.project(p);
            assert!(((1. + clip.x / clip.w) * 480. - 0.5 - x).abs() < 1e-10);
            assert!(((1. - clip.y / clip.w) * 270. - 0.5 - y).abs() < 1e-10);
        }
    }
    Ok(())
}

#[test]
fn row_overlap_and_radiometric_integration() -> Result<()> {
    let bins = schedule(2, 1., 2., 3)?;
    assert_eq!(bins[0].weights, [0.5, 0.]);
    assert_eq!(bins[2].weights, [0., 0.5]);
    assert_eq!(schedule(2, 1., -2., 3)?[0].weights, bins[2].weights);
    assert!(schedule(540, 0.1, 1., 3).is_err());
    assert!(schedule(540, f64::NAN, 1., 3).is_err());
    let mut total = [[0.; 3]; 2];
    for (i, bin) in bins.iter().enumerate() {
        accumulate(
            &mut total,
            &[[if i == 0 { 255 } else { 0 }; 3]; 2],
            &bin.weights,
        )?;
    }
    assert_eq!(sensor_luma_with_noise(&total, 42, 0, 0.), [180, 0]);
    assert!(accumulate(&mut total, &[[0; 3]; 2], &[-1.]).is_err());
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "private 17-clip review requires NativeSweep and macOS OpenGL"]
fn archived_review() -> Result<()> {
    use crate::{dataset, pilot::Pilot};
    use std::{fs, path::PathBuf};
    let root = PathBuf::from(std::env::var_os("LEAD_RUNS").unwrap());
    let package = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
    let pilot = Pilot::load(&package, &root.join("lead-fit-02"))?;
    let clips = root.join("lead-pixels-01/clips");
    let mut files: Vec<_> = fs::read_dir(&clips)
        .unwrap()
        .map(|x| x.unwrap().path())
        .collect();
    files.sort();
    let mut checked = 0;
    for file in files {
        let record = dataset::manifest(&file)?;
        if record["split"] == "test" || record["diagnostic"] != false {
            continue;
        }
        let id = crate::archive::identifier(&record["clip_id"])?;
        let dir = root.join("lead-scenes-01/scenes").join(id);
        let spec: Value =
            serde_json::from_slice(&fs::read(dir.join("scene.json")).unwrap()).unwrap();
        let scene = pilot.scene(&spec, "response")?;
        let (actual, labels) = render(&scene, &dir.join("scene.usda"))?;
        let target = dataset::review_frames(&file, &record)?;
        let expected = dataset::pixels(&clips, id)?;
        assert_eq!(actual.len(), expected.len());
        let diffs = actual.iter().zip(&expected).map(|(a, b)| a.abs_diff(*b));
        let abs = diffs.clone().map(u64::from).sum::<u64>() as f64 / expected.len() as f64;
        let changed = diffs.clone().filter(|&x| x > 0).count();
        let mut mismatch = 0;
        assert_eq!(target.len(), labels.len());
        for (a, b) in labels.iter().zip(&target) {
            for k in ["ball_visible", "club_visible", "ball_target", "club_target"] {
                if a[k] != b[k] {
                    mismatch += 1;
                }
            }
        }
        eprintln!(
            "{id} pixels {} changed {changed} MAE {abs:.8} worst {} flags {mismatch}",
            expected.len(),
            diffs.max().unwrap()
        );
        assert_eq!(mismatch, 0);
        assert!(abs < 0.001);
        checked += 1;
    }
    assert_eq!(checked, 17);
    Ok(())
}

#[test]
fn global_shutter_midpoints_and_partial_bins() -> Result<()> {
    let global = schedule(3, 0.001, 0., 2)?;
    assert_eq!([global[0].offset, global[1].offset], [-0.00025, 0.00025]);
    assert!(global.iter().all(|b| b.weights == [0.5; 3]));
    let mut buffer = vec![[0; 3]; 15];
    let mut output = vec![[0.; 3]; 15];
    accumulate(&mut output, &buffer, &global[0].weights)?;
    buffer.fill([255; 3]);
    accumulate(&mut output, &buffer, &global[1].weights)?;
    assert!(output.into_iter().all(|p| integrated(p) == [180; 3]));
    let bins = schedule(2, 0.001, 0.002, 4)?;
    let reverse = schedule(2, 0.001, -0.002, 4)?;
    for (i, &ms) in [-1.125, -0.375, 0.375, 1.125].iter().enumerate() {
        assert!((bins[i].offset * 1000. - ms).abs() < 1e-14);
        assert_eq!(bins[i].offset, reverse[i].offset);
        assert_eq!(bins[i].weights[0], [0.25, 0.75, 0., 0.][i]);
        assert_eq!(reverse[i].weights[0], bins[i].weights[1]);
    }
    let dark = [[0; 3]; 2];
    let bright = [[200; 3]; 2];
    let rgb = integrate([&bright[..], &dark, &dark, &dark], &bins)?;
    assert_eq!(rgb, [[100; 3], [0; 3]]);
    Ok(())
}

#[test]
fn rolling_row_centers_and_static_scene() -> Result<()> {
    let bins = schedule(540, 0.001, 0.0025, 17)?;
    for y in 0..540 {
        let t: f64 = bins.iter().map(|b| b.offset * b.weights[y] as f64).sum();
        assert!((t - ((y as f64 + 0.5) / 540. - 0.5) * 0.0025).abs() < 0.000011);
    }
    let mut rng = Rng::new(953);
    let image: Vec<_> = (0..540 * 4)
        .map(|_| std::array::from_fn(|_| rng.draw() as u8))
        .collect();
    assert_eq!(
        integrate(bins.iter().map(|_| image.as_slice()), &bins)?,
        image
    );
    Ok(())
}

#[test]
fn timing_and_image_shape_guards() -> Result<()> {
    for (height, exposure, readout, samples) in [
        (0, 1., 1., 2),
        (1, 0., 0., 2),
        (2, -1., 1., 1),
        (2, 1., 2., 0),
        (2, f64::INFINITY, 0., 2),
        (2, 1., f64::NAN, 2),
        (2, 0.001, 0.0025, 3),
    ] {
        assert!(schedule(height, exposure, readout, samples).is_err());
    }
    let bins = schedule(1, 1., 0., 2)?;
    let image = &[[0_u8; 3]; 2][..];
    for bad in [
        vec![],
        vec![image],
        vec![image, image, image],
        vec![image, &image[..1]],
    ] {
        assert!(integrate(bad, &bins).is_err());
    }
    assert!(integrate([image, image], &[]).is_err());
    for weights in [[0., 0.], [-1., 2.], [f32::NAN, 1.], [f32::INFINITY, 0.]] {
        assert!(integrate(
            [image, image],
            &weights.map(|w| Bin {
                offset: 0.,
                weights: vec![w]
            })
        )
        .is_err());
    }
    Ok(())
}
