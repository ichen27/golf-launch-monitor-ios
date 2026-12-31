//! Measure the moving club mesh in the same face frame as the simulator.
//! The world axes are forward, left and up. User-facing azimuth is right.
use super::*;
use crate::{
    local::geometry::{numbers, prims},
    motion::Pose,
    pilot::tool,
};
use glam::DMat3 as M;

pub(super) const MASSES: [f64; 13] = [
    0.203, 0.216, 0.222, 0.245, 0.252, 0.259, 0.266, 0.273, 0.280, 0.291, 0.291, 0.291, 0.291,
];

fn world(p: V) -> V {
    V::new(p.x, -p.z, p.y)
}

pub(super) fn points(path: &Path, club: &str) -> Result<Vec<V>> {
    let key = if ["Driver", "3W", "5W"].contains(&club) {
        "Face"
    } else {
        "Blade"
    };
    let name = format!("/Equipment/Head/{key}");
    let src = tool::usdcat(path, Some(&name))?;
    let nodes = prims(&src)?;
    let part = nodes
        .iter()
        .find(|n| n.path == name)
        .ok_or("missing striking surface")?;
    let p = numbers::<f32>(part.get("points")?)?;
    if p.len() < 9 || !p.len().is_multiple_of(3) {
        return Err("missing head vertices".into());
    }
    Ok(p.as_chunks::<3>()
        .0
        .iter()
        .map(|v| V::from_array(v.map(f64::from)))
        .collect())
}

/// Inverse iteration in the covariance matrix recovers the plane normal.
/// The shift keeps the exactly planar case invertible without changing the
/// eigenvectors. The right-handed socket basis fixes the sign.
fn normal(ring: &[V], origin: V, desired: V) -> Result<V> {
    let mut gram = M::ZERO;
    for &p in ring {
        let d = p - origin;
        gram += M::from_cols(d * d.x, d * d.y, d * d.z);
    }
    let g = gram + M::IDENTITY * 1e-12;
    let inverse = g.inverse();
    let mut n = desired;
    for _ in 0..3 {
        n = (inverse * n).normalize();
    }
    if !n.is_finite()
        || n.dot(desired) < 0.99
        || g.determinant() <= 1e-12 * 1e-12 * (g.x_axis.x + g.y_axis.y + g.z_axis.z)
    {
        return Err("degenerate club face".into());
    }
    Ok(n)
}

pub(super) fn measure(club: &str, blade: &[V], grips: [Pose; 3], ball: V) -> Result<Value> {
    let rotation = glam::DQuat::from_rotation_x(std::f64::consts::FRAC_PI_2);
    let grips = grips.map(|pose| Pose {
        p: world(pose.p),
        q: rotation * pose.q,
    });
    let mut result = measure_world(club, blade, grips, world(ball), RADIUS, FPS)?;
    result["impact_tick"] = json!(IMPACT);
    result["fps"] = json!(240);
    Ok(result)
}

fn measure_world(
    club: &str,
    blade: &[V],
    grips: [Pose; 3],
    ball: V,
    radius: f64,
    fps: f64,
) -> Result<Value> {
    if !ball.is_finite()
        || !radius.is_finite()
        || !fps.is_finite()
        || radius <= 0.
        || fps <= 0.
        || blade.iter().any(|v| !v.is_finite())
        || grips
            .iter()
            .any(|p| !p.p.is_finite() || !p.q.is_normalized())
    {
        return Err("invalid geometry or clock".into());
    }
    let j = CLUBS
        .iter()
        .position(|&c| c == club)
        .ok_or("unknown delivery")?;
    let (center, basis) = face(club, false)?;
    let direction = basis.row(0);
    let ring = blade
        .iter()
        .copied()
        .filter(|v| (*v - center).dot(direction).abs() < 2e-6)
        .collect::<Vec<_>>();
    if ring.len() < 3 {
        return Err("missing face ring".into());
    }
    let mean = ring.iter().copied().sum::<V>() / ring.len() as f64;
    let normal = normal(&ring, mean, direction)?;
    let pose = grips[1];
    let local_ball = pose.q.inverse() * (ball - pose.p);
    let distance = normal.dot(local_ball - mean);
    let contact = local_ball - distance * normal;
    let (mut low, mut high) = (0f64, 0f64);
    for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let side = (b - a).cross(contact - a).dot(normal);
        low = low.min(side);
        high = high.max(side);
    }
    if !distance.is_finite() || (distance - radius).abs() > 0.0001 || (low < -1e-9 && high > 1e-9) {
        return Err("ball is not tangent inside the modeled face".into());
    }
    let [before, at, after] = grips.map(|p| p.point(contact));
    let incoming = (at - before) * fps;
    let outgoing = (after - at) * fps;
    let velocity = 0.5 * (incoming + outgoing);
    let normal = pose.q * normal;
    if !velocity.is_finite() || velocity.dot(normal) <= 0. {
        return Err("club is not approaching ball".into());
    }
    let angles = |v: V| {
        [
            (-v.y).atan2(v.x).to_degrees(),
            v.z.atan2(v.x.hypot(v.y)).to_degrees(),
        ]
    };
    let [path, attack] = angles(velocity);
    let [azimuth, loft] = angles(normal);
    let offset = basis * (contact - center) * 1000.;
    Ok(
        json!({"club_speed_mps":velocity.length(),"attack_deg":attack,"path_deg":path,"face_deg":azimuth,"dynamic_loft_deg":loft,
        "toe_mm":-offset.y,"high_mm":offset.z,"effective_mass_kg":MASSES[j],"prior_work_j":0.,"contact_residual_mm":1000.*(distance-radius),
        "contact_world_m":at.to_array(),"face_normal_world":normal.to_array(),"club_velocity_world_mps":velocity.to_array(),
        "incoming_interval_mps":incoming.length(),"outgoing_interval_mps":outgoing.length()}),
    )
}

/// Measure the original fairway motion before applying a recoil sidecar.
pub fn read_delivery(root: &Path) -> Result<Value> {
    use super::recoil::inspect::{Skeleton, Track};
    use glam::DQuat as Q;
    let shot = read(&root.join("Rig/shot.json"))?;
    let t = number(&shot["impact"])?;
    let fps = number(&shot["fps"])?;
    let source=tool::usdcat(&root.join("Fairway/Views.usda"),Some("/World/Actor/PlayerIron/Equipment/Head/Blade,/World/Actor/PlayerIron/Golfer/ClubAnimation,/World/ShotBall"))?;
    let field = |key: &str| -> Result<f64> {
        let marker = format!("{key} = ");
        Ok(source
            .lines()
            .find_map(|line| line.trim().strip_prefix(marker.as_str()))
            .ok_or("missing stage metadata")?
            .parse()?)
    };
    if field("timeCodesPerSecond")? != fps
        || field("metersPerUnit")? != 1.
        || !source.contains("upAxis = \"Z\"")
        || t - 1. < field("startTimeCode")?
        || t + 1. > field("endTimeCode")?
    {
        return Err("invalid fairway stage or timing".into());
    }
    let nodes = prims(&source)?;
    let get = |name: &str| {
        nodes
            .iter()
            .find(|p| p.path == name)
            .ok_or_else(|| format!("missing {name}"))
    };
    let prefix = "/World/Actor/PlayerIron";
    let xform = get("/World")?.transform()?
        * get("/World/Actor")?.transform()?
        * get(prefix)?.transform()?;
    let basis = M::from_mat4(xform);
    if !(basis.transpose() * basis).abs_diff_eq(M::IDENTITY, 1e-6) || basis.determinant() < 0. {
        return Err("expected a rigid golfer transform".into());
    }
    let rotation = Q::from_mat3(&basis).normalize();
    let gear = get(&format!("{prefix}/Equipment"))?;
    let head = get(&format!("{prefix}/Equipment/Head/Blade"))?;
    let ball = get("/World/ShotBall")?;
    let center = Track::read(ball, "xformOp:translate", 3, false)?
        .vectors(t)
        .next()
        .unwrap();
    let vertices = numbers::<f32>(head.get("points")?)?;
    if !vertices.len().is_multiple_of(3) {
        return Err("missing rest points".into());
    }
    let blade = vertices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| V::from_array(p.map(f64::from)))
        .collect::<Vec<_>>();
    let p = Track::read(gear, "xformOp:translate", 3, false)?;
    let q = Track::read(gear, "xformOp:orient", 4, true)?;
    let times = [t - 1., t, t + 1.];
    let poses = times.map(|s| Pose {
        p: xform.transform_point3(p.vectors(s).next().unwrap()),
        q: rotation * q.rotations(s).next().unwrap(),
    });
    let mut result = measure_world(
        "7i",
        &blade,
        poses,
        center,
        ball.get("radius")?.parse()?,
        fps,
    )?;
    let actor = Skeleton::read(get(&format!("{prefix}/Golfer/ClubAnimation"))?)?;
    let frames = times.map(|s| actor.sample(s));
    let mut body = json!({});
    for k in [0, 2, 8, 12] {
        let [before, at, after] = frames.map(|state| state[k]);
        let pos = xform.transform_point3(at.p);
        let velocity = rotation * (after.p - before.p) * (fps * 0.5);
        let angle = (after.q.dot(before.q).abs().clamp(0., 1.)).acos() * 2.;
        body[crate::video_club::NAMES[k]] = json!({"position_world_m":pos.to_array(),"velocity_world_mps":velocity.to_array(),"speed_mps":velocity.length(),"angular_speed_deg_s":angle.to_degrees()*fps/2.});
    }
    result["body"] = body;
    result["impact_tick"] = shot["impact"].clone();
    result["fps"] = shot["fps"].clone();
    result["velocity_window_ticks"] = json!(times);
    result["conventions"] =
        json!("World X downrange, -Y right, Z up. Toe and high from the modeled 7i sweet spot.");
    result["assumptions"]=json!("Arc Lab 7 Iron effective mass, no extra shaft term. Ball-first strike, no prior turf work. Central velocity from authored motion.");
    Ok(result)
}
pub fn run(args: &[String]) -> Result<()> {
    let [source, out] = args else {
        return Err("expected club-delivery SCENES OUTPUT".into());
    };
    write(Path::new(out), &read_delivery(Path::new(source))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DQuat as Q;
    #[test]
    fn signed_contact_off_face_and_angular_velocity() -> Result<()> {
        let (center, b) = face("7i", false)?;
        let blade = [[-40., -20.], [40., -20.], [40., 30.], [-40., 30.]]
            .map(|[h, v]| center + (b.row(1) * h + b.row(2) * v) / 1000.);
        let velocity = V::new(27., -2., -1.);
        let mut grips = [-1., 0., 1.].map(|i| Pose {
            p: velocity * (i / 240.),
            q: Q::from_mat3(&b),
        });
        let ball = b * center + V::new(RADIUS, -0.007, 0.004);
        let measure = |keys, ball| measure_world("7i", &blade, keys, ball, RADIUS, 240.);
        let contact = measure(grips, ball)?;
        for (key, target) in [
            ("toe_mm", 7.),
            ("high_mm", 4.),
            ("face_deg", 0.),
            ("dynamic_loft_deg", 0.),
            ("club_speed_mps", 734.0f64.sqrt()),
            ("path_deg", 2.0f64.atan2(27.).to_degrees()),
            ("attack_deg", (-1.0f64).atan2(733.0f64.sqrt()).to_degrees()),
            ("contact_residual_mm", 0.),
        ] {
            assert!((number(&contact[key])? - target).abs() < 1e-7, "{key}");
        }
        for shift in [0.08 * V::Y, 0.002 * V::X] {
            assert!(measure(grips, ball + shift).is_err());
        }
        assert!(measure([grips[2], grips[1], grips[0]], ball).is_err());
        let p = point(&contact["contact_world_m"])?;
        for (grip, angle) in grips.iter_mut().zip([-0.02, 0., 0.02]) {
            grip.q = Q::from_rotation_z(angle) * grip.q;
        }
        let expected = velocity + 240. * 0.02f64.sin() * V::new(-p.y, p.x, 0.);
        assert!(
            point(&measure(grips, ball)?["club_velocity_world_mps"])?.abs_diff_eq(expected, 1e-7)
        );
        Ok(())
    }
    #[test]
    #[ignore = "requires LEAD_PACKAGE, original paired scenes and OpenUSD"]
    fn fairway_before_recoil_matches_archived_inputs() -> Result<()> {
        let package = std::path::PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
        let scenes = package.join("../../../omni-four-20261218/Scenes");
        let expected = read(&package.join("Release/level.json"))?;
        let actual = read_delivery(&scenes)?;
        for (key, v) in expected["delivery"].as_object().unwrap() {
            let a = number(&actual[key])?;
            let b = number(v)?;
            assert!((a - b).abs() < 0.002, "{key} {a} {b}");
        }
        assert_eq!(actual["body"].as_object().unwrap().len(), 4);
        Ok(())
    }
}
