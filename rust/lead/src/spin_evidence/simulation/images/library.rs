//! Synthetic 960×540 research libraries. The original rear-view dataset,
//! detailed placement sweep and field curriculum use different optics.
use super::*;
use crate::{
    launch::{Air, Shot},
    spin_evidence::dual::scene::impact::Delivery,
};
use curriculum::{COLORS, LIGHTS};
#[cfg(test)]
mod tests;

const CLUBS: [&str; 3] = ["Driver", "Iron", "Wedge"];

fn random_shot(rng: &mut Rng, kind: usize) -> Shot {
    let (low, high) = [
        ([106., 8., -11., 1550., -23.], [175., 15., 11., 3100., 23.]),
        ([73., 16., -13., 2900., -22.], [127., 24., 13., 5950., 22.]),
        ([43., 28., -14., 4100., -17.], [89., 39., 14., 8600., 17.]),
    ][kind];
    std::array::from_fn(|i| uniform(rng, low[i], high[i]))
}
fn finish(mut request: Sequence) -> Sequence {
    let mut rng = Rng::new(request.frame.seed as u64);
    request.sigma = uniform(&mut rng, 0.41, 0.83);
    request.quality = 77 + rng.index(20) as u8;
    request.noise = if request.frame.indoor { 3.6 } else { 2.2 };
    request.frame.samples = 5;
    request.frame.distortion = request.lens.k1;
    let attrs = json!({"seed":request.frame.seed,"inside":request.frame.indoor,"format":"bgr","camera":request.lens.metadata(),
        "exposure":request.frame.exposure,"offset":request.offset,"start":request.start});
    request
        .info
        .as_object_mut()
        .unwrap()
        .extend(attrs.as_object().unwrap().clone());
    request
}

#[derive(Clone, Copy, Debug)]
pub struct Situation {
    pub seed: u32,
    pub color: &'static str,
    pub light: &'static str,
    pub indoor: bool,
    pub miss: bool,
    pub foam: bool,
    pub practice: bool,
}
pub fn situations(split: &str) -> Result<Vec<Situation>> {
    let (first, n) = match split {
        "train" => (3_100_000, 30),
        "test" => (3_200_000, 6),
        "foam" => (3_300_000, 3),
        "practice" => (3_400_000, 12),
        "confirm" => (3_500_000, 4),
        _ => return Err("unknown color split".into()),
    };
    let practice = matches!(split, "practice" | "confirm");
    let foam = practice || split == "foam";
    let mut rows = vec![];
    for rep in 0..n {
        for (c, color) in COLORS.into_iter().enumerate() {
            for (l, light) in LIGHTS.into_iter().enumerate() {
                for indoor in [false, true] {
                    rows.push(Situation {
                        seed: first + rows.len() as u32,
                        color,
                        light,
                        indoor,
                        miss: !foam && (rep + c + l) % 6 == 5,
                        foam,
                        practice,
                    });
                }
            }
        }
    }
    Ok(rows)
}
impl Situation {
    pub fn prepare(self) -> Result<Sequence> {
        let Self {
            seed,
            color,
            light,
            indoor,
            miss,
            foam,
            practice,
        } = self;
        let mut rng = Rng::new(seed as u64);
        let (mut appearance, mut mat) = appearance(color, light, &mut rng)?;
        let mut marking = if foam { 5 } else { 0 };
        if practice {
            marking = if rng.uniform() < 0.25 { 3 } else { 5 };
            if rng.uniform() < 0.22 {
                appearance.mat_gain = [1.; 3];
                mat = 0;
            }
        }
        let (swing, shot) = if foam {
            (Delivery::new(seed, true)?.swing, None)
        } else {
            let kind = rng.index(3);
            let shot = random_shot(&mut rng, kind);
            (
                Swing::inferred(shot, Air::default(), miss, true)?,
                Some(shot),
            )
        };
        let cm = 12 + rng.index(94);
        let angle = rng.index(66);
        let lens = Lens::placement(cm as f64, angle as f64, &mut rng)?;
        let offset = rng.uniform();
        let exposure = uniform(
            &mut rng,
            0.00018,
            if indoor || light == "dim" {
                0.00135
            } else {
                0.00085
            },
        );
        let start = -(7 + rng.index(3) as i32);
        let frame = Frame {
            indoor,
            seed,
            appearance,
            marking,
            exposure,
            ..Frame::default()
        };
        let info = json!({"color":color,"light":light,"mat":mat,"miss":miss,"club":CLUBS[swing.club as usize],"shot":shot,"foam":foam,"marking":marking,"cm":cm,"angle":angle,"empirical":false});
        Ok(finish(Sequence {
            lens,
            swing,
            frame,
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
}
pub fn shot(job: &matrix::Job, demo: bool) -> Result<Sequence> {
    let (seed, club, kind, foam) = job;
    let seed = *seed;
    if !demo && seed >= 4_400_000 {
        return field::Request::new(seed, true).prepare();
    }
    let mut info = matrix::sample(club, kind, seed.into(), *foam, None, None)?;
    let swing = Swing::matrix(&info)?;
    let mut rng = Rng::new(seed as u64 + 71000);
    let indoor = seed % 2 == 1;
    let color = COLORS[rng.index(COLORS.len())];
    let light = LIGHTS[rng.index(LIGHTS.len())];
    let (appearance, mat) = appearance(color, light, &mut rng)?;
    let mut frame = Frame {
        indoor,
        seed,
        appearance,
        ..Frame::default()
    };
    equipment(&mut frame, &info)?;
    let mut cm = 16 + rng.index(90);
    let mut angle = rng.index(65);
    if demo {
        (cm, angle) = (90, 45);
    }
    let lens = Lens::placement(cm as f64, angle as f64, &mut rng)?;
    let offset = rng.uniform();
    frame.exposure = uniform(
        &mut rng,
        0.00016,
        if indoor || light == "dim" {
            0.00118
        } else {
            0.00075
        },
    );
    if demo {
        frame.exposure = 0.0003;
    }
    let stop = if info["shot"][0].as_f64().ok_or("missing shot speed")? < 30. {
        24
    } else {
        13
    };
    frame.marking = if rng.uniform() < 0.18 {
        3
    } else if info["foam"] == true {
        5
    } else {
        0
    };
    if info["miss"] == true {
        info["shot"] = Value::Null;
    }
    let attrs = json!({"color":color,"light":light,"mat":mat,"marking":frame.marking,"cm":cm,"angle":angle,"empirical":false});
    info.as_object_mut()
        .unwrap()
        .extend(attrs.as_object().unwrap().clone());
    Ok(finish(Sequence {
        lens,
        swing,
        frame,
        size: [960, 540],
        offset,
        start: -7,
        stop,
        sigma: 0.,
        quality: 0,
        noise: 0.,
        info,
    }))
}
pub fn detailed(sequence: &Sequence, renderer: &Renderer) -> Result<Clip> {
    // Historical color and placement labels used the regulation diameter
    // for all balls. The later field panel explicitly scales the label.
    if sequence.info.get("curriculum").is_some() {
        sequence.render(renderer)
    } else {
        sequence.render_with_radius(renderer, RADIUS)
    }
}
fn fresh(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder).map_err(err)?;
    for f in fs::read_dir(folder).map_err(err)? {
        if f.map_err(err)?
            .path()
            .extension()
            .is_some_and(|e| e == "npz")
        {
            return Err("use a fresh dataset directory".into());
        }
    }
    Ok(())
}
pub(super) fn generate<T: Sync>(
    items: &[T],
    workers: usize,
    detailed: bool,
    render: impl Fn(&Renderer, &T) -> Result<()> + Sync,
) -> Result<()> {
    if workers == 0 || items.is_empty() {
        return Err("need workers and clips".into());
    }
    let n = workers
        .min(items.len())
        .min(std::thread::available_parallelism().map_err(err)?.get());
    std::thread::scope(|scope| {
        let mut tasks = vec![];
        for group in items.chunks(items.len().div_ceil(n)) {
            let render = &render;
            tasks.push(scope.spawn(move || -> Result<()> {
                let renderer = Renderer::new(960, 540, detailed)?;
                for item in group {
                    render(&renderer, item)?;
                }
                Ok(())
            }));
        }
        for t in tasks {
            t.join().map_err(|_| "render worker stopped")??;
        }
        Ok(())
    })
}
pub fn colors(root: &Path, split: &str, workers: usize) -> Result<()> {
    let rows = situations(split)?;
    let folder = root.join(split);
    fresh(&folder)?;
    generate(&rows, workers, true, |renderer, row| {
        detailed(&row.prepare()?, renderer)?.write(&folder.join(format!("{}.npz", row.seed)))
    })
}
pub fn shots(root: &Path, split: &str, workers: usize) -> Result<()> {
    let jobs = matrix::training_plan(split)?;
    let folder = root.join(split);
    fresh(&folder)?;
    generate(&jobs, workers, true, |renderer, job| {
        let path = folder.join(format!("{}.npz", job.0));
        if job.0 >= 4_400_000 {
            return field::Request::new(job.0, true).write(renderer, &path);
        }
        detailed(&shot(job, false)?, renderer)?.write(&path)
    })
}
mod rear;
pub use rear::{placement, rear, rear_height, Pool, AUDIT, GRID_ANGLES, GRID_HEIGHTS};
