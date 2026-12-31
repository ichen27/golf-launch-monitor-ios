//! Fit camera orientation and distance from manually reviewed mat edges,
//! body landmarks and ball marks. These are descriptive, in-sample fits.
use super::*;
use crate::impact::trust::Bounded;
use std::io::Write;

#[derive(Clone, Copy)]
pub struct Camera {
    pub size: [usize; 2],
    pub eye: V,
    /// Columns are world directions for camera right, up and forward.
    pub axes: M,
    pub focal: f64,
}
fn center([w, h]: [usize; 2]) -> P {
    (P::new(w as f64, h as f64) - P::ONE) * 0.5
}
pub fn ray(uv: P, size: [usize; 2], f: f64) -> Result<V> {
    if !uv.is_finite() || !f.is_finite() || f <= 0. || size.contains(&0) {
        return Err("expected finite pixels and positive focal length".into());
    }
    Ok(((uv - center(size)) * P::new(1., -1.) / f).extend(1.))
}
pub fn diameter(size: [usize; 2], uv: P, f: f64, depth: f64) -> Result<f64> {
    if !depth.is_finite() || depth <= 0. {
        return Err("invalid sphere depth".into());
    }
    Ok(2. * RADIUS * f / depth * ray(uv, size, f)?.length().sqrt())
}
impl Camera {
    pub fn read(c: &Value) -> Result<Self> {
        let lens = Self {
            size: [parse(&c["width"])?, parse(&c["height"])?],
            eye: vector(&c["eye"])?,
            axes: M::from_cols_array_2d(&parse(&c["matrix"])?),
            focal: number(&c["focal"])?,
        };
        if !lens.eye.is_finite()
            || !lens.axes.is_finite()
            || lens.focal <= 0.
            || lens.size.contains(&0)
            || (lens.axes.determinant() - 1.).abs() > 1e-5
            || !(lens.axes.transpose() * lens.axes).abs_diff_eq(M::IDENTITY, 1e-5)
        {
            return Err("invalid calibrated camera".into());
        }
        Ok(lens)
    }
    pub fn from_ball(size: [usize; 2], ball: P, [a, b, c, focal, depth]: [f64; 5]) -> Result<Self> {
        let axes = basis([a, b, c]);
        if !axes.is_finite() || !depth.is_finite() || depth <= 0. {
            return Err("invalid camera orientation or depth".into());
        }
        let eye = V::Z * RADIUS - depth * (axes * ray(ball, size, focal)?);
        Ok(Self {
            size,
            eye,
            axes,
            focal,
        })
    }
    pub fn json(self) -> Value {
        json!({"width":self.size[0],"height":self.size[1],"eye":self.eye.to_array(),"matrix":self.axes.to_cols_array_2d(),"focal":self.focal})
    }
    pub fn project(self, p: V) -> Result<P> {
        let q = self.axes.transpose() * (p - self.eye);
        if !q.is_finite() || q.z <= 0. {
            return Err("expected finite points in front of the camera".into());
        }
        Ok(center(self.size) + self.focal * q.truncate() * P::new(1., -1.) / q.z)
    }
    pub fn ground(self, uv: P) -> Result<V> {
        let r = self.axes * ray(uv, self.size, self.focal)?;
        if r.z >= 0. || self.eye.z <= 0. {
            return Err("ray does not hit ground in front of camera".into());
        }
        Ok(self.eye - r * (self.eye.z / r.z))
    }
}
pub fn fit(input: &Value) -> Result<Camera> {
    let size: [usize; 2] = parse(&input["size"])?;
    let ball = point(&input["ball"])?;
    let dia = number(&input["diameter"])?;
    let f0 = input
        .get("focal_prior")
        .map(number)
        .transpose()?
        .unwrap_or(720.);
    if !matches!(size, [540 | 720, 960])
        || !ball.is_finite()
        || ball.min_element() < 0.
        || ball.x >= size[0] as f64
        || ball.y >= 960.
        || dia <= 0.
        || dia >= 64.
        || !(500.0..=1080.).contains(&f0)
    {
        return Err("expected portrait raster and valid ball and lens".into());
    }
    let mut marks = vec![];
    for mark in list(&input["marks"])? {
        let [xyz, uv, sigma] = list(mark)? else {
            return Err("invalid pose landmark".into());
        };
        let s = if sigma.is_number() {
            P::splat(number(sigma)?)
        } else {
            point(sigma)?
        };
        if s.min_element() <= 0. || !s.is_finite() {
            return Err("invalid pose landmark scale".into());
        }
        marks.push((vector(xyz)?, point(uv)?, s));
    }
    let mut edges = vec![];
    for edge in list(&input["edges"])? {
        let [axis, a, b, sigma] = list(edge)? else {
            return Err("invalid mat edge".into());
        };
        let (axis, a, b, sigma) = (index(axis)?, point(a)?, point(b)?, number(sigma)?);
        if axis > 1 || a == b || sigma <= 0. {
            return Err("invalid mat edge".into());
        }
        edges.push((axis, a, b, sigma));
    }
    if marks.is_empty() || edges.is_empty() {
        return Err("require both body and mat landmarks".into());
    }
    let candidate = |p| Camera::from_ball(size, ball, p);
    let residual = |p: [f64; 5]| -> Result<Vec<f64>> {
        let lens = candidate(p)?;
        let [yaw, pitch, roll, f, z] = p;
        let mut r = vec![(f - f0) / 115., yaw / 0.40, pitch / 0.32, roll / 0.065];
        for &(xyz, uv, sigma) in &marks {
            r.extend(((lens.project(xyz)? - uv) / sigma).to_array())
        }
        r.push((diameter(size, ball, f, z)? - dia) / 0.45);
        for &(axis, a, b, sigma) in &edges {
            let v = lens.axes.row(axis);
            let dir = f * v.truncate() * P::new(1., -1.) + (center(size) - a) * v.z;
            let normal = P::new(-dir.y, dir.x)
                .try_normalize()
                .ok_or("degenerate vanishing direction")?;
            r.push(normal.dot(b - a) / sigma);
        }
        Ok(r)
    };
    let start = [0., 0.09, 0., f0, (f0 * 2. * RADIUS / dia).clamp(1.66, 5.4)];
    let fit = Bounded {
        low: [-0.65, -0.24, -0.22, 500., 1.66],
        high: [0.65, 0.4, 0.22, 1080., 5.4],
        units: [1.; 5],
        delta: None,
        ftol: 1e-8,
    };
    let camera = candidate(fit.fit_linear(start, 500, residual)?)?;
    if camera.eye.z <= 0. {
        return Err("no above-ground camera fit".into());
    }
    Ok(camera)
}
pub fn run(args: &[String]) -> Result<()> {
    let [src, dest] = args else {
        return Err("matched-camera LANDMARKS.json CAMERAS.json".into());
    };
    let data = read(Path::new(src))?;
    let mut out = json!({});
    for (name, row) in data
        .as_object()
        .filter(|s| !s.is_empty())
        .ok_or("expected nonempty study map")?
    {
        out[name] = fit(row)?.json();
    }
    let mut f = fs::File::create_new(dest).map_err(error)?;
    writeln!(f, "{out:#}").map_err(error)
}

#[test]
fn fit_landmarks_edges_horizon_and_scale() -> Result<()> {
    let size = [540, 960];
    let ball = P::new(395., 775.);
    let c = Camera::from_ball(size, ball, [0.05, 0.06, -0.01, 720., 2.85])?;
    let mut marks = vec![];
    for p in [
        [0., -0.6, 1.6],
        [0., -0.28, 0.84],
        [0.2, -0.8, 0.06],
        [-0.24, -0.8, 0.06],
    ] {
        marks.push(json!([p, c.project(V::from_array(p))?.to_array(), 1.]))
    }
    let mut edges = vec![];
    for (axis, a, b) in [
        (0, [-0.6, 0., 0.], [0.65, 0., 0.]),
        (0, [-0.6, -0.85, 0.], [0.65, -0.85, 0.]),
        (1, [0.65, -0.85, 0.], [0.65, 0., 0.]),
    ] {
        edges.push(json!([
            axis,
            c.project(V::from_array(a))?.to_array(),
            c.project(V::from_array(b))?.to_array(),
            1.
        ]));
    }
    let dia = diameter(size, ball, 720., 2.85)?;
    let input =
        json!({"size":size,"ball":ball.to_array(),"diameter":dia,"marks":marks,"edges":edges});
    let fitted = fit(&input)?;
    assert!(fitted.eye.abs_diff_eq(c.eye, 0.01) && (fitted.focal - c.focal).abs() < 2.);
    for v in marks {
        assert!(fitted
            .project(vector(&v[0])?)?
            .abs_diff_eq(point(&v[1])?, 0.35))
    }
    assert!(
        fitted.project(V::Z * RADIUS)?.abs_diff_eq(ball, 1e-10)
            && (fitted.axes.determinant() - 1.).abs() < 1e-10
    );
    let d = diameter(size, center(size), 720., 2.85)?;
    assert!((d - 2. * RADIUS * 720. / 2.85).abs() < 1e-10 && dia > d);
    assert_eq!(ray(ball, size, 720.)?.z, 1.);
    assert!(c.ground(P::new(72., 18.)).is_err() && c.project(-V::X * 9.).is_err());
    for (key, val) in [
        ("ball", json!([-1, 100])),
        ("size", json!([960, 540])),
        ("diameter", Value::Null),
        ("marks", json!([])),
        ("edges", json!([])),
        ("focal_prior", json!(0)),
        ("marks", json!([[[0, 0, 0], [70, 80], [2, 0]]])),
        ("edges", json!([[2, [0, 3], [2, 7], 1]])),
        ("edges", json!([[0, [2, 7], [2, 7], 1]])),
    ] {
        let mut bad = input.clone();
        bad[key] = val;
        assert!(fit(&bad).is_err())
    }
    for width in [540, 720] {
        let cam = Camera::from_ball([width, 960], ball, [-0.13, 0.03, 0.044, 650., 2.7])?;
        let m = camera_transform(&cam.json())?;
        assert!((m.determinant() - 1.).abs() < 1e-10);
        for p in [V::new(-0.15, 0.25, 0.), V::new(0.32, 0.1, 0.), V::ZERO] {
            let uv = cam.project(p)?;
            assert!(cam.ground(uv)?.abs_diff_eq(p, 1e-12));
            let q = m.inverse().transform_point3(p * V::new(1., -1., 1.));
            assert!(uv.abs_diff_eq(
                q.truncate() * P::new(650., -650.) / (-q.z) + center(cam.size),
                1e-10
            ))
        }
    }
    Ok(())
}
#[test]
#[ignore = "private portrait landmarks and fitted camera reports"]
fn archived_landmarks() -> Result<()> {
    let dir = rig::pose::archive()?
        .0
        .with_file_name("range-matched-20261218");
    for path in ["", "Private/Camera"] {
        let src = if path.is_empty() {
            dir.join("Private")
        } else {
            dir.join(path)
        };
        let marks = read(&src.join("landmarks.json"))?;
        let cameras = read(&dir.join(path).join("cameras.json"))?;
        let inputs = marks.as_object().ok_or("missing camera landmarks")?;
        assert_eq!(inputs.len(), STYLES.len());
        assert_eq!(cameras.as_object().unwrap().len(), STYLES.len());
        for (style, input) in inputs {
            let fitted = fit(input)?;
            let saved = Camera::read(&cameras[style])?;
            let p = fitted.eye.distance(saved.eye);
            let f = (fitted.focal - saved.focal).abs();
            eprintln!("{path} {style}: position {p} m focal {f} px");
            assert!(p < 2e-5 && f < 0.005 && fitted.axes.abs_diff_eq(saved.axes, 1e-5))
        }
    }
    Ok(())
}
