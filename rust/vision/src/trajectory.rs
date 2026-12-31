//! Pixel-only RGB proposal and refinement for the recorded trajectory studies.
//! Each clip keeps its own first frame. No truth, crop labels or shot keys
//! enter either network.
use crate::{
    detector::{proposals, Tracks},
    model::{Architecture, Model},
    Result,
};
use std::path::Path;
use tch::{Device, Tensor};
pub type Candidates = Vec<Vec<[f64; 4]>>;
pub struct Trajectory {
    pub dense: Model,
    pub precision: Option<Model>,
}
pub fn half(pixels: &[u8], w: usize, h: usize) -> Result<Vec<u8>> {
    if w == 0
        || h == 0
        || w > 8192
        || h > 8192
        || !w.is_multiple_of(2)
        || !h.is_multiple_of(2)
        || pixels.len() != 3 * w * h
    {
        return Err("expected even RGB dimensions".into());
    }
    let mut values = Vec::with_capacity(pixels.len() / 4);
    for pair in pixels.chunks_exact(w * 6) {
        for i in (0..3 * w).step_by(6) {
            for c in i..i + 3 {
                let total = pair[c] as u16
                    + pair[c + 3] as u16
                    + pair[c + 3 * w] as u16
                    + pair[c + 3 * w + 3] as u16;
                values.push(((total + 2) / 4) as u8);
            }
        }
    }
    Ok(values)
}
pub fn crop(
    frame: &[u8],
    reference: &[u8],
    w: usize,
    h: usize,
    [x, y]: [f64; 2],
) -> Result<(Vec<u8>, [f64; 2])> {
    if w == 0
        || h == 0
        || w > 8192
        || h > 8192
        || frame.len() != 3 * w * h
        || frame.len() != reference.len()
        || !x.is_finite()
        || !y.is_finite()
    {
        return Err("invalid detail frame or center".into());
    }
    let mut out = Vec::with_capacity(32 * 32 * 6);
    let center = [x.floor() + 0.5, y.floor() + 0.5];
    for j in 0..32 {
        let v = (center[1] - 15.5 + j as f64).clamp(0., (h - 1) as f64) as usize;
        for i in 0..32 {
            let u = (center[0] - 15.5 + i as f64).clamp(0., (w - 1) as f64) as usize;
            let k = 3 * (v * w + u);
            out.extend_from_slice(&frame[k..k + 3]);
            out.extend_from_slice(&reference[k..k + 3]);
        }
    }
    Ok((out, center))
}
pub fn refine(
    model: &Model,
    frames: &[Vec<u8>],
    w: usize,
    h: usize,
    items: &Candidates,
) -> Result<Tracks> {
    if frames.len() != items.len() || frames.is_empty() || model.kind != Architecture::Precision {
        return Err("invalid refiner or proposal count".into());
    }
    let _guard = tch::no_grad_guard();
    let mut crops = Vec::new();
    let mut positions = vec![];
    for (i, list) in items.iter().enumerate() {
        for &[x, y, _, p] in list {
            if p < 0.13 {
                continue;
            }
            let (patch, [a, b]) = crop(&frames[i], &frames[0], w, h, [x, y])?;
            crops.extend(patch);
            positions.push((i, a, b, p));
        }
    }
    let mut out = vec![vec![]; frames.len()];
    if !positions.is_empty() {
        let input = Tensor::from_slice(&crops).view([-1, 32, 32, 6]);
        let prediction = model.forward(&input, false)?.to_device(Device::Cpu);
        let raw = Vec::<f32>::try_from(prediction.view([-1]))?;
        for ((i, u, v, p), &[dx, dy, dd, a, b, c]) in
            positions.into_iter().zip(raw.as_chunks::<6>().0)
        {
            out[i].push([
                u + dx as f64,
                v + dy as f64,
                12. + dd as f64,
                p,
                a.exp() as f64,
                b.exp() as f64,
                c.exp() as f64,
            ]);
        }
    }
    Ok(out)
}
impl Trajectory {
    pub fn load(dense: &Path, precision: Option<&Path>, device: Device) -> Result<Self> {
        Ok(Self {
            dense: Model::load(Architecture::Dense, dense, device)?,
            precision: precision
                .map(|p| Model::load(Architecture::Precision, p, device))
                .transpose()?,
        })
    }
    pub fn proposals(&self, frames: &[Vec<u8>], w: usize, h: usize) -> Result<Candidates> {
        if frames.is_empty() || w < 8 || h < 8 || w > 8192 || h > 8192 {
            return Err("expected nonempty RGB clip".into());
        }
        let _guard = tch::no_grad_guard();
        let reference = half(&frames[0], w, h)?;
        let mut hits = Vec::with_capacity(frames.len());
        // Keep peak memory bounded on full swing clips.
        for chunk in frames.chunks(8) {
            let mut input = Vec::with_capacity(chunk.len() * w * h * 3 / 2);
            for frame in chunk {
                let image = half(frame, w, h)?;
                for (rgb, base) in image
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(reference.as_chunks::<3>().0)
                {
                    input.extend_from_slice(rgb);
                    input.extend_from_slice(base);
                }
            }
            let x = Tensor::from_slice(&input).view([-1, h as i64 / 2, w as i64 / 2, 6]);
            let heat = self
                .dense
                .forward(&x, false)?
                .to_device(Device::Cpu)
                .contiguous();
            let (_, ny, nx, _) = heat.size4()?;
            let values = Vec::<f32>::try_from(heat.view([-1]))?;
            for tile in values.as_chunks::<4>().0.chunks_exact((ny * nx) as usize) {
                hits.push(proposals(tile, nx as usize)?);
            }
        }
        Ok(hits)
    }
    pub fn detect_sized(&self, frames: &[Vec<u8>], width: usize, height: usize) -> Result<Tracks> {
        let items = self.proposals(frames, width, height)?;
        match &self.precision {
            Some(model) => refine(model, frames, width, height, &items),
            None => Ok(items
                .into_iter()
                .map(|row| {
                    row.into_iter()
                        .map(|[x, y, d, p]| [x, y, d, p, 1., 1., 1.])
                        .collect()
                })
                .collect()),
        }
    }
    pub fn detect(&self, frames: &[Vec<u8>]) -> Result<Tracks> {
        self.detect_sized(frames, 960, 540)
    }
}
#[test]
fn native_rgb_area_and_reference_edges() -> Result<()> {
    let rgb = [1, 3, 255, 1, 2, 0, 2, 3, 255, 2, 3, 1];
    assert_eq!(half(&rgb, 2, 2)?, [2, 3, 128]);
    assert!(half(&rgb, 1, 4).is_err());
    let (patch, center) = crop(&rgb, &[23; 12], 2, 2, [0.1, 0.9])?;
    assert_eq!(center, [0.5; 2]);
    assert_eq!(&patch[..6], [1, 3, 255, 23, 23, 23]);
    assert_eq!(&patch[patch.len() - 6..], [2, 3, 1, 23, 23, 23]);
    Ok(())
}
pub mod dataset;
pub mod replay;
pub mod temporal;
pub mod training;
pub mod whole_ball;
