//! Multi-scale landmark fit with a projected limited-memory BFGS update.
use super::{blur, from_fn, project, Burst, Geometry, Options, Parameters, Pose, Result, P};

const W: usize = 270;
const H: usize = 260;
type Field = [Vec<f64>; 5];

fn crop(data: &[u8], width: usize, x: usize, y: usize) -> Vec<f64> {
    (y..y + H)
        .flat_map(|j| {
            data[j * width + x..j * width + x + W]
                .iter()
                .map(|&v| v as f64)
        })
        .collect()
}

fn field(frame: &[f64], background: &[f64], wood: bool, difference: bool) -> Field {
    let sigma = if difference { 0.85 } else { 1. };
    let im = blur(frame, W, sigma, 2, false);
    let bg = blur(background, W, sigma, 2, false);
    let smooth = if difference {
        blur(&im, W, 5., 20, false)
    } else {
        blur(&im, W, 6., 24, false)
    };
    let delta: Vec<_> = im.iter().zip(bg).map(|(a, b)| a - b).collect();
    let clip = |x: f64| x.clamp(0., 1.);
    let moving: Vec<_> = delta
        .iter()
        .map(|d| {
            if difference {
                clip((d.abs() - 5.) / 25.)
            } else {
                clip((d.abs() - 10.) / 45.)
            }
        })
        .collect();
    let edge = if difference { &delta } else { &im };
    let mut output = from_fn(|_| Vec::with_capacity(W * H));
    for i in 0..W * H {
        let (x, y) = (i % W, i / W);
        let (l, r) = (
            if x == 0 { 1 } else { x - 1 },
            if x == W - 1 { W - 2 } else { x + 1 },
        );
        let (u, b) = (
            if y == 0 { 1 } else { y - 1 },
            if y == H - 1 { H - 2 } else { y + 1 },
        );
        let dx = edge[u * W + r] + 2. * edge[y * W + r] + edge[b * W + r]
            - edge[u * W + l]
            - 2. * edge[y * W + l]
            - edge[b * W + l];
        let dy = edge[b * W + l] + 2. * edge[b * W + x] + edge[b * W + r]
            - edge[u * W + l]
            - 2. * edge[u * W + x]
            - edge[u * W + r];
        let magnitude = dx.hypot(dy);
        let d = delta[i];
        let motion = moving[i];
        let (white, contour, dark, contrast) = if difference {
            let ridge = clip((magnitude - 6.) / 75.);
            (
                ridge,
                ridge,
                clip((-d - 4.) / 25.),
                clip((im[i] - smooth[i]).abs() / 10.),
            )
        } else {
            let mut white = clip((im[i] - 177.) / 45.) * clip((d - 4.) / 20.);
            let mut dark = clip((-d - 10.) / 42.);
            if wood {
                white = clip((im[i] - 145.) / 85.);
                dark = 0.4 * dark + 0.6 * motion;
            }
            let mut adjacent = 0_f64;
            if magnitude > 20. {
                for row in y.saturating_sub(3)..=(y + 3).min(H - 1) {
                    for &v in &moving[row * W + x.saturating_sub(3)..=row * W + (x + 3).min(W - 1)]
                    {
                        adjacent = adjacent.max(v);
                    }
                }
            }
            (
                white,
                adjacent * clip((magnitude - 20.) / 160.),
                dark,
                clip((im[i] - smooth[i]).abs() / 30.),
            )
        };
        let values = [
            white,
            contour,
            0.8 * dark + 0.2 * motion,
            motion * (0.4 + 0.6 * contrast),
            motion * contrast,
        ];
        for (dst, val) in output.iter_mut().zip(values) {
            dst.push(val);
        }
    }
    output
}

fn interpolate(a: &[f64], p: P) -> (f64, P) {
    if !(0.0..=269.).contains(&p.x) || !(0.0..=259.).contains(&p.y) {
        return (0., P::ZERO);
    }
    let x = (p.x as usize).min(W - 2);
    let y = (p.y as usize).min(H - 2);
    let (dx, dy) = (p.x - x as f64, p.y - y as f64);
    let j = y * W + x;
    let (v00, v01, v10, v11) = (a[j], a[j + 1], a[j + W], a[j + W + 1]);
    let x0 = v00 + dx * (v01 - v00);
    let x1 = v10 + dx * (v11 - v10);
    (
        x0 + dy * (x1 - x0),
        P::new((v01 - v00) * (1. - dy) + (v11 - v10) * dy, x1 - x0),
    )
}

fn dot(a: &Parameters, b: &Parameters) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn update(a: &mut Parameters, b: &Parameters, f: f64) {
    for (x, y) in a.iter_mut().zip(b) {
        *x += f * y;
    }
}
fn optimize(
    mut z: Parameters,
    steps: usize,
    objective: impl Fn(Parameters) -> (f64, Parameters),
) -> Parameters {
    let (mut value, mut g) = objective(z);
    let mut history: std::collections::VecDeque<(Parameters, Parameters, f64)> =
        std::collections::VecDeque::new();
    for _ in 0..steps {
        let mut p = g;
        let mut alpha = [0.; 10];
        for (j, (s, y, rho)) in history.iter().enumerate().rev() {
            alpha[j] = rho * dot(s, &p);
            update(&mut p, y, -alpha[j]);
        }
        if let Some((s, y, _)) = history.back() {
            p = p.map(|v| v * dot(s, y) / dot(y, y));
        }
        for (j, (s, y, rho)) in history.iter().enumerate() {
            let beta = rho * dot(y, &p);
            update(&mut p, s, alpha[j] - beta);
        }
        if dot(&g, &p) <= 0. {
            p = g;
            history.clear();
        }
        let mut rate = if history.is_empty() {
            1. / dot(&p, &p).sqrt().max(1.)
        } else {
            1.
        };
        let mut step = None;
        for _ in 0..10 {
            let next = from_fn(|i| (z[i] - rate * p[i]).clamp(-2.7, 2.7));
            let s = from_fn(|i| next[i] - z[i]);
            let slope = dot(&g, &s);
            if slope < 0. {
                let (cost, gradient) = objective(next);
                if cost <= value + 0.0001 * slope {
                    step = Some((next, s, cost, gradient));
                    break;
                }
            }
            rate *= 0.5;
        }
        let Some((next, s, cost, grad)) = step else {
            break;
        };
        let y = from_fn(|i| grad[i] - g[i]);
        let sy = dot(&s, &y);
        if sy > 1e-12 {
            if history.len() == 10 {
                history.pop_front();
            }
            history.push_back((s, y, sy.recip()));
        }
        z = next;
        if value - cost <= 1e-6 * value.abs().max(cost.abs()).max(1.) {
            break;
        }
        value = cost;
        g = grad;
    }
    z
}

pub(super) fn solve(
    burst: &Burst,
    ctx: &Geometry,
    times: &[f64],
    frames: &[&Vec<u8>],
    bg: &[u8],
    options: Options,
) -> Result<Option<Pose>> {
    let n = ctx.parts.len();
    let reference = project(burst.camera, ctx, times, &ctx.prior);
    let mut fields = Vec::with_capacity(frames.len());
    let mut boxes = vec![];
    for (p, frame) in reference.chunks_exact(n).zip(frames) {
        let center = p[..40].iter().sum::<P>() / 40. - burst.origin;
        let x = (center.x.round_ties_even() - 135.).clamp(0., (burst.width - W) as f64) as usize;
        let y = (center.y.round_ties_even() - 155.).clamp(0., (burst.height - H) as f64) as usize;
        boxes.push(P::new(x as f64, y as f64) + burst.origin);
        fields.push(field(
            &crop(frame, burst.width, x, y),
            &crop(bg, burst.width, x, y),
            ctx.wood,
            options.difference,
        ));
    }
    let part_weight = if ctx.wood {
        [2.8, 1.6, 0.7, 1.2, 1.3]
    } else {
        [2., 0.7, 1., 1.1, 1.4]
    };
    let weights: Vec<_> = ctx
        .parts
        .iter()
        .map(|&k| {
            if options.only.is_none_or(|c| c[k]) {
                part_weight[k]
            } else {
                0.
            }
        })
        .collect();
    let total = weights.iter().sum::<f64>();
    if total <= 0. {
        return Err("expected active landmarks".into());
    }
    let weight: Vec<_> = times
        .iter()
        .flat_map(|t| {
            let temporal =
                (1.3 - t.abs() * 22.).clamp(0.35, 1.) * if t.abs() < 0.0015 { 0.28 } else { 1. };
            weights.iter().map(move |w| w * 40. / total * temporal)
        })
        .collect();
    let params = |z: Parameters| from_fn(|i| ctx.prior[i] + ctx.spread[i] * z[i]);
    let locations = |z: Parameters| project(burst.camera, ctx, times, &params(z));
    let mut z = [0.; 18];
    let mut maps: Vec<Field> = vec![];
    for (sigma, radius, steps) in [(12., 48, 18), (5., 20, 22), (2.2, 9, 28)] {
        maps.clear();
        for f in &fields {
            maps.push(from_fn(|k| blur(&f[k], W, sigma, radius, false)));
        }
        let strength = options.prior_strength;
        z = optimize(z, steps, |q| {
            let pixels = locations(q);
            let mut cost = strength * 0.5 * dot(&q, &q);
            let mut dp = Vec::with_capacity(pixels.len());
            for (i, &p) in pixels.iter().enumerate() {
                let (v, g) = interpolate(&maps[i / n][ctx.parts[i % n]], p - boxes[i / n]);
                cost -= 0.13 * weight[i] * (0.15 + v).ln();
                dp.push((-0.13 * weight[i] / (0.15 + v)) * g);
            }
            let gradient = from_fn(|j| {
                let mut next = q;
                next[j] += 0.001;
                let change = locations(next)
                    .iter()
                    .zip(&pixels)
                    .zip(&dp)
                    .map(|((&a, &b), &d)| d.dot(a - b))
                    .sum::<f64>();
                change / 0.001 + strength * q[j]
            });
            (cost, gradient)
        });
        if z.iter().any(|x| !x.is_finite()) {
            return Ok(None);
        }
    }
    let mut seen = [0; 2];
    let mut support = [0.; 5];
    for (j, pixels) in locations(z).chunks_exact(n).enumerate() {
        let mut values = [0.; 5];
        let mut count = [0usize; 5];
        for (&p, &part) in pixels.iter().zip(&ctx.parts) {
            values[part] += interpolate(&maps[j][part], p - boxes[j]).0;
            count[part] += 1;
        }
        for k in 0..5 {
            values[k] /= count[k] as f64;
            support[k] += values[k] / times.len() as f64;
        }
        let t = times[j];
        if values[1] >= 0.05
            && values[2] >= 0.10
            && values[3] + values[4] >= 0.08
            && t.abs() > 0.001
        {
            seen[usize::from(t > 0.)] += 1;
        }
    }
    if seen.iter().any(|&n| n < 2)
        || support[0] < 0.12
        || support[1] < 0.095
        || support[2] < 0.18
        || support[3] + support[4] < 0.15
    {
        return Ok(None);
    }
    Ok(Some(Pose {
        parameters: params(z),
        support,
        wood: ctx.wood,
    }))
}
