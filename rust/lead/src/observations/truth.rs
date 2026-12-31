//! Offline supervision for generated Main clips only. No stage, delivery,
//! calibration truth or frame targets are inputs to the image observer.
use crate::{
    camera::{number, xyz, Camera, SIGN},
    camera_main::{self, HEIGHT, WIDTH},
    source::Delivery,
    video_club::assets,
};
use glam::{DMat3, DVec3};
use serde_json::{json, Value};
mod first;
pub use first::fixtures;
mod stage;
#[cfg(test)]
mod tests;
pub(super) use first::sweep;
pub(super) use stage::Stage;

struct Head {
    axes: DMat3,
    center: DVec3,
    strike: DVec3,
    rim: Vec<DVec3>,
    points: Vec<(&'static str, DVec3)>,
    hosel: DVec3,
    butt: DVec3,
}

impl Head {
    fn new(id: &str, d: Delivery) -> Result<Self, String> {
        Self::with_offset(id, d.toe_mm, d.high_mm)
    }
    fn with_offset(id: &str, toe_mm: f64, high_mm: f64) -> Result<Self, String> {
        // These are the same right-handed visual proxies as motion::Face.
        let club = match id {
            "stealth_plus" | "tsi3" => "Driver",
            "pro241" => "7i",
            _ => return Err("unsupported visual head".into()),
        };
        let spec = assets::spec(club)?;
        let (center, rows) = assets::face(club, false)?;
        let axes = rows.transpose();
        let strike = center + axes * DVec3::new(0., -toe_mm, high_mm) * 0.001;
        let base = 0.1 - spec.shaft_span_m;
        let rim: Vec<_> = if club == "Driver" {
            // Scaled driver front ring from motion::Face::envelope.
            (0..48)
                .map(|i| {
                    let (v, u) = (std::f64::consts::TAU * i as f64 / 48.).sin_cos();
                    center + axes * DVec3::new(0., u, v * 30. / 62.) * 0.0481073
                })
                .collect()
        } else {
            // First ring of the Blade, undo forged_sole's toe-positive convention.
            assets::forged_sole(club, spec)
                .into_iter()
                .take(40)
                .map(|p| center + axes * (p * SIGN))
                .collect()
        };
        if rim.len() < 40 {
            return Err("incomplete front rim".into());
        }
        let q = rim.len() / 4;
        let hosel = DVec3::Z * (base - 0.003);
        let butt = DVec3::Z * 0.1;
        let points = vec![
            ("reference", center),
            ("strike_material_point", strike),
            ("heel", rim[0]),
            ("top_edge", rim[q]),
            ("toe", rim[2 * q]),
            ("leading_edge", rim[3 * q]),
            ("hosel", hosel),
            ("shaft_base", DVec3::Z * (base + 0.035)),
            ("shaft_top", DVec3::Z * (-0.141)),
            ("grip_end", DVec3::Z * (-0.15)),
            ("grip", DVec3::ZERO),
            ("butt", butt),
        ];
        Ok(Self {
            axes,
            center,
            strike,
            rim,
            points,
            hosel,
            butt,
        })
    }
}

/// Calibrated shape only. Neither the strike point nor the reference is a detection.
pub(super) const NAMES: [&str; 6] = [
    "heel",
    "top_edge",
    "toe",
    "leading_edge",
    "hosel",
    "shaft_base",
];
pub(super) fn shape(id: &str) -> Result<[DVec3; 6], String> {
    let h = Head::with_offset(id, 0., 0.)?;
    let mut out = [DVec3::ZERO; 6];
    for (p, name) in out.iter_mut().zip(NAMES) {
        *p = h
            .points
            .iter()
            .find(|v| v.0 == name)
            .ok_or("missing shape point")?
            .1;
    }
    Ok(out)
}

fn px(cam: &Camera, p: DVec3) -> Option<[f64; 2]> {
    let [x, y, d] = cam.project(p.to_array());
    (d > 0.).then_some([x, y])
}
fn point(cam: &Camera, p: DVec3) -> Value {
    let xy = px(cam, p);
    let inside = xy.is_some_and(|[x, y]| {
        (-0.5..WIDTH as f64 - 0.5).contains(&x) && (-0.5..HEIGHT as f64 - 0.5).contains(&y)
    });
    json!({"world_m":p.to_array(),"px":xy,"in_frame":inside,"visible":null})
}
fn angle(a: Option<[f64; 2]>, b: Option<[f64; 2]>) -> Option<f64> {
    let [x, y] = a?;
    let [u, v] = b?;
    ((v - y).hypot(u - x) > 1e-8).then(|| (v - y).atan2(u - x).to_degrees())
}
fn direction(v: DVec3) -> [f64; 2] {
    [
        v.z.atan2(v.x.hypot(v.y)).to_degrees(),
        v.y.atan2(v.x).to_degrees(),
    ]
}
fn clock(f: &Value, tick: i32) -> Result<(), String> {
    let t = tick as f64 / 240.;
    if f["tick"] != tick
        || f["hit"] != true
        || number(&f["readout_s"])? != 0.
        || number(&f["exposure_s"])? != 0.
    {
        return Err("expected instantaneous hit clip".into());
    }
    for k in ["time_s", "club_row_s", "ball_row_s"] {
        if (number(&f[k])? - t).abs() > 1e-10 {
            return Err(format!("off-clock {k} at tick {tick}"));
        }
    }
    Ok(())
}
fn check(cam: &Camera, f: &Value, name: &str, p: DVec3, n: usize) -> Result<(), String> {
    let a = &f[format!("{name}_px")];
    if !xyz(&f[format!("{name}_m")])?.abs_diff_eq(p, 1e-7)
        || a.as_array().map(Vec::len) != Some(n)
        || cam
            .project(p.to_array())
            .iter()
            .take(n)
            .enumerate()
            .any(|(i, q)| !a[i].as_f64().is_some_and(|v| (v - q).abs() < 1e-5))
    {
        return Err(format!(
            "stage and instant {name} disagree at tick {}",
            f["tick"]
        ));
    }
    Ok(())
}

/// The supplied layer must be the checked generated override for this clip.
pub fn labels(scene: &Value, instant: &Value, stage: &str) -> Result<Value, String> {
    let club = &scene["club"];
    if scene["schema"] != "dimple-lead-main-delivery-v1"
        || scene["review_only"] != true
        || club["synthetic_only"] != true
        || club["delivered_key"] != 324
        || !scene["diagnostic"].is_boolean()
    {
        return Err("expected synthetic Main delivery".into());
    }
    let origin = xyz(&club["tool_origin_usd_m"])?;
    if !stage.contains(&camera_main::usd(&scene["camera"], origin)?) {
        return Err("stage camera mismatch".into());
    }
    let cam = Camera::new(&scene["camera"])?;
    let layer = Stage::parse(stage, origin)?;
    let delivery: Delivery =
        serde_json::from_value(club["delivery"].clone()).map_err(|e| e.to_string())?;
    let head = Head::new(scene["head"].as_str().ok_or("missing head")?, delivery)?;
    if !head
        .center
        .abs_diff_eq(xyz(&club["landmark_local_m"])?, 1e-8)
        || !head
            .strike
            .abs_diff_eq(xyz(&scene["audit"]["strike_local_m"])?, 1e-8)
    {
        return Err("visual proxy or strike does not match scene".into());
    }
    let input = instant["frames"]
        .as_array()
        .filter(|f| f.len() == 37)
        .ok_or("expected 37 instantaneous frames")?;
    let mut frames = Vec::with_capacity(37);
    for (i, f) in input.iter().enumerate() {
        let tick = i as i32 - 12;
        clock(f, tick)?;
        if f["first_contact_s"] != scene["frames"][i]["first_contact_s"]
            || f["tick"] != scene["frames"][i]["tick"]
        {
            return Err("scene and instant timelines differ".into());
        }
        let pose = layer.club(tick, 0)?;
        let world = |p| (pose.transform_point3(p) - origin) * SIGN;
        let axis = |v| pose.transform_vector3(v) * SIGN;
        let ball = layer.ball(tick)?;
        check(&cam, f, "ball", ball, 3)?;
        check(&cam, f, "club", world(head.center), 2)?;
        let mut landmarks = json!({});
        for &(name, p) in &head.points {
            landmarks[name] = point(&cam, world(p))
        }
        let rim: Vec<_> = head.rim.iter().map(|&p| px(&cam, world(p))).collect();
        let shaft = angle(px(&cam, world(head.hosel)), px(&cam, world(head.butt)));
        let before = layer.club(tick, -1)?;
        let after = layer.club(tick, 1)?;
        let velocity = |p| (after.transform_point3(p) - before.transform_point3(p)) * SIGN * 480.;
        let v = velocity(head.strike);
        let normal = axis(head.axes.x_axis);
        let [loft, face] = direction(normal);
        let [attack, path] = direction(v);
        frames.push(json!({
            "frame_index":i,"tick":tick,"time_s":f["time_s"],"ball_px":f["ball_px"],"club_px":f["club_px"],
            "ball":point(&cam,ball),"landmarks":landmarks,"face_perimeter_px":rim,
            "shaft_angle_deg":shaft,"shaft_unit":axis(DVec3::Z).to_array(),
            "face_normal":normal.to_array(),"toe_unit":axis(-head.axes.y_axis).to_array(),
            "high_unit":axis(head.axes.z_axis).to_array(),"face_deg":face,"loft_deg":loft,
            "reference_velocity_mps":velocity(head.center).to_array(),"strike_velocity_mps":v.to_array(),
            "attack_deg":attack,"path_deg":path
        }));
    }
    let normal = layer.club(0, 0)?.transform_vector3(head.axes.x_axis) * SIGN;
    let contact = (layer.club(0, 0)?.transform_point3(head.strike) - origin) * SIGN;
    let v = (layer.club(1, 0)?.transform_point3(head.strike)
        - layer.club(-1, 0)?.transform_point3(head.strike))
        * SIGN
        * 120.;
    let [loft, face] = direction(normal);
    let [attack, path] = direction(v);
    let recovered = [v.length() / 0.44704, attack, path, face, loft];
    if !contact.abs_diff_eq(xyz(&club["contact_m"])?, 1e-7)
        || !contact.abs_diff_eq(layer.ball(0)? - normal * 0.021335, 1e-7)
        || recovered
            .iter()
            .zip(delivery.values())
            .any(|(x, y)| (x - y).abs() > 1e-3)
    {
        return Err("stage contact or delivery mismatch".into());
    }
    let [speed, launch, dir, rpm, spin_axis]: [f64; 5] =
        serde_json::from_value(club["separation_mph_deg_deg_rpm_deg"].clone())
            .map_err(|e| e.to_string())?;
    Ok(json!({
        "schema":"dimple-lead-main-synthetic-observations-v1","synthetic_only":true,
        "review_only":true,"diagnostic":scene["diagnostic"],"split":scene["split"],"clip_id":scene["clip_id"],
        "head":scene["head"],"frames":frames,
        "mesh_contact":first::audit(scene["head"].as_str().ok_or("missing head")?,&layer,&cam,head.strike)?,
        "impact":{"frame_index":12,"time_s":0.0,"contact":point(&cam,contact),"delivery":delivery,
            "strike_velocity_mps":v.to_array(),"visual_face_inside":scene["audit"]["visual_face_inside"],
            "simulated_separation":{"speed_mph":speed,"launch_deg":launch,"direction_deg":dir,"spin_rpm":rpm,"spin_axis_deg":spin_axis}},
        "contract":{
            "coordinates":"Forward, target-right, up in metres. Pixel x right, y down at native Main exposure centers. Ball px includes projected diameter.",
            "visibility":"In-frame is a bounds check only. Occlusion and pixel evidence unknown. Never use as a positive visibility mask.",
            "geometry":"Rigid visual proxy. Toe, heel, top and leading edge are front rim samples, not silhouette extrema. Grip and shaft points are axis centers. Strike is a material point, not a visible mark.",
            "shaft_angle_deg":"Image-plane hosel to butt, measured from +x toward +y.",
            "motion":"Strike-point path and attack use centered +/-1/960 s samples. Impact delivery is verified at +/-1/240 s per generator convention.",
            "observability":"2D tracks and apparent angles require image evidence. Metric velocity, face pose, strike and launch require calibration and depth constraints. Separation spin is simulation-only.",
            "unmodeled":["shaft_flex","ball_compression","contact_duration","visible_spin_texture"]
        }
    }))
}
