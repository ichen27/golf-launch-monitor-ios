//! Original 240 Hz rear detector with a separately simulated side view.
use super::{movie::*, *};

fn clock(hit: f64, n: usize) -> Result<Vec<f64>> {
    let end = n as f64 - 1.;
    if !(2.0..=end - 2.).contains(&hit) {
        return Err("truncated impact replay".into());
    }
    let sequence = |a: f64, b: f64, step: f64| {
        let count = ((b - a) / step).ceil() as usize;
        (0..count).map(move |i| a + ((a + step) - a) * i as f64)
    };
    let mut ticks = Vec::new();
    ticks.extend(sequence(0., hit - 2., 0.26));
    ticks.extend(sequence(hit - 2., hit, 0.067));
    ticks.extend(std::iter::repeat_n(hit, 13));
    ticks.extend(sequence(hit + 0.07, hit + 2., 0.07));
    ticks.extend(sequence(hit + 2., end, 0.28));
    ticks.push(end);
    Ok(ticks)
}
fn patch(data: &[u8], x: f64, y: f64) -> Result<Vec<u8>> {
    let mut crop = vec![0; 58 * 58 * 3];
    let left = x.round_ties_even() as i32 - 29;
    let top = y.round_ties_even() as i32 - 29;
    for (k, px) in crop.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        let x = left + k as i32 % 58;
        let y = top + k as i32 / 58;
        if (0..960).contains(&x) && (0..540).contains(&y) {
            let at = 3 * (y as usize * 960 + x as usize);
            px.copy_from_slice(&data[at..at + 3]);
        }
    }
    Ok(lead::spin_evidence::simulation::images::resize(
        &crop, 58, 58, 196, 196,
    )?)
}
pub fn replay(
    folder: &Path,
    weights: &Path,
    correction: &Path,
    out: &Path,
    indices: &[usize],
) -> Result<()> {
    if indices.is_empty() {
        return Err("choose replay clips".into());
    }
    let model = BallNet::load(weights, Device::Cpu)?;
    let correction = Rear::load(correction)?;
    let renderer = Renderer::new(512, 288, false)?;
    let mut side = Lens::new(
        V::new(0.045, 0.74, 0.195),
        V::new(0.015, 0., 0.062),
        475.,
        0.,
        0.,
    )?;
    (side.camera.width, side.camera.height) = (512, 288);
    encode(out, Mode::Rear, |sink, fonts| {
        for (shot_no, &idx) in indices.iter().enumerate() {
            let Video {
                frames, info, w, h, ..
            } = Video::read(&folder.join(format!("{idx:04}.npz")))?;
            if (w, h) != (960, 540) {
                return Err("expected a rear study clip".into());
            }
            let camera = Lens::parse(&info["camera"])?;
            let candidates = model.detect(&frames, w, h, None)?;
            let (track, base) = track::measure(&camera, &candidates, false, 5.)?;
            let estimate = correction.correct(&track, base)?;
            let address = camera.project(V::new(0., 0., 0.035));
            let shot = serde_json::from_value(info["shot"].clone())?;
            let air = Air::Regulation(serde_json::from_value(info["params"].clone())?);
            let whiff = miss(&info)?;
            let swing = Swing::inferred(shot, air, whiff, false)?;
            let title = format!("{}   /   {}", room(&info)?, club(&info)?);
            let hit = -offset(&info)?;
            let clock = clock(hit, frames.len())?;
            let options = Frame {
                indoor: inside(&info)?,
                seed: serde_json::from_value(info["seed"].clone())?,
                exposure: 0.00008,
                samples: 3,
                ..Frame::default()
            };
            for (tick, index) in clock.iter().copied().enumerate() {
                let i = index.round_ties_even() as usize;
                let t = (index - hit) / 240.;
                let mut page = Page::new([1600, 960], fonts);
                page.text(46, 51, "SwingScope", 37, WHITE, true);
                page.text(291, 54, "3D CAMERA STUDY", 18, MINT, true);
                page.text(1039, 52, &title, 27, WHITE, true);
                page.text(1424, 54, &format!("CLIP  {idx:04}"), 17, MUTED, true);
                page.image.rect(46, 94, 1508, 2, [51, 80, 88]);
                page.text(46, 131, "Rear camera", 24, WHITE, true);
                page.text(
                    230,
                    133,
                    "240 fps    /    Model input with tracking overlay",
                    18,
                    MUTED,
                    false,
                );
                page.text(
                    847,
                    133,
                    &format!("Frame  {:02}  of  {}", i + 1, frames.len()),
                    18,
                    MUTED,
                    false,
                );
                page.text(1042, 131, "Impact view", 24, WHITE, true);
                page.text(1237, 133, "Reference only", 18, MUTED, false);
                page.paste(46, 161, w, h, &frames[i])?;
                let sub = &track[..track.partition_point(|p| p[0] <= i as f64)];
                page.path(sub, 2.5, [17, 50, 50]);
                page.path(sub, 1.5, MINT);
                for &[_, x, y, _] in sub {
                    page.ring(46. + x, 161. + y, 3., 3., MINT);
                }
                let point = if let Some(&[k, x, y, d]) = sub.last() {
                    (k == i as f64).then_some([x, y, d])
                } else {
                    candidates[i]
                        .iter()
                        .find(|p| (p[0] - address[0]).hypot(p[1] - address[1]) < 26.)
                        .map(|p| [p[0], p[1], p[2]])
                };
                if let Some([u, v, _]) = point {
                    page.ring(46. + u, 161. + v, 17., 5., [11, 39, 39]);
                    page.ring(46. + u, 161. + v, 16., 3., MINT);
                }
                let view = renderer.frame(&side.camera, &swing, t, options)?;
                let rgb = view
                    .iter()
                    .flat_map(|v| [v[0], v[1], v[2]])
                    .collect::<Vec<_>>();
                page.paste(1042, 161, 512, 288, &rgb)?;
                page.panel([1056, 173, 164, 35], 8, BG);
                page.text(
                    1066,
                    190,
                    &format!("{:+06.2} ms", t * 1000.),
                    18,
                    WHITE,
                    true,
                );
                page.panel([1042, 470, 512, 231], 12, PANEL);
                let [u, v, _] = point
                    .or_else(|| sub.last().map(|p| [p[1], p[2], p[3]]))
                    .unwrap_or(address);
                page.paste(1060, 488, 196, 196, &patch(&frames[i], u, v)?)?;
                page.text(1281, 508, "BALL CROP", 16, MUTED, true);
                let (state, color, size) = point.map_or_else(
                    || ("No detection", GOLD, "No size estimate".to_string()),
                    |[_, _, d]| ("Detected", MINT, format!("{d:.1} px diameter")),
                );
                page.text(1281, 552, state, 25, color, true);
                page.text(1281, 602, &size, 19, WHITE, false);
                page.text(
                    1281,
                    645,
                    &format!("{} flight detections", sub.len()),
                    18,
                    MUTED,
                    false,
                );
                page.image.rect(46, 719, 1508, 6, [46, 68, 75]);
                page.image.rect(
                    46,
                    719,
                    (1508. * index / (frames.len() - 1) as f64).round() as usize,
                    6,
                    MINT,
                );
                let done = tick + 1 == clock.len();
                let state = if !done {
                    if sub.is_empty() {
                        "Watching the tee"
                    } else {
                        "Tracking flight"
                    }
                } else if estimate.is_some() {
                    "Reading complete"
                } else if whiff {
                    "Practice swing"
                } else {
                    "No reading"
                };
                page.text(
                    46,
                    774,
                    state,
                    28,
                    if done && estimate.is_none() {
                        GOLD
                    } else {
                        MINT
                    },
                    true,
                );
                page.text(46, 823, "Simulation truth", 21, MUTED, false);
                page.text(46, 866, "Model estimate", 21, MINT, false);
                for (k, (label, unit)) in [
                    ("Ball speed", " mph"),
                    ("Launch angle", "°"),
                    ("Direction", "°"),
                ]
                .into_iter()
                .enumerate()
                {
                    let x = 518 + 350 * k;
                    let truth = if whiff {
                        "—".into()
                    } else {
                        format!("{:.2}{unit}", shot[k])
                    };
                    let prediction = estimate
                        .filter(|_| done)
                        .map_or_else(|| "—".into(), |row| format!("{:.2}{unit}", row[k]));
                    page.text(x, 772, label, 21, WHITE, true);
                    page.text(x, 823, &truth, 24, MUTED, false);
                    page.text(x, 866, &prediction, 30, MINT, true);
                }
                page.text(46,927,"Synthetic frames only. The model uses the rear view and camera calibration. The side view is for inspection.",17,MUTED,false);
                if done && shot_no == 0 {
                    page.image.save_png(&out.with_extension("png"))?;
                }
                for _ in 0..if done { 47 } else { 1 } {
                    sink.write_all(page.image.pixels.as_flattened())?;
                }
            }
        }
        Ok(())
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_slows_at_impact_preserving_the_sensor_clock() -> Result<()> {
        let c = clock(7.1, 21)?;
        assert_eq!(c.iter().filter(|&&t| t == 7.1).count(), 13);
        assert!(c.windows(2).all(|p| p[1] >= p[0]));
        assert_eq!(c.first(), Some(&0.));
        assert_eq!(c.last(), Some(&20.));
        assert!(clock(0.1, 21).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "original rear camera rows, JPEG archive and frozen detector under LEAD_ORIGINAL"]
    fn original_detections_and_corrected_launch() -> Result<()> {
        tch::set_num_threads(1);
        let root = std::path::PathBuf::from(std::env::var("LEAD_ORIGINAL")?);
        let net = BallNet::load(&root.join("ball.pt"), Device::Cpu)?;
        let rear = Rear::load(&root.join("adjust.npz"))?;
        let records = read(&root.join("final.json"))?;
        for i in [0, 3, 10, 19, 24] {
            let row = &records["clips"][i];
            let file = format!("{i:04}.npz");
            assert_eq!(row["clip"], file);
            let data = Video::read(&root.join("data/benchmark").join(file))?;
            let detections = net.detect(&data.frames, data.w, data.h, None)?;
            let lens = Lens::parse(&data.info["camera"])?;
            let (path, base) = track::measure(&lens, &detections, false, 5.)?;
            let estimate = rear.correct(&path, base)?;
            assert_eq!(path.len(), row["tracks"].as_array().unwrap().len());
            for (key, predicted) in [("base", base), ("estimate", estimate)] {
                let original: Option<[f64; 4]> = serde_json::from_value(row[key].clone())?;
                assert_eq!(predicted.is_some(), original.is_some());
                if let (Some(p), Some(y)) = (predicted, original) {
                    let error = p
                        .into_iter()
                        .zip(y)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0., f64::max);
                    eprintln!("rear replay {i} {key} max drift {error}");
                    assert!(error < 0.001);
                }
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "original synthetic camera study, macOS CGL and FFmpeg"]
    fn original_rear_movie() -> Result<()> {
        tch::set_num_threads(1);
        let root = std::path::PathBuf::from(std::env::var("LEAD_ORIGINAL")?);
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("review.mp4");
        replay(
            &root.join("data/benchmark"),
            &root.join("ball.pt"),
            &root.join("adjust.npz"),
            &file,
            &[0],
        )?;
        assert!(file.metadata()?.len() > 50000);
        let poster = lead::venue::media::Frame::read(&file.with_extension("png"))?;
        assert_eq!(poster.size(), [1600, 960]);
        Ok(())
    }
}
