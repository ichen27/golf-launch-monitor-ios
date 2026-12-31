//! Native grayscale rasterization. Geometry, row time, exposure and seed order
//! follow the original study. Edge antialiasing and blur are native kernels,
//! so pixels are not a byte oracle for the archived OpenCV drawings.
use super::*;
const N: usize = WIDTH * HEIGHT;
fn mix(pixel: &mut u8, color: f64, w: f64) {
    *pixel = (*pixel as f64 + (color - *pixel as f64) * w.clamp(0., 1.)).round_ties_even() as u8;
}
fn bounds(a: P, b: P, pad: f64) -> [usize; 4] {
    let lo = a.min(b) - P::splat(pad);
    let hi = a.max(b) + P::splat(pad);
    [
        (lo.x as usize).min(WIDTH),
        (lo.y as usize).min(HEIGHT),
        (hi.x.ceil() as usize).min(WIDTH),
        (hi.y.ceil() as usize).min(HEIGHT),
    ]
}
fn line(dst: &mut [u8], a: P, b: P, color: f64, width: f64) {
    let [x0, y0, x1, y1] = bounds(a, b, width + 1.);
    let d = b - a;
    let l = d.length_squared().max(1e-12);
    for y in y0..y1 {
        for x in x0..x1 {
            let q = P::new(x as f64, y as f64) - a;
            let r = (q - d * (q.dot(d) / l).clamp(0., 1.)).length();
            if r <= 0.5 * width + 1. {
                mix(&mut dst[y * WIDTH + x], color, 0.5 * width + 0.75 - r)
            }
        }
    }
}
fn hull(points: &[P]) -> Vec<P> {
    let mut q = points.to_vec();
    q.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let mut hull = Vec::<P>::new();
    for _ in 0..2 {
        let k = hull.len();
        for &p in &q {
            while hull.len() >= k + 2 {
                let n = hull.len();
                let u = hull[n - 2];
                let v = hull[n - 1];
                if (v - u).perp_dot(p - v) > 0. {
                    break;
                }
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
        q.reverse()
    }
    hull
}
fn polygon(dst: &mut [u8], vertices: &[P], color: u8, stroke: Option<f64>) {
    let Some(&first) = vertices.first() else {
        return;
    };
    let lo = vertices.iter().copied().fold(first, P::min);
    let hi = vertices.iter().copied().fold(first, P::max);
    let [_, y0, _, y1] = bounds(lo, hi, 1.);
    let edges = || {
        vertices
            .iter()
            .copied()
            .zip(vertices.iter().copied().cycle().skip(1))
    };
    for y in y0..y1 {
        let t = y as f64;
        let (mut left, mut right) = (WIDTH as f64, 0_f64);
        for (a, b) in edges() {
            if (a.y > t) != (b.y > t) {
                let x = a.x + (b.x - a.x) * (t - a.y) / (b.y - a.y);
                left = left.min(x);
                right = right.max(x);
            }
        }
        let (a, b) = (
            (left.round() as usize).min(WIDTH),
            (right.round() as usize).saturating_add(1).min(WIDTH),
        );
        if a < b {
            dst[y * WIDTH + a..y * WIDTH + b].fill(color)
        }
    }
    if let Some(c) = stroke {
        for (a, b) in edges() {
            line(dst, a, b, c, 1.)
        }
    }
}
fn background(q: &Shot, s: &Swing, c: &Camera, rng: &mut Rng) -> Vec<u8> {
    let (lo, hi) = if q.dim { (30., 70.) } else { (68., 111.) };
    let noise = (0..N)
        .map(|_| (rng.normal() * 9.) as f32)
        .collect::<Vec<_>>();
    let stripes = rng.index(2) != 0;
    let mut pixels = noise
        .into_iter()
        .enumerate()
        .map(|(i, v)| {
            let (x, y) = (i % WIDTH, i / WIDTH);
            let pattern = if stripes {
                9. * (x / 79 % 2) as f32
            } else {
                (6. * (y as f64 * 0.09).sin()) as f32
            };
            if x.abs_diff(172) <= 2 {
                29
            } else if y.abs_diff(437) <= 1 {
                138
            } else {
                ((lo + (hi - lo) * x as f64 / 959.) as f32 + v + pattern) as u8
            }
        })
        .collect::<Vec<_>>();
    let base = c.project(V::ZERO).round();
    let [x0, y0, x1, y1] = bounds(base, base, 13.);
    for y in y0..y1 {
        for x in x0..x1 {
            let d = (P::new(x as f64, y as f64) - base) / P::new(11., 5.);
            mix(
                &mut pixels[y * WIDTH + x],
                28.,
                0.5 + (1. - d.length()) * 6.,
            )
        }
    }
    if q.tee_m > 0.01 {
        line(&mut pixels, base, c.project(s.origin).round(), 120., 2.)
    }
    pixels
}
fn mesh(wood: bool) -> Vec<V> {
    let points = if wood {
        vec![
            [0, -48, -21],
            [0, 48, -21],
            [0, 50, 24],
            [0, -50, 24],
            [-35, -57, 10],
            [-82, -44, 6],
            [-98, -19, 0],
            [-98, 20, 0],
            [-79, 47, 6],
            [-35, 58, 11],
        ]
    } else {
        vec![
            [0, -42, -8],
            [0, 44, -8],
            [0, 43, 39],
            [0, -42, 27],
            [-19, -40, 0],
            [-19, 42, 0],
            [-9, 42, 38],
            [-9, -41, 26],
        ]
    };
    points
        .into_iter()
        .map(|v| V::from_array(v.map(f64::from)) * 0.001)
        .collect()
}
pub struct Burst {
    pub shot: Shot,
    pub swing: Swing,
    pub camera: Camera,
    pub fov: f64,
    pub tap: P,
    pub shutter: f64,
    mat: Vec<u8>,
    noise: Vec<i8>,
    jitter: [usize; FRAMES],
    offsets: Vec<f64>,
    marks: [V; 14],
    mesh: Vec<V>,
}
pub fn render(shot: &Shot, tilt: f64, shutter: f64) -> Result<Burst> {
    if !(35.0..=90.).contains(&tilt) || !(shutter > 0. && shutter <= 1. / FPS) {
        return Err("invalid camera angle or exposure".into());
    }
    let swing = shot.swing()?;
    let mut rng = stream(shot.seed, &shot.panel, 0x4d4154)?;
    let camera = Camera::new(&swing, tilt, &mut rng);
    let tap =
        camera.project(swing.origin) + P::new(rng.uniform() * 8. - 4., rng.uniform() * 8. - 4.);
    let fov = (2. * (480. / camera.focal).atan()).to_degrees();
    let mat = background(shot, &swing, &camera, &mut rng);
    let count = ((shutter * shot.speed_mps.max(shot.club_mps) * 480.) as usize).clamp(3, 13);
    let offsets = (0..count)
        .map(|i| ((i as f64 + 0.5) / count as f64 - 0.5) * shutter)
        .collect();
    let marks = std::array::from_fn(|i| {
        let k = i as f64;
        let z = 1. - 2. * (k + 0.5) / 14.;
        let (a, b) = (2.4 * k + 0.19 * (1.7 * k).cos()).sin_cos();
        let radius = (1. - z * z).sqrt();
        V::new(radius * b, radius * a, z)
    });
    let sigma = if shot.dim { 4. } else { 1.7 };
    let noise = (0..(WIDTH + 160) * (HEIGHT + 160))
        .map(|_| (sigma * rng.normal()) as i8)
        .collect();
    let jitter = std::array::from_fn(|_| rng.index(160) * (WIDTH + 160) + rng.index(160));
    Ok(Burst {
        shot: shot.clone(),
        swing,
        camera,
        fov,
        tap,
        shutter,
        mat,
        noise,
        jitter,
        offsets,
        marks,
        mesh: mesh(shot.club == "driver"),
    })
}
impl Burst {
    fn project_club(&self, t: f64) -> Vec<P> {
        let pose = self.swing.pose(t);
        let hosel = pose.head - 0.011 * pose.face.x_axis - 0.043 * pose.face.y_axis;
        self.mesh
            .iter()
            .map(|&v| pose.head + pose.face * v)
            .chain([hosel, hosel + 0.76 * pose.shaft])
            .map(|q| self.camera.project(q))
            .collect()
    }
    fn club(&self, frame: &mut [u8], t: f64) {
        let (p, prior, later) = (
            self.project_club(t),
            self.project_club(t - 0.0005),
            self.project_club(t + 0.0005),
        );
        let rate = self.shot.readout / HEIGHT as f64;
        let wood = self.shot.club == "driver";
        let mut total = vec![0u16; N];
        let mut layer = vec![0; N];
        for &dt in &self.offsets {
            layer.copy_from_slice(frame);
            let points = p
                .iter()
                .enumerate()
                .map(|(i, &x)| {
                    let v = (later[i] - prior[i]) * 1000.;
                    let tau = ((x.y - CENTER.y) * rate + dt) / (1. - v.y * rate).max(0.3);
                    ((x + tau * v) * 16.).round() / 16.
                })
                .collect::<Vec<_>>();
            let n = points.len() - 2;
            line(&mut layer, points[n], points[n + 1], 34., 5.);
            line(
                &mut layer,
                points[n],
                points[n + 1],
                if wood { 101. } else { 163. },
                2.,
            );
            polygon(
                &mut layer,
                &hull(&points[..n]),
                if wood { 35 } else { 104 },
                Some(if wood { 84. } else { 161. }),
            );
            polygon(&mut layer, &points[..4], if wood { 90 } else { 145 }, None);
            for j in 1..4 {
                let u = j as f64 / 4.;
                line(
                    &mut layer,
                    points[0].lerp(points[3], u),
                    points[1].lerp(points[2], u),
                    if wood { 58. } else { 106. },
                    1.,
                );
            }
            line(
                &mut layer,
                points[0],
                points[1],
                if self.shot.dim { 172. } else { 207. },
                2.,
            );
            for (sum, &v) in total.iter_mut().zip(&layer) {
                *sum += v as u16
            }
        }
        for (v, s) in frame.iter_mut().zip(total) {
            *v = (s as f64 / self.offsets.len() as f64).round_ties_even() as u8
        }
    }
    fn ball(&self, frame: &mut [u8], t: f64) {
        let (s, c, q) = (&self.swing, &self.camera, &self.shot);
        let moving = q.panel != "whiff" && t > -0.5 * (q.readout + self.shutter);
        let t = if moving { t } else { -0.01 };
        let offsets: &[f64] = if moving { &self.offsets } else { &[0.] };
        let project = |time| c.project(s.ball(time));
        let initial = project(t);
        let radius = 25. + (q.speed_mps * 1000. * (offsets[0].abs() + q.readout * 0.3)).floor();
        if initial.x < -radius
            || initial.x > WIDTH as f64 + radius
            || initial.y < -radius
            || initial.y > HEIGHT as f64 + radius
        {
            return;
        }
        let center = project(t + (initial.y - CENTER.y) * q.readout / HEIGHT as f64);
        let pad = 24. + (q.speed_mps * 750. * offsets[0].abs()).floor();
        let [x0, y0, x1, y1] = bounds(center, center, pad + 1.);
        let texture = s.pose(0.).turn;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let mut sums = vec![[0.; 2]; x1 - x0];
        for y in y0..y1 {
            sums.fill([0.; 2]);
            for &dt in offsets {
                let time = t + dt + (y as f64 - CENTER.y) * q.readout / HEIGHT as f64;
                let p = c.matrix * (s.ball(time) - c.eye);
                let scale = c.focal * s.radius / p.z.max(0.1);
                let turn =
                    (M::from_axis_angle(s.axis, s.omega * time.max(0.)) * texture).transpose();
                for (j, sum) in sums.iter_mut().enumerate() {
                    let ray = ((P::new((x0 + j) as f64, y as f64) - CENTER) / c.focal)
                        .extend(1.)
                        .normalize();
                    let delta = (ray * ray.dot(p) - p) / s.radius;
                    let rr = delta.length_squared();
                    let alpha = (0.5 + (1. - rr.sqrt()) * scale).clamp(0., 1.);
                    if alpha <= 0. {
                        continue;
                    }
                    let normal = c.matrix.transpose() * (delta - ray * (1. - rr).max(0.).sqrt());
                    let local = turn * normal;
                    let texture = (local * 34.)
                        .to_array()
                        .map(f64::cos)
                        .into_iter()
                        .product::<f64>();
                    let mut shade = if q.dim { 174. } else { 219. }
                        + normal.dot(V::new(-12., 4., 25.))
                        + 6. * texture;
                    if q.marked {
                        let dot = self.marks.iter().map(|&v| v.dot(local)).fold(-1., f64::max);
                        shade += (34. - shade) * ((dot - 0.974) * 68.).clamp(0., 1.);
                    }
                    sum[0] += alpha;
                    sum[1] += alpha * shade
                }
            }
            let n = offsets.len() as f64;
            for (pixel, &[a, b]) in frame[y * WIDTH + x0..y * WIDTH + x1].iter_mut().zip(&sums) {
                *pixel = (*pixel as f64 * (1. - a / n) + b / n) as u8
            }
        }
    }
    pub fn frame(&self, k: usize) -> Result<Vec<u8>> {
        if k >= FRAMES {
            return Err("frame index out of range".into());
        }
        let t = k as f64 / FPS - self.shot.impact_seconds;
        let mut frame = self.mat.clone();
        if (-1.32..2.3).contains(&(t * self.shot.club_mps)) {
            self.club(&mut frame, t)
        }
        self.ball(&mut frame, t);
        let sigma = if self.shot.dim { 0.84_f64 } else { 0.6 };
        let edge = (-0.5 / sigma.powi(2)).exp();
        let w = (256. * edge / (1. + 2. * edge)).round_ties_even() as u32;
        let kernel = |a: u32, b: u32, c: u32| w * (a + c) + (256 - 2 * w) * b;
        let mut blur = vec![0u32; N];
        for (j, row) in frame.as_chunks::<WIDTH>().0.iter().enumerate() {
            for (x, &p) in row.iter().enumerate() {
                blur[j * WIDTH + x] = kernel(
                    row[x.abs_diff(1)] as u32,
                    p as u32,
                    row[if x + 1 < WIDTH { x + 1 } else { x - 1 }] as u32,
                )
            }
        }
        for (y, row) in frame.as_chunks_mut::<WIDTH>().0.iter_mut().enumerate() {
            let (a, b) = (
                y.abs_diff(1) * WIDTH,
                if y + 1 < HEIGHT { y + 1 } else { y - 1 } * WIDTH,
            );
            let noise = self.jitter[k] + y * (WIDTH + 160);
            for (x, v) in row.iter_mut().enumerate() {
                let val = kernel(blur[a + x], blur[y * WIDTH + x], blur[b + x]);
                *v = (((val + 32768) >> 16) as i32 + self.noise[noise + x] as i32).clamp(0, 255)
                    as u8
            }
        }
        Ok(frame)
    }
}
#[test]
fn projection_miss_and_counterfactuals() -> Result<()> {
    let mut q = make_shot(10, "core")?;
    q.marked = true;
    let base = render(&q, 58., 1. / 6000.)?;
    let first = base.frame(0)?;
    let after = base.frame(LEAD + 2)?;
    for i in 0..3 {
        let mut alt = q.clone();
        if i == 0 {
            alt.spin_rpm = 0.
        }
        if i == 1 {
            alt.readout = 0.
        }
        let burst = render(&alt, 58., if i == 2 { 1. / 1800. } else { 1. / 6000. })?;
        assert_eq!(first, burst.frame(0)?);
        assert_ne!(after, burst.frame(LEAD + 2)?);
    }
    q.marked = false;
    let sum = |v: &[u8]| v.iter().map(|&x| u64::from(x)).sum::<u64>();
    assert!(sum(&render(&q, 58., 1. / 6000.)?.frame(0)?) > sum(&first));
    for (panel, tilt) in [("whiff", 45.), ("core", 58.)] {
        let mut shot = make_shot(10, panel)?;
        shot.marked = false;
        shot.dim = false;
        let b = render(&shot, tilt, 1. / 6000.)?;
        assert!((60.0..70.).contains(&b.fov) && (b.tap.y - 269.5).abs() < 5.);
        let (x, y) = (b.tap.x.round() as usize, b.tap.y.round() as usize);
        let near = |v: &[u8]| {
            (y - 12..=y + 12)
                .map(|j| {
                    *v[j * WIDTH + x - 12..=j * WIDTH + x + 12]
                        .iter()
                        .max()
                        .unwrap()
                })
                .max()
                .unwrap()
        };
        let start = b.frame(0)?;
        assert!(near(&start) > 195);
        if panel == "whiff" {
            assert!(near(&b.frame(FRAMES - 1)?) > 195);
            assert!(
                start
                    .iter()
                    .zip(b.frame(LEAD)?)
                    .filter(|(a, b)| a.abs_diff(*b) > 50)
                    .count()
                    > 75
            )
        } else {
            assert!(near(&b.frame(LEAD + 4)?) < 195)
        }
    }
    Ok(())
}
