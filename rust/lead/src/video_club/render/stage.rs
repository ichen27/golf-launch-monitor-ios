//! Historical 7-iron studio. Each request bakes the exact key before rendering,
//! so a cold-start retry cannot advance the animation. Offline replay only.
use super::*;
use crate::{
    rtx::kit::Service,
    venue::{
        media::Frame,
        omni_stage::geometry::{transform, trs, vertices},
    },
};
use glam::DMat4;
use std::{collections::BTreeSet, fmt::Write, time::Instant};
const APERTURE: f64 = 36.;
pub fn lens(view: &Value) -> Result<(DMat4, f64)> {
    let eye = vector(&view["eye"])?;
    let back = eye - vector(&view["aim"])?;
    let d = back.length();
    let span = number(&view["span"])?;
    if !d.is_finite() || d <= 1e-7 || span <= 0. {
        return Err("expected a positive camera distance and field width".into());
    }
    let z = back / d;
    let right = V::Y.cross(z);
    if right.length() <= 1e-7 {
        return Err("vertical sight line has no unique horizontal".into());
    }
    let x = right.normalize();
    let y = z.cross(x);
    Ok((
        DMat4::from_cols(
            (TO_STAGE * x).extend(0.),
            (TO_STAGE * y).extend(0.),
            (TO_STAGE * z).extend(0.),
            (TO_STAGE * eye).extend(1.),
        ),
        APERTURE * d / span,
    ))
}
pub fn project(point: V, view: &Value, size: f64) -> Result<P> {
    let (camera, focal) = lens(view)?;
    let local = M::from_mat4(camera).transpose() * (TO_STAGE * point - camera.w_axis.truncate());
    if !local.is_finite() || !size.is_finite() || size <= 0. || local.z >= -1e-8 {
        return Err("cannot project beyond the eye plane or at invalid size".into());
    }
    Ok(size * (P::splat(0.5) + focal / APERTURE * P::new(local.x, -local.y) / (-local.z)))
}
pub fn ball(shot: &Value, key: usize, flight_seconds: Option<f64>) -> Result<Option<V>> {
    ball_at(shot, key as f64, flight_seconds)
}
pub fn ball_at(shot: &Value, key: f64, flight_seconds: Option<f64>) -> Result<Option<V>> {
    let fps = number(&shot["fps"])?;
    let p = vector(&shot["ball_m"])?;
    let v = vector(&shot["velocity_mps"])?;
    let t = (key - number(&shot["impact"])?).max(0.) / fps;
    if fps <= 0. || !key.is_finite() || !t.is_finite() || !p.is_finite() || !v.is_finite() {
        return Err("invalid ball trajectory or frame rate".into());
    }
    Ok(flight_seconds
        .is_none_or(|s| t <= s)
        .then_some(p + v * t - V::Y * 4.905 * t * t))
}
pub fn selection(
    capture: &Value,
    shot: &Value,
    count: usize,
    views: Option<&[String]>,
    probe: bool,
) -> Result<(Vec<usize>, Vec<String>)> {
    let top: usize = parse(&shot["top"])?;
    let hit: usize = parse(&shot["impact"])?;
    if top == 0 || top >= hit || hit >= count.saturating_sub(1) {
        return Err("top and impact must be ordered interior keys".into());
    }
    ball(shot, hit, Some(0.12))?;
    let keys: Vec<usize> = parse(&capture["keys"])?;
    if keys.is_empty() || keys.iter().any(|&k| k >= count) || keys.windows(2).any(|w| w[0] >= w[1])
    {
        return Err("expected increasing distinct capture keys".into());
    }
    let available = capture["views"]
        .as_object()
        .ok_or("missing studio cameras")?;
    let names = views.map_or_else(
        || available.keys().cloned().collect::<Vec<_>>(),
        |v| v.to_vec(),
    );
    if names.is_empty() || names.iter().collect::<BTreeSet<_>>().len() != names.len() {
        return Err("empty or repeated camera name".into());
    }
    for name in &names {
        if !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !available.contains_key(name)
        {
            return Err("unknown or unsafe camera name".into());
        }
        lens(&available[name])?;
    }
    Ok((
        if probe {
            vec![0, top, hit, count - 1]
        } else {
            keys
        },
        names,
    ))
}
fn studio(view: &Value, shot: &Value, key: usize, player: &str) -> Result<String> {
    let (camera, focal) = lens(view)?;
    let x = camera.x_axis.truncate();
    let floor = DMat4::from_mat3(M::from_cols(x, V::Z.cross(x), V::Z));
    let mut points = vec![];
    let mut normals = vec![];
    let mut row = |y, z, a, b| {
        for x in [-18., 18.] {
            points.push(V::new(x, y, z));
            normals.push(V::new(0., a, b))
        }
    };
    row(-18., 0., 0., 1.);
    for i in 0..=48 {
        let (s, c) = (i as f64 * std::f64::consts::FRAC_PI_2 / 48.).sin_cos();
        row(4. + 3.5 * s, 3.5 * (1. - c), -s, c)
    }
    row(7.5, 9., -1., 0.);
    let faces: Vec<_> = (0..50)
        .flat_map(|i| [0, 1, 3, 2].map(|k| 2 * i + k))
        .collect();
    // Align primitive definitions with usdcat's four-space hierarchy so the
    // same geometry reader can inspect the authored and flattened layers.
    let mut out = String::from(
        r#"#usda 1.0
(
    defaultPrim = "World"
    metersPerUnit = 1
    upAxis = "Z"
    startTimeCode = 0
    endTimeCode = 0
)
def Xform "World" {
    def Scope "Looks" {
"#,
    );
    for (name, color, rough) in [
        ("Sweep", "(0.094,0.115,0.148)", 0.89),
        ("Ball", "(0.94,0.94,0.91)", 0.46),
    ] {
        writeln!(
            out,
            r#"        def Material "{name}" {{
            token outputs:surface.connect = </World/Looks/{name}/Surface.outputs:surface>
            def Shader "Surface" {{
                uniform token info:id = "UsdPreviewSurface"
                color3f inputs:diffuseColor = {color}
                float inputs:roughness = {rough}
                token outputs:surface
            }}
        }}"#
        )
        .unwrap();
    }
    out.push_str("    }\n");
    for (name, intensity, rgb, a, tilt, yaw) in [
        ("Key", 1050, "(1,0.94,0.85)", 20, 46, -44),
        ("Rim", 545, "(0.72,0.86,1)", 29, 45, 136),
    ] {
        writeln!(
            out,
            r#"    def DistantLight "{name}" {{
        float inputs:intensity = {intensity}
        color3f inputs:color = {rgb}
        float inputs:angle = {a}
        float3 xformOp:rotateXYZ = ({tilt},0,{yaw})
        uniform token[] xformOpOrder = ["xformOp:rotateXYZ"]
    }}"#
        )
        .unwrap()
    }
    let ball = match ball(shot, key, Some(0.12))? {
        Some(p) => trs((TO_STAGE * p).to_array(), None, None),
        None => "token visibility = \"invisible\"".to_string(),
    };
    writeln!(
        out,
        r#"    def DomeLight "Fill" {{
        float inputs:intensity = 355
        color3f inputs:color = (0.82,0.91,1)
    }}
    def Mesh "Sweep" (prepend apiSchemas = ["MaterialBindingAPI"]) {{
        rel material:binding = </World/Looks/Sweep>
        point3f[] points = [{}]
        normal3f[] normals = [{}] (interpolation = "vertex")
        int[] faceVertexCounts = {:?}
        int[] faceVertexIndices = {faces:?}
        uniform token subdivisionScheme = "none"
        {}
    }}
    def Sphere "Ball" (prepend apiSchemas = ["MaterialBindingAPI"]) {{
        rel material:binding = </World/Looks/Ball>
        double radius = {RADIUS}
        {ball}
    }}
    def Camera "Camera" {{
        float horizontalAperture = {APERTURE}
        float verticalAperture = {APERTURE}
        token projection = "perspective"
        float2 clippingRange = (0.05,120)
        float fStop = 0
        float focalLength = {focal}
        {}
    }}
    {player}
}}"#,
        vertices(&points),
        vertices(&normals),
        [4; 50],
        transform(floor),
        transform(camera)
    )
    .unwrap();
    Ok(out)
}
fn pixels(
    size: usize,
    first: bool,
    mut get: impl FnMut() -> Result<Frame>,
) -> Result<(Frame, f64)> {
    for _ in 0..if first { 22 } else { 1 } {
        let frame = get()?;
        if frame.size() != [size; 2] {
            continue;
        }
        let (sum, power) = frame
            .pixels
            .as_flattened()
            .iter()
            .map(|&x| x as f64)
            .fold((0., 0.), |(s, q), x| (s + x, q + x * x));
        let n = (frame.pixels.len() * 3) as f64;
        if power / n - (sum / n).powi(2) >= 4. {
            return Ok((frame, sum / n));
        }
    }
    Err("invalid or blank color buffer".into())
}
pub struct Studio {
    pub size: usize,
    pub spp: usize,
    pub views: Option<Vec<String>>,
    pub probe: bool,
}
impl Studio {
    /// A supplied loopback service renders the baked poses. Without one, save
    /// the layers and requests for review. A prepared manifest is never a capture.
    pub fn render(&self, folder: &Path, out: &Path, kit_port: Option<u16>) -> Result<Value> {
        let start = Instant::now();
        let shot = read(&folder.join("shot.json"))?;
        let capture = read(&folder.join("capture.json"))?;
        let player = player::Player::open(folder, "Iron")?;
        let (keys, names) = selection(
            &capture,
            &shot,
            player.club.track.len(),
            self.views.as_deref(),
            self.probe,
        )?;
        let job = batch::Job::parse(&[
            "--prepare".into(),
            "--size".into(),
            self.size.to_string(),
            "--spp".into(),
            self.spp.to_string(),
        ])?;
        if number(&shot["fps"])? != player.club.fps {
            return Err("swing clock mismatch".into());
        }
        if out.exists() && fs::read_dir(out).map_err(error)?.next().is_some() {
            return Err("use a fresh studio output directory".into());
        }
        fs::create_dir_all(out).map_err(error)?;
        let out = out.canonicalize().map_err(error)?;
        let kit = kit_port.map(Service::connect).transpose()?;
        let mut rows = vec![];
        let mut views = json!({});
        for name in &names {
            let view = &capture["views"][name];
            views[name] = view.clone();
            let target = out.join(name);
            fs::create_dir(&target).map_err(error)?;
            for (index, &key) in keys.iter().enumerate() {
                let dir = target.join(format!("{key:04}"));
                fs::create_dir(&dir).map_err(error)?;
                let source = player.layer("Iron", &dir, key as f64, V::ZERO)?;
                let path = dir.join("scene.usda");
                let request = job.request(&dir)?;
                let image = dir.join("capture.0000.png");
                if let Some(service) = kit.as_ref().filter(|_| rows.is_empty()) {
                    // Hidden warm-up is a separate request at the very same key.
                    let hidden = source.replacen(
                        "def Xform \"PlayerIron\" {",
                        "def Xform \"PlayerIron\" {\n token visibility = \"invisible\"",
                        1,
                    );
                    export::save(&path, &studio(view, &shot, key, &hidden)?)?;
                    service.run(&request)?;
                    if image.exists() {
                        fs::remove_file(&image).map_err(error)?
                    }
                }
                export::save(&path, &studio(view, &shot, key, &source)?)?;
                let mut row = json!({"view":name,"key":key,"frame":key});
                if let Some(service) = &kit {
                    let (frame, mean) = pixels(self.size, index == 0, || {
                        service.run(&request)?;
                        let rgb = Frame::read(&image)?;
                        fs::remove_file(&image).map_err(error)?;
                        Ok(rgb)
                    })?;
                    pair::png(&target.join(format!("{key:04}.png")), &frame)?;
                    row["mean"] = json!(mean);
                    fs::remove_dir_all(&dir).map_err(error)?;
                } else {
                    usdcat(
                        &path,
                        Some("/World/Camera,/World/Ball,/World/PlayerIron/Golfer"),
                    )?;
                    save_json(&dir.join("request.json"), &request)?;
                }
                rows.push(row)
            }
        }
        let report = json!({"renderer":"PathTracing","spp":self.spp,"width":self.size,"height":self.size,"fps":player.club.fps,"views":views,"captures":rows,"seconds":start.elapsed().as_secs_f64()});
        save_json(
            &out.join(if kit.is_some() {
                "complete.json"
            } else {
                "prepared.json"
            }),
            &report,
        )?;
        Ok(report)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Value, Value) {
        let capture = json!({"keys":[0,8,14,79,108],"views":{"front":{"eye":[0,1,6],"aim":[0,1,0],"span":4},"line":{"eye":[-6,1,0],"aim":[0,1,0],"span":4},"angle":{"eye":[-5,3.4,7],"aim":[0.04,1.3,0.28],"span":4.1}}});
        let shot = json!({"ball_m":[0.1,RADIUS,0.82],"velocity_mps":[48.,14.,-0.6],"top":62,"impact":79,"fps":240});
        (capture, shot)
    }
    #[test]
    fn projection_scale_no_roll_and_eye_plane() -> Result<()> {
        let (c, _) = sample();
        for (name, right) in [("front", V::X), ("line", V::Z)] {
            let view = &c["views"][name];
            for (p, q) in [
                (V::Y, P::splat(400.)),
                (V::Y + 2. * right, P::new(800., 400.)),
                (3. * V::Y, P::new(400., 0.)),
                (
                    (vector(&view["eye"])? + V::Y) * 0.5 + right,
                    P::new(800., 400.),
                ),
            ] {
                assert!(project(p, view, 800.)?.abs_diff_eq(q, 1e-10))
            }
        }
        let view = &c["views"]["angle"];
        let (m, f) = lens(view)?;
        let r = M::from_mat4(m);
        assert!(m.x_axis.z.abs() < 1e-12 && (r.determinant() - 1.).abs() < 1e-12 && f > 0.);
        assert!((r.transpose() * r).abs_diff_eq(M::IDENTITY, 1e-12));
        assert!(project(vector(&view["aim"])?, view, 600.)?.abs_diff_eq(P::splat(300.), 1e-10));
        let front = &c["views"]["front"];
        for (k, val) in [
            ("span", json!(0)),
            ("eye", front["aim"].clone()),
            ("eye", json!([0, 6, 0])),
            ("aim", json!([1, 2])),
            ("span", Value::Null),
        ] {
            let mut bad = front.clone();
            bad[k] = val;
            assert!(lens(&bad).is_err())
        }
        for v in [vector(&front["eye"])?, V::Z * 7., V::NAN] {
            assert!(project(v, front, 800.).is_err())
        }
        assert!(project(V::ZERO, front, 0.).is_err());
        Ok(())
    }
    #[test]
    fn clip_clock_lie_and_flight() -> Result<()> {
        let (c, s) = sample();
        let names = ["line".to_string(), "front".to_string()];
        let (keys, order) = selection(&c, &s, 111, Some(&names), false)?;
        assert_eq!(order, names);
        assert_eq!(json!(keys), c["keys"]);
        assert_eq!(
            selection(&c, &s, 111, Some(&names[..1]), true)?.0,
            [0, 62, 79, 110]
        );
        for bad in [
            json!([]),
            json!([0, 0]),
            json!([10, 7]),
            json!([1.0, 3]),
            json!([-1]),
            json!([111]),
        ] {
            let mut v = c.clone();
            v["keys"] = bad;
            assert!(selection(&v, &s, 111, None, false).is_err());
        }
        for bad in [
            vec![],
            vec!["front".into(), "front".into()],
            vec!["unknown".into()],
        ] {
            assert!(selection(&c, &s, 111, Some(&bad), false).is_err())
        }
        let mut bad = c.clone();
        bad["views"]["../foo"] = c["views"]["front"].clone();
        assert!(selection(&bad, &s, 111, None, false).is_err());
        let mut bad = s.clone();
        bad["top"] = json!(79);
        assert!(selection(&c, &bad, 111, None, false).is_err());
        assert!((RADIUS * 2000. - 42.67).abs() < 1e-12);
        for k in [0, 78, 79] {
            assert_eq!(ball(&s, k, Some(0.12))?, Some(vector(&s["ball_m"])?))
        }
        assert!(ball(&s, 103, Some(0.12))?
            .unwrap()
            .abs_diff_eq(V::new(4.9, RADIUS + 1.4 - 0.04905, 0.76), 1e-12));
        assert!(ball(&s, 109, Some(0.12))?.is_none());
        assert!(ball(&s, 109, None)?.is_some());
        for (k, v) in [("fps", json!(0)), ("velocity_mps", json!([1, null, 3]))] {
            bad[k] = v;
            assert!(ball(&bad, 79, None).is_err());
            bad = s.clone()
        }
        Ok(())
    }
    #[test]
    fn cold_retries_and_nonblank_frames() -> Result<()> {
        let mut attempts = 0;
        let (frame, _) = pixels(4, true, || {
            let mut f = Frame::blank([4, 4], [0; 3]);
            attempts += 1;
            if attempts == 2 {
                f.pixels[1] = [255, 18, 8]
            }
            Ok(f)
        })?;
        assert_eq!(attempts, 2);
        assert_eq!(frame.pixels[1], [255, 18, 8]);
        assert!(pixels(4, false, || {
            attempts += 1;
            Ok(Frame::blank([4, 4], [0; 3]))
        })
        .is_err());
        assert_eq!(attempts, 3);
        Ok(())
    }
    #[test]
    fn camera_on_level_sweep_with_ball_reset() -> Result<()> {
        use crate::local::geometry::{numbers, vector as values};
        let (c, shot) = sample();
        for mode in ["front", "line", "angle"] {
            let view = &c["views"][mode];
            let source = studio(view, &shot, 79, "")?;
            let check = |layer: &str| -> Result<()> {
                let nodes = prims(layer)?;
                let node = |name: &str| {
                    nodes
                        .iter()
                        .find(|n| n.path == format!("/World/{name}"))
                        .ok_or_else(|| format!("missing /World/{name} in {mode} studio"))
                };
                let src = node("Camera")?;
                let m = DMat4::from_cols_array(&values(src.get("xformOp:transform")?)?);
                let f = src.get("focalLength")?.parse::<f64>().map_err(error)?;
                for [x, y, z] in [
                    [0., 0., 0.],
                    [0.1, 1.5, -0.2],
                    [0.6, 0.5, 1.05],
                    [-1.26, 1.69, 0.24],
                ] {
                    let q = m.inverse().transform_point3(V::new(x, -z, y));
                    let expected = P::splat(400.) + P::new(q.x, -q.y) * 800. * f / (-36. * q.z);
                    assert!(project(V::new(x, y, z), view, 800.)?.abs_diff_eq(expected, 2e-5))
                }
                let ground = node("Sweep")?;
                let m = DMat4::from_cols_array(&values(ground.get("xformOp:transform")?)?);
                for &p in numbers::<f64>(ground.get("points")?)?
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .take(4)
                {
                    assert!(m.transform_point3(V::from_array(p)).z.abs() < 1e-9)
                }
                assert_eq!(
                    values::<3>(node("Ball")?.get("xformOp:translate")?)?,
                    [0.1, -0.82, RADIUS]
                );
                Ok(())
            };
            check(&source)?;
            #[cfg(target_os = "macos")]
            {
                let dir = tempfile::tempdir().map_err(error)?;
                let path = dir.path().join("studio.usda");
                export::save(&path, &source)?;
                check(&crate::local::geometry::flatten(&path)?)?;
            }
            assert!(studio(view, &shot, 110, "")?.contains("visibility = \"invisible\""));
        }
        Ok(())
    }
    #[test]
    #[ignore = "private swing-axis study and native OpenUSD"]
    fn archived_studio() -> Result<()> {
        let folder = rig::pose::archive()?
            .0
            .with_file_name("swing-axis-20261218")
            .join("Study");
        let tmp = tempfile::tempdir().map_err(error)?;
        let result = Studio {
            size: 800,
            spp: 20,
            views: Some(vec!["front".into()]),
            probe: true,
        }
        .render(&folder, tmp.path(), None)?;
        let s = read(&folder.join("shot.json"))?;
        let keys: Vec<_> = list(&result["captures"])?
            .iter()
            .map(|r| index(&r["key"]))
            .collect::<Result<_>>()?;
        assert_eq!(keys, [0, index(&s["top"])?, index(&s["impact"])?, 592]);
        assert!(
            tmp.path().join("prepared.json").exists() && !tmp.path().join("complete.json").exists()
        );
        Ok(())
    }
}
