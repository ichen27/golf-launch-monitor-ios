use super::*;
use crate::{
    impact::{evaluation, fit_reference},
    launch::{Coefficients, INITIAL},
};
use std::collections::BTreeSet;
mod jpeg;
pub const GRID_HEIGHTS: [u32; 6] = [5, 10, 20, 30, 50, 90];
pub const GRID_ANGLES: [u32; 6] = [0, 15, 30, 45, 60, 90];
pub const AUDIT: [(u32, u32); 5] = [(10, 0), (90, 0), (30, 45), (90, 60), (65, 37)];

pub struct Pool {
    pub train: Vec<Shot>,
    pub test: Vec<Shot>,
    pub params: Coefficients,
}
impl Default for Pool {
    fn default() -> Self {
        Self {
            train: vec![],
            test: vec![],
            params: INITIAL,
        }
    }
}
impl Pool {
    pub fn read(source: &Path) -> Result<Self> {
        let records = evaluation::normalized_history(source).map_err(err)?;
        let last = records
            .iter()
            .map(|r| r.day)
            .max()
            .ok_or("missing launch dates")?;
        let mut pool = Pool::default();
        let (mut x, mut y) = (vec![], vec![]);
        for record in &records {
            let shot = record.launch();
            let held = record.day == last;
            if !held {
                x.push(shot);
                y.push(record.target());
            }
            if shot[0] >= 38.
                && (5.0..=40.).contains(&shot[1])
                && shot[2].abs() < 16.
                && shot[4].abs() < 45.
            {
                if held {
                    pool.test.push(shot);
                } else {
                    pool.train.push(shot);
                }
            }
        }
        pool.params = fit_reference::fit(&x, &y, false)?;
        Ok(pool)
    }
}
fn launch(pool: &Pool, rng: &mut Rng, split: &str, i: usize, placement: bool) -> (Shot, bool) {
    let source = match split {
        "train" => &pool.train[..],
        "test" => &pool.test[..],
        _ => &[],
    };
    if matches!(i % 4, 0 | 3) && !source.is_empty() {
        if split == "train" {
            let mut shot = source[rng.index(source.len())];
            for (value, sd) in shot.iter_mut().zip([2., 0.5, 0.5, 100., 1.]) {
                *value += rng.normal() * sd;
            }
            if placement {
                shot[3] = shot[3].max(0.);
            }
            return (shot, true);
        }
        if let Some(shot) = source.get(i / 2) {
            return (*shot, true);
        }
    }
    (
        random_shot(rng, if placement { i / 2 % 10 % 3 } else { i / 2 % 3 }),
        false,
    )
}
pub(super) fn rear_clip(pool: &Pool, split: &str, i: usize, renderer: &Renderer) -> Result<Clip> {
    let seed = match split {
        "train" => 1000,
        "test" => 300000,
        "benchmark" => 600000,
        _ => return Err("invalid split".into()),
    } + i as u32;
    let mut rng = Rng::new(seed.into());
    let indoor = i.is_multiple_of(2);
    let miss = i / 2 % 10 == 9;
    let (shot, empirical) = launch(pool, &mut rng, split, i, false);
    let swing = Swing::inferred(shot, Air::Regulation(pool.params), miss, false)?;
    let lens = Lens::new(
        V::new(
            -uniform(&mut rng, 2.2, 2.85),
            uniform(&mut rng, -0.15, 0.15),
            uniform(&mut rng, 0.72, 1.06),
        ),
        V::new(
            0.,
            uniform(&mut rng, -0.16, 0.16),
            uniform(&mut rng, 0.30, 0.47),
        ),
        uniform(&mut rng, 825., 970.),
        0.,
        0.,
    )?;
    let offset = rng.uniform();
    let start = -(7 + rng.index(6) as i32);
    let exposure = uniform(&mut rng, 0.00022, 0.00078);
    let frame = Frame {
        seed,
        indoor,
        exposure,
        samples: 3,
        ..Frame::default()
    };
    let info = json!({"seed":seed,"inside":indoor,"club":CLUBS[swing.club as usize],"shot":shot,"miss":miss,"camera":lens.metadata(),"offset":offset,"start":start,"exposure":exposure,"params":pool.params,"empirical":empirical});
    render_rear(renderer, frame, &lens, &swing, info)
}
/// Re-render the same event at a lower station, including the historical
/// noise stream and JPEG channel convention. Do not change the saved clip.
pub fn rear_height(renderer: &Renderer, source: &Value, height: f64) -> Result<Clip> {
    if !height.is_finite() || height <= 0. {
        return Err("invalid rear height".into());
    }
    let mut info = source.clone();
    info["camera"]["eye"][2] = json!(height);
    let lens = Lens::parse(&info["camera"])?;
    let shot = serde_json::from_value(info["shot"].clone()).map_err(err)?;
    let params = serde_json::from_value(info["params"].clone()).map_err(err)?;
    let swing = Swing::inferred(
        shot,
        Air::Regulation(params),
        info["miss"].as_bool().ok_or("missing miss")?,
        false,
    )?;
    let frame = Frame {
        seed: serde_json::from_value(info["seed"].clone()).map_err(err)?,
        indoor: info["inside"].as_bool().ok_or("missing venue")?,
        exposure: number(&info, "exposure")?,
        ..Frame::default()
    };
    render_rear(renderer, frame, &lens, &swing, info)
}
fn render_rear(
    renderer: &Renderer,
    frame: Frame,
    lens: &Lens,
    swing: &Swing,
    info: Value,
) -> Result<Clip> {
    let start: i32 = serde_json::from_value(info["start"].clone()).map_err(err)?;
    let offset = number(&info, "offset")?;
    if !(-240..=0).contains(&start) || !(0.0..1.).contains(&offset) {
        return Err("bad rear timing".into());
    }
    let indoor = frame.indoor;
    let mut codec = jpeg::Encoder::open()?;
    let mut rng = Rng::new(frame.seed.into());
    let sigma = uniform(&mut rng, 0.35, 0.82);
    let quality = 77 + rng.index(21) as u8;
    let mut out = Clip {
        info,
        ..Clip::default()
    };
    for k in start..if indoor { 12 } else { 20 } {
        let t = (k as f64 + offset) / 240.;
        let pos = swing.ball(t);
        if (indoor && pos.x + RADIUS >= 2.5) || pos.z < RADIUS {
            break;
        }
        let mut data = renderer.frame(&lens.camera, swing, t, frame)?;
        let [x, y, d] = lens.project(pos);
        let fraction =
            crate::spin_evidence::dual::engine::visible_fraction(data.iter().map(|p| p[3]), d);
        pixels::blur(&mut data, 960, sigma);
        let mut bytes = Vec::with_capacity(data.len() * 3);
        for p in data {
            let noise = (rng.normal() * 2.3) as i16;
            bytes.extend(
                p[..3]
                    .iter()
                    .rev()
                    .map(|&v| (v as i16 + noise).clamp(0, 255) as u8),
            );
        }
        out.frames
            .push(jpeg::encode(codec.as_mut(), &bytes, quality)?);
        out.truth.push([x, y, d, fraction, t]);
    }
    Ok(out)
}
pub fn rear(folder: &Path, split: &str, count: usize, pool: &Pool) -> Result<()> {
    if !matches!(split, "train" | "test" | "benchmark") || count == 0 || count > 299000 {
        return Err("invalid rear split or size".into());
    }
    fresh(folder)?;
    let renderer = Renderer::new(960, 540, false)?;
    for i in 0..count {
        rear_clip(pool, split, i, &renderer)?.write(&folder.join(format!("{i:04}.npz")))?;
    }
    Ok(())
}
fn placed(
    pool: &Pool,
    split: &str,
    i: usize,
    seed: u32,
    (cm, angle): (u32, u32),
) -> Result<Sequence> {
    let mut rng = Rng::new(seed.into());
    let (shot, empirical) = launch(pool, &mut rng, split, i, true);
    let indoor = i.is_multiple_of(2);
    let miss = i / 2 % 10 == 9;
    let swing = Swing::inferred(shot, Air::Regulation(pool.params), miss, true)?;
    let offset = rng.uniform();
    let start = -(7 + rng.index(3) as i32);
    let exposure = if indoor {
        uniform(&mut rng, 0.00035, 0.00135)
    } else {
        uniform(&mut rng, 0.00018, 0.0008)
    };
    let lens = Lens::placement(cm as f64, angle as f64, &mut Rng::new(seed as u64 + 100000))?;
    let info = json!({"club":CLUBS[swing.club as usize],"shot":shot,"miss":miss,"params":pool.params,"empirical":empirical,"cm":cm,"angle":angle});
    Ok(finish(Sequence {
        lens,
        swing,
        frame: Frame {
            seed,
            indoor,
            exposure,
            ..Frame::default()
        },
        size: [960, 540],
        offset,
        start,
        stop: 13,
        sigma: 0.,
        quality: 0,
        noise: 0.,
        info,
    }))
}
pub fn placement(
    folder: &Path,
    split: &str,
    n: usize,
    workers: usize,
    pool: &Pool,
    grid: &[(u32, u32)],
) -> Result<()> {
    let first = match split {
        "train" => 801000,
        "grid" => 902000,
        "confirm" => 953000,
        "residual" => 1100000,
        "audit" => 1200000,
        _ => return Err("unknown placement split".into()),
    };
    let field = matches!(split, "residual" | "audit");
    if n == 0 || n > 10000 || (field && n < curriculum::MIN_VIDEO) {
        return Err("invalid placement count".into());
    }
    let valid = |(h, a): &(u32, u32)| {
        if split == "audit" {
            AUDIT.contains(&(*h, *a))
        } else {
            GRID_HEIGHTS.contains(h) && GRID_ANGLES.contains(a)
        }
    };
    if grid.is_empty()
        || !grid.iter().all(valid)
        || grid.iter().collect::<BTreeSet<_>>().len() != grid.len()
    {
        return Err("expected distinct permitted camera positions".into());
    }
    fresh(folder)?;
    let mut rng = Rng::new(123);
    let mut assignments = Vec::with_capacity(n);
    while assignments.len() < n {
        assignments.extend(rng.permutation(grid.len()));
    }
    let jobs = (0..n)
        .flat_map(|i| {
            let positions = if matches!(split, "train" | "residual") {
                std::slice::from_ref(&grid[assignments[i]])
            } else {
                grid
            };
            positions.iter().map(move |&pose| (i, pose))
        })
        .collect::<Vec<_>>();
    generate(&jobs, workers, true, |renderer, &(i, (cm, angle))| {
        let seed = first + i as u32;
        let path = folder.join(format!("{i:04}-{cm:02}-{angle:02}.npz"));
        if field {
            let mut req = field::Request::new(seed, true);
            req.pose = Some([cm as usize, angle as usize]);
            req.write(renderer, &path)
        } else {
            detailed(&placed(pool, split, i, seed, (cm, angle))?, renderer)?.write(&path)
        }
    })
}
