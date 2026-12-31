//! Pixel-only, blinded replay of the 1080p camera study.
use super::*;
use lead::spin_evidence::simulation::images::{
    decode,
    motion::{camera, SpinBurst},
};
use serde_json::json;
pub fn consensus(votes: &[[f64; 3]]) -> Option<[f64; 2]> {
    let candidates: Vec<_> = votes.iter().filter(|v| v[2] >= 0.7).collect();
    let n = candidates.len();
    if n < 2 {
        return None;
    }
    let mut best = Vec::new();
    for v in &candidates {
        let near: Vec<_> = candidates
            .iter()
            .filter(|p| (p[0] - v[0]).abs() <= 250. && (p[1] - v[1]).abs() <= 6.)
            .collect();
        if near.len() > best.len() {
            best = near
        }
    }
    if best.len() * 2 <= n {
        return None;
    }
    let value = std::array::from_fn(|j| percentile(best.iter().map(|v| v[j]).collect(), 0.5));
    (!votes
        .iter()
        .any(|v| v[2] >= 0.5 && ((v[0] - value[0]).abs() > 1000. || (v[1] - value[1]).abs() > 12.)))
    .then_some(value)
}
pub fn anchored(first: Option<[f64; 2]>, pooled: Option<[f64; 2]>) -> Option<[f64; 2]> {
    let a = first?;
    pooled.filter(|b| (a[0] - b[0]).abs() <= 250. && (a[1] - b[1]).abs() <= 6.)
}
fn gray(&[r, g, b]: &[u8; 3]) -> u8 {
    ((r as u32 * 9798 + g as u32 * 19235 + b as u32 * 3735 + 16384) >> 15) as u8
}
pub struct Motion {
    detector: crate::ball::BallNet,
    club: club::ClubNet,
    spin: spin::SpinNet,
}
impl Motion {
    pub fn load(root: &Path) -> Result<Self> {
        Ok(Self {
            detector: crate::ball::BallNet::load(&root.join("ball.pt"), Device::Cpu)?,
            club: club::ClubNet::load(&root.join("club.pt"))?,
            spin: spin::SpinNet::load(&root.join("spin.pt"))?,
        })
    }
    pub fn infer(&self, folder: &Path) -> Result<Value> {
        let setup = read(&folder.join("setup.json"))?;
        if setup.as_object().is_none_or(|obj| obj.len() != 1) {
            return Err("expected pose-only metadata".into());
        }
        let pose: [f64; 3] = serde_json::from_value(setup["pose"].clone())?;
        if !(0.0..=65.).contains(&pose[0])
            || !(0.2..=1.).contains(&pose[1])
            || !(1.7..=3.3).contains(&pose[2])
        {
            return Err("outside camera training range".into());
        }
        let mut files = fs::read_dir(folder)?
            .map(|f| f.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        files.retain(|p| p.extension().is_some_and(|e| e == "jpg"));
        files.sort();
        if !(10..=40).contains(&files.len())
            || files
                .iter()
                .enumerate()
                .any(|(k, p)| *p != folder.join(format!("{k:02}.jpg")))
        {
            return Err("need consecutive frames from 00.jpg".into());
        }
        let mut native = vec![];
        let mut frames = vec![];
        for p in files {
            let (rgb, w, h) = decode(&fs::read(p)?)?;
            if (w, h) != (1920, 1080) {
                return Err("need 1920 by 1080 frames".into());
            }
            native.push(rgb.as_chunks::<3>().0.iter().map(gray).collect::<Vec<_>>());
            frames.push(crate::trajectory::half(&rgb, w, h)?);
        }
        let cam = camera(pose, 1, 240)?;
        let detections = self.detector.detect(&frames, 960, 540, None)?;
        let (path, fit) = track::measure(&cam, &detections, true, 5.)?;
        let mut result = json!({"launch":fit,"club":null,"spin":null,"track":path});
        let Some([_, elevation, yaw, impact]) = fit else {
            return Ok(result);
        };
        let rest = track::associate(&cam, &detections, true)
            .0
            .ok_or("no resting ball")?;
        let last = (impact - 0.5).floor() as usize;
        let [x, y] = [rest.x - 230., rest.y - 94.].map(|u| u.round_ties_even() as i32);
        if (4..frames.len()).contains(&last) && (0..=640).contains(&x) && (0..=380).contains(&y) {
            let mut images = Vec::with_capacity(5 * 320 * 160);
            for image in &frames[last - 4..=last] {
                let rows = image.as_chunks::<3>().0;
                for j in 0..160 {
                    let k = (j + y as usize) * 960 + x as usize;
                    images.extend(rows[k..k + 320].iter().map(gray));
                }
            }
            let origin = [x as f64, y as f64];
            let burst = club::Burst {
                images,
                times: (0..5).map(|k| k as f64 / 240.).collect(),
                origin,
                ball: [rest.x, rest.y],
                pose,
                rate: 240,
            };
            let prediction = self.club.predict(&burst)?;
            let points: Vec<_> = prediction
                .centers
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    p.map(|[u, v]| json!([last - 4 + i, u + origin[0], v + origin[1]]))
                })
                .collect();
            result["head"] = json!(points);
            result["club"] = json!(prediction.delivery);
            result["last"] = json!(last);
        }
        let mut crops = vec![];
        let mut track = vec![];
        let mut times = vec![];
        for [frame, u, v, d] in path {
            if frame - impact < 0.8 {
                continue;
            }
            let [a, b] = [u, v].map(|s| 2. * s + 0.5);
            let [x, y] = [a, b].map(|s| (s - 55.5).round_ties_even() as i32);
            if !(0..=1920 - 112).contains(&x) || !(0..=1080 - 112).contains(&y) {
                continue;
            }
            let frame_index = frame as usize;
            for j in 0..112 {
                let k = (j + y as usize) * 1920 + x as usize;
                crops.extend_from_slice(&native[frame_index][k..k + 112]);
            }
            track.push([a, b, 2. * d, a - x as f64, b - y as f64]);
            times.push(frame / 240.);
        }
        let mut votes = vec![];
        let mut first = None;
        for start in 0..times.len().saturating_sub(6).max(1) {
            let end = times.len().min(start + 7);
            let burst = SpinBurst {
                images: crops[start * 112 * 112..end * 112 * 112].to_vec(),
                times: times[start..end].to_vec(),
                track: track[start..end].to_vec(),
                angles: [yaw, elevation],
            };
            let p = self.spin.predict(
                &spin::Input {
                    burst,
                    pose,
                    rate: 240,
                    scale: 2,
                },
                false,
            )?;
            if start == 0 && p.score >= 0.7 {
                first = p.selected
            }
            if let Some([rpm, tilt]) = p.selected {
                votes.push([rpm, tilt, p.score]);
            }
        }
        let pooled = consensus(&votes);
        result["first"] = json!(first);
        result["votes"] = json!(votes);
        result["pooled"] = json!(pooled);
        result["spin"] = json!(anchored(first, pooled));
        Ok(result)
    }
    pub fn batch(&self, folder: &Path) -> Result<Value> {
        let mut predictions = json!({});
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if path.join("setup.json").is_file() {
                predictions[path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or("invalid name")?] = self.infer(&path)?;
            }
        }
        if predictions.as_object().unwrap().is_empty() {
            return Err("no bursts".into());
        }
        Ok(predictions)
    }
}
#[test]
fn optically_ambiguous_rotations_are_not_promoted() {
    assert_eq!(anchored(None, Some([4200., 2.])), None);
    assert_eq!(anchored(Some([4300., 0.]), Some([9200., 0.])), None);
    assert_eq!(
        anchored(Some([4300., 0.]), Some([4400., 3.])),
        Some([4400., 3.])
    );
    assert_eq!(consensus(&[]), None);
    let mut votes = vec![[9300., 0., 0.81], [9200., 0., 0.85], [9300., -3., 0.93]];
    assert_eq!(consensus(&votes), Some([9300., 0.]));
    votes.push([4500., 0., 0.65]);
    assert_eq!(consensus(&votes), None);
    assert_eq!(consensus(&[[4400., 6., 0.95]]), None);
    assert_eq!(consensus(&[[4400., 6., 0.95], [4400., -18., 0.93]]), None);
}
