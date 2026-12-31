//! Local coordinates are right, forward and up in metres. A revisit only
//! pays for newly displaced material. Elastic contact is recorded separately.
use super::*;
use glam::DVec2;

pub const DX: f64 = 0.0025;
const X: usize = 161;
const Y: usize = 101;

pub fn lie(x: f64, y: f64, rise: f64) -> f64 {
    let profile = |t: f64| 0.5 + 0.5 * (PI * t.clamp(-1., 1.)).cos();
    rise * profile(x / 0.16) * profile((y - 0.10) / 0.10)
}
pub fn coordinate(k: usize) -> DVec2 {
    DVec2::new((k / Y) as f64 * DX - 0.2, (k % Y) as f64 * DX)
}
pub struct Cut {
    pub rise: f64,
    pub depth: Vec<f64>,
    pub onset: Vec<f64>,
    pub peak_time: Vec<f64>,
    pub velocity: V,
    pub min_sole: f64,
    pub soil_entry: Option<f64>,
    pub penetration: f64,
    pub yield_depth: f64,
}
impl Cut {
    pub fn volume(&self) -> f64 {
        self.depth.iter().sum::<f64>() * DX * DX
    }
    pub fn remaining(&self, x: f64, y: f64) -> f64 {
        let a = ((x + 0.2) / DX).clamp(0., X as f64 - 1.00001);
        let b = (y / DX).clamp(0., Y as f64 - 1.00001);
        let i = a as usize;
        let j = b as usize;
        let row = |k: usize| {
            self.depth[k * Y + j] * (1. - b.fract()) + self.depth[k * Y + j + 1] * b.fract()
        };
        lie(x, y, self.rise) - row(i) * (1. - a.fract()) - row(i + 1) * a.fract()
    }
    pub fn average_time(&self) -> Result<f64> {
        let sum = self.depth.iter().sum::<f64>();
        if sum <= 0. {
            return Err("no excavated material".into());
        }
        Ok(self
            .depth
            .iter()
            .zip(&self.peak_time)
            .map(|(x, y)| x * y)
            .sum::<f64>()
            / sum)
    }
    fn cells(&self) -> impl Iterator<Item = usize> + '_ {
        self.depth
            .iter()
            .enumerate()
            .filter_map(|(i, &v)| (v > 0.).then_some(i))
    }
}

pub struct Sweep {
    field: Cut,
    samples: Vec<(f64, V)>,
}
impl Sweep {
    pub fn new(rise: f64, yield_depth: f64) -> Result<Self> {
        if !(0.0..=0.020).contains(&rise) || !(0.0..=0.01).contains(&yield_depth) {
            return Err("invalid lie or yield depth".into());
        }
        Ok(Self {
            samples: vec![],
            field: Cut {
                rise,
                depth: vec![0.; X * Y],
                onset: vec![f64::INFINITY; X * Y],
                peak_time: vec![0.; X * Y],
                velocity: V::ZERO,
                min_sole: f64::INFINITY,
                soil_entry: None,
                penetration: 0.,
                yield_depth,
            },
        })
    }
    pub fn observe(&mut self, t: f64, points: &[V]) -> Result<()> {
        if !t.is_finite()
            || self.samples.last().is_some_and(|v| v.0 >= t)
            || points.is_empty()
            || points.iter().any(|p| !p.is_finite())
        {
            return Err("invalid club sweep".into());
        }
        self.samples
            .push((t, points.iter().sum::<V>() / points.len() as f64));
        let field = &mut self.field;
        for &p in points {
            field.min_sole = field.min_sole.min(p.z);
            if p.z >= field.rise {
                continue;
            }
            let penetration = lie(p.x, p.y, field.rise) - p.z;
            if penetration > 0. {
                field.soil_entry.get_or_insert(t);
                field.penetration = field.penetration.max(penetration);
            }
            let delta = penetration - field.yield_depth;
            if delta <= 0. {
                continue;
            }
            let i = ((p.x + 0.2) / DX).round_ties_even() as usize;
            let j = (p.y / DX).round_ties_even() as usize;
            if !(1..X - 1).contains(&i) || !(1..Y - 1).contains(&j) {
                return Err("cut beyond the supported soil patch".into());
            }
            let k = i * Y + j;
            if delta > field.depth[k] {
                field.depth[k] = delta;
                field.peak_time[k] = t;
            }
            field.onset[k] = field.onset[k].min(t);
        }
        Ok(())
    }
    pub fn finish(mut self) -> Result<Cut> {
        let samples = &self.samples;
        if samples.len() < 2 {
            return Err("need at least two poses".into());
        }
        let k = (0..samples.len())
            .min_by(|&i, &j| samples[i].0.abs().total_cmp(&samples[j].0.abs()))
            .unwrap();
        let slope =
            |i: usize| (samples[i + 1].1 - samples[i].1) / (samples[i + 1].0 - samples[i].0);
        self.field.velocity = if k == 0 {
            slope(0)
        } else if k == samples.len() - 1 {
            slope(k - 1)
        } else {
            let a = samples[k].0 - samples[k - 1].0;
            let b = samples[k + 1].0 - samples[k].0;
            (b * slope(k - 1) + a * slope(k)) / (a + b)
        };
        Ok(self.field)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fragment {
    pub birth: f64,
    pub xyz: V,
    pub velocity: V,
    pub mass: f64,
    pub area: f64,
    pub radius: f64,
}
#[derive(PartialEq, Debug)]
pub struct Debris {
    pub pieces: Vec<Fragment>,
    pub work: f64,
    pub energy: f64,
}
#[derive(Clone, Copy)]
pub struct Soil {
    pub density: f64,
    pub resistance: f64,
    pub fraction: f64,
    pub seed: u64,
}
impl Default for Soil {
    fn default() -> Self {
        Self {
            density: 1150.,
            resistance: 120000.,
            fraction: 0.12,
            seed: 171,
        }
    }
}

// Weighted choice without replacement in the same batches as the archived
// Generator. Repeated indices in a batch consume a draw but cannot seed twice.
fn choose(rng: &mut Rng, mass: &[f64], n: usize) -> Vec<usize> {
    let total = mass.iter().sum::<f64>();
    let mut weights = mass.iter().map(|m| m / total).collect::<Vec<_>>();
    let mut selected = vec![];
    while selected.len() < n {
        let mut sum = 0.;
        let mut cdf = weights
            .iter()
            .map(|p| {
                sum += p;
                sum
            })
            .collect::<Vec<_>>();
        for v in &mut cdf {
            *v /= sum;
        }
        for _ in selected.len()..n {
            let p = rng.uniform();
            let k = cdf.partition_point(|&x| x <= p);
            if weights[k] > 0. {
                weights[k] = 0.;
                selected.push(k);
            }
        }
    }
    selected
}

pub fn fragments(field: &Cut, soil: Soil) -> Result<Option<Debris>> {
    let Soil {
        density,
        resistance,
        fraction,
        seed,
    } = soil;
    if !(0. < fraction
        && fraction <= 1.
        && 0. < density
        && density < 5000.
        && 0. < resistance
        && resistance < 1e7)
    {
        return Err("invalid turf parameters".into());
    }
    let cells = field.cells().collect::<Vec<_>>();
    if cells.is_empty() {
        return Ok(None);
    }
    let volume = field.volume();
    let mut rng = Rng::new(seed);
    let n = ((volume / 4e-7).round_ties_even() as usize).clamp(1, 39.min(cells.len()));
    let mass = cells
        .iter()
        .map(|&i| field.depth[i] * DX * DX * density)
        .collect::<Vec<_>>();
    let seeds = choose(&mut rng, &mass, n)
        .into_iter()
        .map(|k| coordinate(cells[k]))
        .collect::<Vec<_>>();
    let mut pieces = vec![
        Fragment {
            birth: f64::NEG_INFINITY,
            xyz: V::ZERO,
            velocity: V::ZERO,
            mass: 0.,
            area: 0.,
            radius: 0.
        };
        n
    ];
    for (&k, m) in cells.iter().zip(mass) {
        let xy = coordinate(k);
        let group = (0..seeds.len())
            .min_by(|&i, &j| {
                xy.distance_squared(seeds[i])
                    .total_cmp(&xy.distance_squared(seeds[j]))
            })
            .unwrap();
        let p = &mut pieces[group];
        p.mass += m;
        p.birth = p.birth.max(field.peak_time[k]);
        p.xyz += m * xy.extend(0.);
    }
    let v = field.velocity.truncate();
    let heading = v / v.length().max(1e-9);
    let across = DVec2::new(-heading.y, heading.x);
    for p in &mut pieces {
        p.radius = (3. * p.mass / (4. * PI * density)).cbrt();
        p.area = PI * p.radius * p.radius;
        p.xyz /= p.mass;
        p.xyz.z = field.remaining(p.xyz.x, p.xyz.y) + p.radius;
        p.velocity = (heading + rng.normal() * 0.21 * across).extend(0.);
    }
    for p in &mut pieces {
        p.velocity.z = 0.24 + rng.uniform() * (0.69 - 0.24);
    }
    for p in &mut pieces {
        p.velocity *= 0.62 + rng.uniform() * (1.30 - 0.62);
    }
    let kinetic = |pieces: &[Fragment]| {
        0.5 * pieces
            .iter()
            .map(|p| p.mass * p.velocity.length_squared())
            .sum::<f64>()
    };
    let work = volume * resistance;
    let max = pieces
        .iter()
        .map(|p| p.velocity.length())
        .fold(0., f64::max);
    let scale = (fraction * work / kinetic(&pieces))
        .sqrt()
        .min(0.55 * v.length() / max);
    for p in &mut pieces {
        p.velocity *= scale;
    }
    Ok(Some(Debris {
        work,
        energy: kinetic(&pieces),
        pieces,
    }))
}
pub fn metrics(field: &Cut, debris: Option<&Debris>) -> Value {
    let cells = field.cells().map(coordinate).collect::<Vec<_>>();
    let lo = cells
        .iter()
        .copied()
        .fold(DVec2::splat(f64::INFINITY), DVec2::min);
    let hi = cells
        .iter()
        .copied()
        .fold(DVec2::splat(f64::NEG_INFINITY), DVec2::max);
    let forward = (!cells.is_empty()).then_some([lo.y * 1000., hi.y * 1000.]);
    let width = if cells.is_empty() {
        0.
    } else {
        1000. * (hi.x - lo.x + DX)
    };
    json!({"min_sole_mm":field.min_sole*1000.,"rise_mm":field.rise*1000.,"penetration_mm":field.penetration*1000.,"depth_mm":field.depth.iter().copied().fold(0.,f64::max)*1000.,"contact_ms":field.soil_entry.map(|t|t*1000.),"forward_mm":forward,"width_mm":width,"volume_cm3":field.volume()*1e6,"fragments":debris.map_or(0,|d|d.pieces.len()),"grams":debris.map_or(0.,|d|d.pieces.iter().map(|p|p.mass).sum::<f64>()*1000.),"work_j":debris.map_or(0.,|d|d.work),"ejection_j":debris.map_or(0.,|d|d.energy)})
}
