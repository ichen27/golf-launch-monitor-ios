//! Paired grayscale burst inference. Frame zero is the local reference for
//! each shot, even when several windows share a forward pass.
use crate::{
    model::{Architecture, Model},
    Result,
};
use std::path::Path;
use tch::{Device, Tensor};

pub const WIDTH: usize = 464;
pub const HEIGHT: usize = 192;
pub const AREA: usize = WIDTH * HEIGHT;
pub const FRAMES: usize = 16;
pub const WINDOW: usize = FRAMES * AREA;
pub type Detection = [f64; 7];
pub type Tracks = Vec<Vec<Detection>>;
pub type Heat = [f32; 4];

/// Keep the strongest local maxima in raster order on ties. Weighted
/// positions are in original pixels, not the half-resolution network input.
pub fn proposals(heat: &[Heat], width: usize) -> Result<Vec<[f64; 4]>> {
    if width == 0
        || heat.is_empty()
        || !heat.len().is_multiple_of(width)
        || heat.iter().flatten().any(|v| !v.is_finite())
    {
        return Err("invalid heat map".into());
    }
    let height = heat.len() / width;
    let neighbors = |index: usize| {
        let x = index % width;
        let y = index / width;
        (y.saturating_sub(1)..=(y + 1).min(height - 1)).flat_map(move |v| {
            (x.saturating_sub(1)..=(x + 1).min(width - 1)).map(move |u| v * width + u)
        })
    };
    let mut peaks: Vec<_> = (0..heat.len())
        .filter(|&i| heat[i][0] > -2.8 && neighbors(i).all(|j| heat[i][0] >= heat[j][0]))
        .collect();
    peaks.sort_by(|&i, &j| heat[j][0].total_cmp(&heat[i][0]));
    peaks.truncate(12);
    let sigmoid = |t: f32| 1_f32 / (1. + (-t).exp());
    Ok(peaks
        .into_iter()
        .map(|i| {
            let mut sums = [0.; 3];
            let mut total = 0.;
            for j in neighbors(i) {
                let [logit, x, y, d] = heat[j];
                let weight = sigmoid(logit).powi(3) as f64;
                total += weight;
                let loc = [
                    (j % width * 8) as f64 + 0.5 + (5. * x) as f64,
                    (j / width * 8) as f64 + 0.5 + (5. * y) as f64,
                    (12. + 4. * d) as f64,
                ];
                for k in 0..3 {
                    sums[k] += weight * loc[k];
                }
            }
            [
                sums[0] / total,
                sums[1] / total,
                sums[2] / total,
                sigmoid(heat[i][0]) as f64,
            ]
        })
        .collect())
}

pub fn half_resolution(window: &[u8]) -> Result<Vec<u8>> {
    if window.len() != WINDOW {
        return Err("expected a 16-frame grayscale burst".into());
    }
    let mut out = Vec::with_capacity(WINDOW / 4);
    for lines in window.as_chunks::<{ 2 * WIDTH }>().0 {
        for x in (0..WIDTH).step_by(2) {
            let sum = lines[x] as u16
                + lines[x + 1] as u16
                + lines[x + WIDTH] as u16
                + lines[x + WIDTH + 1] as u16;
            out.push(((sum + 2) / 4) as u8);
        }
    }
    Ok(out)
}

/// All refinement centres are half-pixels. A 32-square crop therefore
/// samples integer sensor coordinates and replicates the nearest edge.
pub fn pair_patch(window: &[u8], frame: usize, x: f64, y: f64) -> Result<Vec<u8>> {
    if window.len() != WINDOW || frame >= FRAMES || x.fract().abs() != 0.5 || y.fract().abs() != 0.5
    {
        return Err("invalid burst or patch centre".into());
    }
    let mut out = Vec::with_capacity(2048);
    for j in 0..32 {
        let row = (y - 15.5 + j as f64).clamp(0., (HEIGHT - 1) as f64) as usize;
        for i in 0..32 {
            let col = (x - 15.5 + i as f64).clamp(0., (WIDTH - 1) as f64) as usize;
            let k = row * WIDTH + col;
            out.extend([window[frame * AREA + k], window[k]]);
        }
    }
    Ok(out)
}

pub struct BallReader {
    pub dense: Model,
    pub detail: Model,
}

impl BallReader {
    pub fn load(dir: &Path, device: Device) -> Result<Self> {
        Ok(Self {
            dense: Model::load(Architecture::Dense, &dir.join("dense-15.pt"), device)?,
            detail: Model::load(Architecture::Precision, &dir.join("precision.pt"), device)?,
        })
    }
    pub fn batch(&self, windows: &[&[u8]]) -> Result<Vec<Tracks>> {
        let _guard = tch::no_grad_guard();
        infer(
            windows,
            |pixels| {
                let x = self
                    .dense
                    .forward(pixels, false)?
                    .to_device(Device::Cpu)
                    .contiguous();
                let (n, h, w, c) = x.size4()?;
                if (h, w, c) != (24, 58, 4) {
                    return Err("invalid detector output".into());
                }
                let raw = Vec::<f32>::try_from(x.view([-1]))?;
                let heat = raw.as_chunks::<4>().0;
                let mut peaks = Vec::with_capacity(n as usize);
                for frame in heat.as_chunks::<{ 24 * 58 }>().0 {
                    peaks.push(proposals(frame, 58)?);
                }
                Ok(peaks)
            },
            |crops| {
                let scores = self.detail.forward(crops, false)?.to_device(Device::Cpu);
                let data = Vec::<f32>::try_from(scores.view([-1]))?;
                Ok(data.as_chunks::<6>().0.to_vec())
            },
        )
    }
}

fn infer(
    windows: &[&[u8]],
    dense: impl FnOnce(&Tensor) -> Result<Vec<Vec<[f64; 4]>>>,
    detail: impl FnOnce(&Tensor) -> Result<Vec<[f32; 6]>>,
) -> Result<Vec<Tracks>> {
    let n = windows.len();
    if !(1..=16).contains(&n) {
        return Err("expected one to sixteen bursts".into());
    }
    let mut pixels = Vec::with_capacity(n * WINDOW / 2);
    for window in windows {
        let small = half_resolution(window)?;
        for (i, &v) in small.iter().enumerate() {
            pixels.extend([v, small[i % (AREA / 4)]]);
        }
    }
    let peaks = dense(&Tensor::from_slice(&pixels).view([(n * FRAMES) as i64, 96, 232, 2]))?;
    if peaks.len() != n * FRAMES {
        return Err("incomplete detection batch".into());
    }
    let mut positions = vec![];
    let mut crops = vec![];
    let mut out = vec![vec![vec![]; FRAMES]; n];
    for (j, row) in peaks.into_iter().enumerate() {
        let (s, i) = (j / FRAMES, j % FRAMES);
        for [x, y, _, p] in row {
            if p < 0.13 {
                continue;
            }
            let (u, v) = (x.floor() + 0.5, y.floor() + 0.5);
            crops.extend(pair_patch(windows[s], i, u, v)?);
            positions.push((s, i, u, v, p));
        }
    }
    if !positions.is_empty() {
        let prediction = detail(&Tensor::from_slice(&crops).view([-1, 32, 32, 2]))?;
        if prediction.len() != positions.len() {
            return Err("incomplete refinement batch".into());
        }
        for ((s, i, u, v, p), [x, y, d, a, b, c]) in positions.into_iter().zip(prediction) {
            out[s][i].push([
                u + x as f64,
                v + y as f64,
                12. + d as f64,
                p,
                a.exp() as f64,
                b.exp() as f64,
                c.exp() as f64,
            ]);
        }
    }
    Ok(out)
}

/// Evaluation workers receive inputs only. The answer directory is never
/// opened, even when a detection is absent or a burst is malformed.
pub fn extract_folder(
    source: &Path,
    destination: &Path,
    weights: &Path,
    device: Device,
) -> Result<()> {
    let reader = BallReader::load(weights, device)?;
    lead::spin_evidence::dual::extract_folder(source, destination, |pixels| {
        reader.centers(pixels)
    })?;
    Ok(())
}

impl BallReader {
    pub fn centers(
        &self,
        pixels: &[&[u8]],
    ) -> std::result::Result<Vec<lead::spin_evidence::dual::Detections>, String> {
        let rows = self.batch(pixels).map_err(|e| e.to_string())?;
        Ok(rows
            .into_iter()
            .map(|window| {
                window
                    .into_iter()
                    .map(|frame| {
                        frame
                            .into_iter()
                            .map(|v| [v[0], v[1], v[2], v[3]])
                            .collect()
                    })
                    .collect()
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_peak_ranking_and_original_pixel_grid() -> Result<()> {
        let mut h = vec![[-100., 0., 0., 0.]; 36];
        h[14] = [2., 1., -1., 0.5];
        let peak = proposals(&h, 6)?;
        assert_eq!(peak.len(), 1);
        assert_eq!(&peak[0][..3], &[21.5, 11.5, 14.]);
        assert_eq!(proposals(&[[1., 0., 0., 0.]; 25], 5)?.len(), 12);
        assert!(proposals(&[], 0).is_err());
        Ok(())
    }
    #[test]
    fn reference_is_local_and_crops_have_half_pixel_centres() -> Result<()> {
        let a: Vec<u8> = (0..16).flat_map(|v| std::iter::repeat_n(v, AREA)).collect();
        let b: Vec<_> = a.iter().map(|v| v + 50).collect();
        let check = |x: &Tensor| -> Result<()> {
            assert_eq!(x.size()[0], 32);
            for i in 0..32 {
                let r = x.get(i).select(-1, 1);
                let expected = if i < 16 { 0 } else { 50 };
                assert_eq!(i64::try_from(r.max())?, expected);
                assert_eq!(i64::try_from(r.min())?, expected);
            }
            Ok(())
        };
        let rows = infer(
            &[&a, &b],
            |x| {
                check(x)?;
                Ok(vec![
                    vec![[80.2, 65.7, 12., 0.75], [12., 12., 9., 0.12]];
                    32
                ])
            },
            |x| {
                check(x)?;
                Ok(vec![[0.25, -0.25, 2., 0., 0., 0.]; 32])
            },
        )?;
        assert_eq!(rows.len(), 2);
        for row in rows {
            assert_eq!(row.len(), 16);
            assert_eq!(row[0], [[80.75, 65.25, 14., 0.75, 1., 1., 1.]]);
        }
        assert!(half_resolution(&a[1..]).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires archived paired bursts and the two native checkpoints"]
    fn frozen_models_and_training_schedule() -> Result<()> {
        use crate::samples::{schedule, schedule_hash};
        use std::{env, path::PathBuf};
        tch::set_num_threads(2);
        let d = PathBuf::from(env::var_os("LEAD_PORTRAIT").ok_or("set LEAD_PORTRAIT")?);
        let models = d.join("../../models");
        let pilot = d.with_file_name("dimple-spin-20261215").join("pilot");
        let items = schedule(&pilot, 5000)?;
        assert_eq!(items.len(), 5500);
        assert_eq!(
            schedule_hash(&items)?,
            "5cc8e46c5a80d4a31aa80c3002868e1bd621145ac41e7ef1934f90a889ca85e4"
        );
        let runner = BallReader::load(
            &models.join("dimple-portrait-v3/training/ball"),
            Device::Cpu,
        )?;
        let frames = ["00342a45c8ef6225cedc", "0041d55c9a0249a24991"].map(|id| {
            lead::portrait::read_window(&d.join(format!("render/test/inputs/{id}.json")))
                .unwrap()
                .1
        });
        let both = runner.batch(&[&frames[0], &frames[1]])?;
        for (window, reference) in frames.iter().zip(both) {
            let single = runner.batch(&[window])?.pop().unwrap();
            assert_eq!(single.len(), FRAMES);
            assert!(single.iter().flatten().count() > 0);
            for (a, b) in single.iter().zip(reference) {
                assert_eq!(a.len(), b.len());
                for (prediction, expected) in a.iter().flatten().zip(b.iter().flatten()) {
                    assert!((prediction - expected).abs() < 0.001);
                }
            }
        }
        Ok(())
    }
}
