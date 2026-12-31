//! Inspect the composed USD samples independently of the response writer.
//! Dense output keys and the original integer grid use identical acceptance tests.
use super::*;
use crate::{
    local::geometry::{numbers, prims, Prim},
    motion::{fk, Body, Pose, WRISTS},
    pilot::tool::usdcat,
};
use glam::DQuat as Q;
use std::collections::BTreeMap;

pub(crate) struct Track(Vec<(f64, Vec<f64>)>);
impl Track {
    pub(crate) fn read(p: &Prim<'_>, key: &str, n: usize, single: bool) -> Result<Self> {
        let values = |v: &str| -> Result<Vec<f64>> {
            let mut row = numbers::<f64>(v)?;
            if single {
                for x in &mut row {
                    *x = *x as f32 as f64;
                }
            }
            if row.is_empty()
                || (n > 0 && row.len() != n)
                || (n == 0 && !row.len().is_multiple_of(3))
                || !row.iter().all(|x| x.is_finite())
            {
                return Err("unexpected USD channel".into());
            }
            Ok(row)
        };
        let mut rows = Vec::new();
        if let Some(data) = p.samples.get(format!("{key}.timeSamples").as_str()) {
            for line in data.lines().map(str::trim).filter(|s| !s.is_empty()) {
                let (tick, text) = line.split_once(':').ok_or("missing time sample")?;
                let t = tick.parse::<f64>()?;
                let row = values(text)?;
                if !t.is_finite()
                    || rows
                        .last()
                        .is_some_and(|(last, previous): &(f64, Vec<f64>)| {
                            t <= *last || row.len() != previous.len()
                        })
                {
                    return Err("irregular USDA samples".into());
                }
                rows.push((t, row));
            }
        } else {
            rows.push((0., values(p.get(key)?)?));
        }
        if rows.is_empty() {
            return Err("no USD samples".into());
        }
        Ok(Self(rows))
    }
    fn interval(&self, t: f64) -> (&[f64], &[f64], f64) {
        let k = self.0.partition_point(|(s, _)| *s < t);
        let (a, p) = &self.0[k.saturating_sub(1)];
        let (b, q) = &self.0[k.min(self.0.len() - 1)];
        (p, q, if b > a { (t - a) / (b - a) } else { 0. })
    }
    pub(crate) fn vectors(&self, t: f64) -> impl Iterator<Item = V> + '_ {
        let (p, q, u) = self.interval(t);
        p.as_chunks::<3>()
            .0
            .iter()
            .zip(q.as_chunks::<3>().0)
            .map(move |(x, y)| V::from_array(*x).lerp(V::from_array(*y), u))
    }
    pub(crate) fn rotations(&self, t: f64) -> impl Iterator<Item = Q> + '_ {
        let (p, q, u) = self.interval(t);
        let read = |&[w, x, y, z]: &[f64; 4]| Q::from_xyzw(x, y, z, w).normalize();
        p.as_chunks::<4>()
            .0
            .iter()
            .zip(q.as_chunks::<4>().0)
            .map(move |(a, b)| read(a).slerp(read(b), u))
    }
}

pub(crate) struct Skeleton {
    t: Track,
    r: Track,
}
impl Skeleton {
    pub(crate) fn read(p: &Prim<'_>) -> Result<Self> {
        Ok(Self {
            t: Track::read(p, "translations", 63, true)?,
            r: Track::read(p, "rotations", 84, true)?,
        })
    }
    pub(crate) fn sample(&self, t: f64) -> Body {
        let mut rows = self.t.vectors(t).zip(self.r.rotations(t));
        fk(&std::array::from_fn(|_| {
            let (p, q) = rows.next().unwrap();
            Pose { p, q }
        }))
    }
}
struct Inspection {
    skeleton: Skeleton,
    xyz: Track,
    orient: Track,
    head: BTreeMap<String, Track>,
    tube: Track,
}
impl Inspection {
    fn grip(&self, t: f64) -> Pose {
        Pose {
            p: self.xyz.vectors(t).next().unwrap(),
            q: self.orient.rotations(t).next().unwrap(),
        }
    }
    fn contact(&self, row: &Value, shot: &Value, out: &mut Value, ball: Option<V>) -> Result<()> {
        let club = row["club"].as_str().ok_or("missing club")?;
        let name = if matches!(club, "Driver" | "3W" | "5W") {
            "Face"
        } else {
            "Blade"
        };
        let blade = self.head.get(name).ok_or("missing face geometry")?;
        let (patch, normal) = response::patch(row, club)?;
        let rest = blade.vectors(HIT).collect::<Vec<_>>();
        let at = |t: f64| -> Result<V> {
            let mut low = V::splat(f64::INFINITY);
            let mut high = V::splat(f64::NEG_INFINITY);
            let mut sum = V::ZERO;
            for (p, base) in blade.vectors(t).zip(&rest) {
                let shift = p - *base;
                sum += shift;
                low = low.min(shift);
                high = high.max(shift);
            }
            if (high - low).max_element() > 1e-6 {
                return Err("club face lost rigidity".into());
            }
            Ok(stage(self.grip(t).point(patch + sum / rest.len() as f64)))
        };
        let p = at(HIT)?;
        if !p.is_finite() || !p.abs_diff_eq(point(&row["delivery"]["contact_world_m"])?, 1e-6) {
            return Err("strike location moved".into());
        }
        for (sign, side) in [(-1., "pre"), (1., "post")] {
            let target = point(&shot["impact_result"][format!("{side}_club_velocity_mps")])?;
            for (divisor, label) in [(128., "tangent"), (8., "window")] {
                let dt = sign / divisor;
                let v = (at(HIT + dt)? - p) * SIGNS * (FPS / dt);
                let err = (v - target).length();
                out[format!("{side}_{label}_error_mps")] = json!(err);
                if label == "tangent" {
                    out[format!("{side}_velocity_mps")] = json!(v.to_array());
                    if !err.is_finite() || (ball.is_some() && err >= 0.005) {
                        return Err(format!(
                            "club velocity differs from archived impact: {side} {err}"
                        )
                        .into());
                    }
                }
            }
        }
        if let Some(origin) = ball {
            let gap = (p + stage(self.grip(HIT).q * normal) * RADIUS - origin).length();
            if gap >= 1e-6 {
                return Err("face and ball are no longer tangent".into());
            }
            out["tangency_error_mm"] = json!(1000. * gap);
        }
        Ok(())
    }
    fn alignment(&self, out: &mut Value) -> Result<()> {
        let shaft = self.tube.vectors(HIT).collect::<Vec<_>>();
        let mut top = f64::NEG_INFINITY;
        let mut bottom = f64::INFINITY;
        for p in &shaft {
            top = top.max(p.z);
            bottom = bottom.min(p.z);
        }
        let first = self.head.values().next().ok_or("missing head")?;
        let reference = first.vectors(HIT).collect::<Vec<_>>();
        let mut gap = 0.0f64;
        let mut ends = 0.0f64;
        let mut sole = f64::INFINITY;
        let mut count = 0usize;
        for t in response::clock(false)
            .into_iter()
            .take_while(|&t| t <= END as f64)
        {
            let grip = self.grip(t);
            let joints = self.skeleton.sample(t);
            for (index, socket) in [8, 12].into_iter().zip(WRISTS) {
                let residual = joints[index].p.distance(grip.point(socket));
                if !residual.is_finite() {
                    return Err("non-finite wrist motion".into());
                }
                gap = gap.max(residual);
            }
            count += 1;
            if !(HIT - 1.0..=HIT + 10.).contains(&t) {
                continue;
            }
            for p in self.head.values().flat_map(|track| track.vectors(t)) {
                sole = sole.min(grip.point(p).y);
            }
            let shift = first
                .vectors(t)
                .zip(&reference)
                .map(|(a, b)| a - *b)
                .sum::<V>()
                / reference.len() as f64;
            for (p, base) in self.tube.vectors(t).zip(&shaft) {
                if base.z == top {
                    ends = ends.max(p.distance(*base));
                }
                if base.z == bottom {
                    ends = ends.max(p.distance(*base + shift));
                }
            }
        }
        if gap >= 0.001 || ends >= 1e-6 || sole < 0. || !sole.is_finite() {
            return Err(
                format!("check grip, shaft and mat in metres: {gap}, {ends}, {sole}").into(),
            );
        }
        out["max_wrist_gap_mm"] = json!(gap * 1000.);
        out["max_shaft_end_error_mm"] = json!(ends * 1000.);
        out["min_sole_clearance_mm"] = json!(sole * 1000.);
        out["samples"] = json!(count);
        Ok(())
    }
}

pub(super) fn inspect(
    path: &Path,
    row: &Value,
    shot: &Value,
    review: Option<(&[V], &str)>,
) -> Result<Value> {
    let root = if review.is_some() {
        "/World/Variant"
    } else {
        ""
    };
    let mut mask =
        format!("{root}/Golfer/ClubAnimation,{root}/Equipment/Head,{root}/Equipment/Shaft/Tube");
    if let Some((_, plan)) = review {
        let raw = usdcat(path, None)?;
        for marker in [
            "bool reviewOnly = 1",
            "startTimeCode = 0",
            "endTimeCode = 348",
            "framesPerSecond = 240",
            "timeCodesPerSecond = 240",
            "metersPerUnit = 1",
            "upAxis = \"Z\"",
            "active = false",
            &format!("sourcePlan = \"{plan}\""),
            &format!("motionId = {}", row["id"]),
        ] {
            if !raw.contains(marker)
                && !(marker == "bool reviewOnly = 1" && raw.contains("bool reviewOnly = true"))
            {
                return Err(format!("missing review metadata: {marker}").into());
            }
        }
        mask.push_str(",/World/ShotBall,/World/Impact,/World/Actor");
    }
    let layer = usdcat(path, Some(&mask))?;
    let nodes = prims(&layer)?;
    let get = |key: &str| {
        nodes
            .iter()
            .find(|p| p.path == key)
            .ok_or_else(|| format!("missing review prim {key}"))
    };
    if let Some((keys, _)) = review {
        let ball = get("/World/ShotBall")?;
        let actor = get("/World/Variant")?;
        if get("/World/Impact")?.kind != "Camera"
            || get("/World/Actor").is_ok()
            || actor.get("xformOp:rotateX")?.parse::<f64>()? != 90.
            || ball.get("radius")?.parse::<f64>()? != RADIUS
        {
            return Err("invalid recoil stage".into());
        }
        let poses = Track::read(ball, "xformOp:translate", 3, false)?;
        if poses.0.len() != keys.len()
            || poses
                .0
                .iter()
                .zip(keys)
                .enumerate()
                .any(|(i, ((t, p), target))| *t != i as f64 || V::from_slice(p) != *target)
        {
            return Err("archived ball path changed".into());
        }
    }
    let gear = get(&format!("{root}/Equipment"))?;
    let prefix = format!("{root}/Equipment/Head/");
    let mut head = BTreeMap::new();
    for node in &nodes {
        if node.kind == "Mesh" {
            if let Some(name) = node.path.strip_prefix(&prefix) {
                head.insert(name.to_string(), Track::read(node, "points", 0, true)?);
            }
        }
    }
    let rig = Inspection {
        skeleton: Skeleton::read(get(&format!("{root}/Golfer/ClubAnimation"))?)?,
        xyz: Track::read(gear, "xformOp:translate", 3, false)?,
        orient: Track::read(gear, "xformOp:orient", 4, true)?,
        head,
        tube: Track::read(
            get(&format!("{root}/Equipment/Shaft/Tube"))?,
            "points",
            0,
            true,
        )?,
    };
    let mut report = json!({});
    rig.contact(row, shot, &mut report, review.map(|(p, _)| p[IMPACT]))?;
    rig.alignment(&mut report)?;
    Ok(report)
}
