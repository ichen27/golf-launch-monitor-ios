//! BallNet localizes individual candidate patches. The original white-ball
//! control is different from the later four-connected color detector.
use crate::{
    model::{Architecture, Model},
    weights,
    zones::color,
    Result,
};
use lead::spin_evidence::simulation::{
    images::{decode, Clip},
    track::{self, Adjustment, Detection, Rear},
};
use serde_json::{json, Value};
use std::path::Path;
use tch::{Device, Tensor};

pub struct BallNet {
    pub model: Model,
    pub color: bool,
}
#[derive(Clone, Copy)]
pub enum Filter {
    White,
    NativeWhite,
    Color,
}
pub struct Video {
    pub frames: Vec<Vec<u8>>,
    pub truth: Vec<[f64; 5]>,
    pub info: Value,
    pub w: usize,
    pub h: usize,
}
impl Video {
    pub fn read(path: &Path) -> Result<Self> {
        Self::from_clip(Clip::read(path)?)
    }
    pub fn from_clip(clip: Clip) -> Result<Self> {
        let mut frames = Vec::new();
        let mut w = 0;
        let mut h = 0;
        for packet in clip.frames {
            let (mut frame, width, height) = decode(&packet)?;
            // Before "bgr" was recorded, the renderer fed RGB directly
            // to a BGR encoder. Reading those archives reverses R and B.
            if clip.info["format"] != "bgr" {
                for pixel in frame.as_chunks_mut::<3>().0 {
                    pixel.swap(0, 2);
                }
            }
            if !frames.is_empty() && (width, height) != (w, h) {
                return Err("varying image dimensions".into());
            }
            w = width;
            h = height;
            frames.push(frame);
        }
        Ok(Self {
            frames,
            w,
            h,
            truth: clip.truth,
            info: clip.info,
        })
    }
}
impl Filter {
    pub fn proposals(self, image: &[u8], w: usize, h: usize) -> Result<Vec<[f64; 2]>> {
        match self {
            Self::White => white(image, w, h),
            _ => color::candidates(image, w, h, matches!(self, Self::Color)),
        }
    }
}
impl BallNet {
    pub fn load(path: &Path, device: Device) -> Result<Self> {
        let mut model = Model::new(Architecture::Setup, device);
        let color = weights::load_ball(&mut model.store, path)?;
        Ok(Self { model, color })
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        weights::write_state(
            path,
            self.model.store.variables().into_iter().collect(),
            self.color.then_some("rgb-v1"),
        )
    }
    pub fn detect(
        &self,
        frames: &[Vec<u8>],
        w: usize,
        h: usize,
        filter: Option<Filter>,
    ) -> Result<Vec<Vec<Detection>>> {
        let filter = filter.unwrap_or(if self.color {
            Filter::Color
        } else {
            Filter::White
        });
        let mut out = vec![vec![]; frames.len()];
        let mut crops = vec![];
        let mut candidates = vec![];
        for (i, frame) in frames.iter().enumerate() {
            for p in filter.proposals(frame, w, h)? {
                candidates.push((i, p));
                crops.extend(color::patch(frame, w, p)?);
            }
        }
        if crops.is_empty() {
            return Ok(out);
        }
        let _guard = tch::no_grad_guard();
        let input = Tensor::from_slice(&crops).view([-1, 32, 32, 3]);
        let logits = self.model.forward(&input, false)?;
        let y = Tensor::cat(
            &[logits.narrow(1, 0, 1).sigmoid(), logits.narrow(1, 1, 3)],
            1,
        )
        .to_device(Device::Cpu);
        let values = Vec::<f32>::try_from(y.view([-1]))?;
        for ((i, [u, v]), &row) in candidates.into_iter().zip(values.as_chunks::<4>().0) {
            let [p, x, y, d] = row.map(f64::from);
            let d = 11. + 6. * d;
            if p >= 0.65 && d > 3. && d < 26. {
                out[i].push([u + 4. * x, v + 4. * y, d, p]);
            }
        }
        for row in &mut out {
            row.sort_by(|a, b| b[3].total_cmp(&a[3]));
        }
        Ok(out)
    }

    pub fn infer(
        &self,
        folder: &Path,
        rear: Option<&Rear>,
        adjustment: Option<&Adjustment>,
    ) -> Result<Value> {
        if rear.is_some() && adjustment.is_some() {
            return Err("choose a single camera correction".into());
        }
        let (cam, frames) = crate::trajectory::replay::burst(folder)?;
        let hits = self.detect(&frames, 960, 540, None)?;
        let (path, mut est) = track::measure(&cam, &hits, rear.is_none(), 5.)?;
        if let Some(model) = rear {
            est = model.correct(&path, est)?;
        }
        if let (Some(model), Some(y)) = (adjustment, est) {
            est = Some(model.adjust(track::features(&cam, &path, y)?, y)?);
        }
        let launch=est.map(|[speed,elevation,direction,t]|json!({"speed_mph":speed,"elevation_deg":elevation,"direction_deg":direction,"impact_frame":t}));
        Ok(json!({"launch":launch,"track_frame_x_y_diameter":path}))
    }
}

/// Outer contours use eight-connected light pixels. Each enclosed dark
/// four-connected component contributes its surrounding one-pixel rim.
fn contours(mut mask: Vec<bool>, w: usize, h: usize, entries: &mut Vec<(usize, usize, usize)>) {
    let mut pending = vec![];
    for inside in [false, true] {
        let mut visited = vec![false; mask.len()];
        for first in 0..mask.len() {
            if !mask[first] || visited[first] {
                continue;
            }
            pending.push(first);
            visited[first] = true;
            let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
            while let Some(i) = pending.pop() {
                let x = i % w;
                let y = i / w;
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
                for b in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                    for a in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                        if inside && a != x && b != y {
                            continue;
                        }
                        let j = b * w + a;
                        if mask[j] && !visited[j] {
                            visited[j] = true;
                            pending.push(j);
                        }
                    }
                }
            }
            if inside && (x0 == 0 || x1 + 1 == w || y0 == 0 || y1 + 1 == h) {
                continue;
            }
            let rim = if inside { 2 } else { 0 };
            let a = x1 + 1 - x0 + rim;
            let b = y1 + 1 - y0 + rim;
            if (3..=28).contains(&a)
                && (3..=28).contains(&b)
                && a * 100 > 28 * b
                && a < 3 * b
                && a * b >= 12
            {
                entries.push((a * b, x0 + x1, y0 + y1));
            }
        }
        for v in &mut mask {
            *v = !*v
        }
    }
}
fn white(image: &[u8], w: usize, h: usize) -> Result<Vec<[f64; 2]>> {
    if w < 15 || h < 15 || w.checked_mul(h).and_then(|n| n.checked_mul(3)) != Some(image.len()) {
        return Err("invalid RGB dimensions".into());
    }
    let light = image
        .as_chunks::<3>()
        .0
        .iter()
        .map(|v| v[0].min(v[1]).min(v[2]) as i32)
        .collect::<Vec<_>>();
    let mirror = |i: usize, length: usize| {
        let j = i.abs_diff(14);
        if j < length {
            j
        } else {
            2 * length - 2 - j
        }
    };
    let mut col = vec![0; w];
    for j in 0..29 {
        let begin = mirror(j, h) * w;
        for (dest, v) in col.iter_mut().zip(&light[begin..]) {
            *dest += v;
        }
    }
    let mut mask = vec![false; w * h];
    for i in 0..h {
        let mut sum = (0..29).map(|j| col[mirror(j, w)]).sum::<i32>();
        for j in 0..w {
            let v = light[i * w + j];
            let diff = v - (sum + 420) / 841;
            mask[i * w + j] = (diff > 32 && v > 128) || (diff > 16 && v > 173);
            if j + 1 < w {
                sum += col[mirror(j + 29, w)] - col[mirror(j, w)];
            }
        }
        if i + 1 < h {
            for (j, c) in col.iter_mut().enumerate() {
                *c += light[mirror(i + 29, h) * w + j] - light[mirror(i, h) * w + j];
            }
        }
    }
    let mut entries = vec![];
    contours(mask, w, h, &mut entries);
    contours(light.iter().map(|&v| v > 158).collect(), w, h, &mut entries);
    entries.sort_unstable_by(|a, b| b.cmp(a));
    let mut out = vec![];
    for (_, x, y) in entries {
        let x = x as f64 / 2.;
        let y = y as f64 / 2.;
        if !out
            .iter()
            .any(|&[a, b]: &[f64; 2]| (a - x).powi(2) + (b - y).powi(2) < 9.)
        {
            out.push([x, y]);
        }
        if out.len() == 24 {
            break;
        }
    }
    Ok(out)
}

#[test]
fn blank_stack_abstains_and_filters_see_different_masks() -> Result<()> {
    let net = BallNet {
        model: Model::new(Architecture::Setup, Device::Cpu),
        color: false,
    };
    let blank = vec![0; 960 * 540 * 3];
    assert!(net.detect(&[blank], 960, 540, None)?[0].is_empty());
    let mut image = vec![0; 64 * 64 * 3];
    for i in 11..17 {
        for j in 7..13 {
            let p = 3 * (64 * i + j);
            image[p..p + 3].fill(190);
            image[p + 90] = 235;
        }
    }
    assert_eq!(white(&image, 64, 64)?, vec![[9.5, 13.5]]);
    assert_eq!(Filter::Color.proposals(&image, 64, 64)?.len(), 2);
    Ok(())
}
#[test]
#[ignore = "original white and colored BallNet checkpoints"]
fn original_weights() -> Result<()> {
    tch::set_num_threads(1);
    let root = std::path::PathBuf::from(std::env::var("LEAD_ROUNDS")?);
    let tmp = tempfile::tempdir()?;
    let clip = Video::read(&root.join("colors/data/test/3200000.npz"))?;
    for (i, name) in [
        "colors/color.pt",
        "colors/foam.pt",
        "validation/field-10000.pt",
        "validation/field-100000.pt",
    ]
    .iter()
    .enumerate()
    {
        let net = BallNet::load(&root.join(name), Device::Cpu)?;
        assert!(net.color);
        let file = tmp.path().join(format!("{i}.pt"));
        net.save(&file)?;
        let restored = BallNet::load(&file, Device::Cpu)?;
        let y = net.detect(&clip.frames[..2], clip.w, clip.h, None)?;
        assert_eq!(y, restored.detect(&clip.frames[..2], clip.w, clip.h, None)?);
    }
    Ok(())
}
pub mod historical;
pub mod score;
pub mod sheet;
pub mod study;
pub mod timing;
pub mod training;
