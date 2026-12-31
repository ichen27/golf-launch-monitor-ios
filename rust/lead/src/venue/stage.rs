//! Fixed-camera release at impact and at the 588-tick held finish. Resolve
//! layer references with native OpenUSD and keep the reviewed rig in metres.
use super::{
    depth::{Face, Geometry},
    positions, read, view_size, Camera, PilotRooms, Result, Value, FINISH, IMPACT, RADIUS, V,
    VENUES, VIEWS,
};
use crate::{
    local::geometry::{flatten, numbers, prims, quat, vector, Binding, Prim},
    motion::{fk, Pose},
};
use glam::{DMat4, DQuat};
use serde_json::json;
use std::{collections::BTreeMap, path::Path};

const PLAYER: &str = "/World/Actor/PlayerIron";
const GOLFER: &str = "/World/Actor/PlayerIron/Golfer/";
const EQUIPMENT: &str = "/World/Actor/PlayerIron/Equipment";

fn sample<'a>(node: &Prim<'a>, key: &str, t: usize) -> Result<&'a str> {
    let values = node
        .samples
        .get(key)
        .ok_or_else(|| format!("missing {key} on {}", node.path))?;
    let mut last = None;
    for line in values.lines().filter(|s| !s.trim().is_empty()) {
        let (k, v) = line.trim().split_once(':').ok_or("missing USD time key")?;
        let k = k.parse::<f64>().map_err(|e| e.to_string())?;
        let v = v.trim().trim_end_matches(',');
        if k == t as f64 || (k > t as f64 && last.is_none()) {
            return Ok(v);
        }
        if k > t as f64 {
            return Err(format!("missing exact tick {t} for {key} on {}", node.path));
        }
        last = Some(v);
    }
    last.ok_or_else(|| format!("empty time series {key}"))
}

fn node<'a, 'b>(nodes: &'a [Prim<'b>], path: &str) -> Result<&'a Prim<'b>> {
    nodes
        .iter()
        .find(|n| n.path == path)
        .ok_or_else(|| format!("missing USD prim {path}"))
}

fn matrix(node: &Prim<'_>, nodes: &[Prim<'_>]) -> Result<DMat4> {
    let mut m = node.transform()?;
    let mut parent = node.parent;
    while let Some(i) = parent {
        m = nodes[i].transform()? * m;
        parent = nodes[i].parent;
    }
    Ok(m)
}

struct Rig {
    mount: DMat4,
    inverse_bind: Vec<DMat4>,
    frames: BTreeMap<usize, (Vec<DMat4>, DMat4)>,
}

impl Rig {
    fn read(nodes: &[Prim<'_>], full: bool) -> Result<Self> {
        let player = node(nodes, PLAYER)?;
        let mount = matrix(player, nodes)?;
        let skeleton = node(nodes, &format!("{GOLFER}Skeleton"))?;
        let animation = node(nodes, &format!("{GOLFER}ClubAnimation"))?;
        if skeleton.get("joints")? != animation.get("joints")? {
            return Err("unmatched joint order".into());
        }
        let tool = node(nodes, EQUIPMENT)?;
        let binds = numbers::<f64>(skeleton.get("bindTransforms")?)?;
        if binds.len() != 21 * 16 {
            return Err("expected the coupled 21-joint rig".into());
        }
        let inverse_bind = binds
            .as_chunks::<16>()
            .0
            .iter()
            .map(|a| DMat4::from_cols_array(a).inverse())
            .collect::<Vec<_>>();
        let mut frames = BTreeMap::new();
        for tick in (4..=FINISH).step_by(8).filter(|&k| full || k == FINISH) {
            let xyz = vector::<63>(sample(animation, "translations.timeSamples", tick)?)?;
            let q = vector::<84>(sample(animation, "rotations.timeSamples", tick)?)?;
            let local = std::array::from_fn(|i| Pose {
                p: V::from_slice(&xyz[i * 3..]),
                q: DQuat::from_xyzw(q[4 * i + 1], q[4 * i + 2], q[4 * i + 3], q[4 * i]).normalize(),
            });
            let joints = fk(&local)
                .into_iter()
                .map(|pose| DMat4::from_rotation_translation(pose.q, pose.p))
                .collect();
            let grip = DMat4::from_rotation_translation(
                quat(sample(tool, "xformOp:orient.timeSamples", tick)?)?,
                V::from_array(vector(sample(
                    tool,
                    "xformOp:translate.timeSamples",
                    tick,
                )?)?),
            );
            frames.insert(tick, (joints, grip));
        }
        Ok(Self {
            mount,
            inverse_bind,
            frames,
        })
    }

    fn pose(&self, tick: usize) -> Result<(Vec<DMat4>, DMat4)> {
        let (joints, grip) = self.frames.get(&tick).ok_or("unavailable player pose")?;
        Ok((
            joints
                .iter()
                .zip(&self.inverse_bind)
                .map(|(pose, bind)| self.mount * *pose * *bind)
                .collect(),
            self.mount * *grip,
        ))
    }
}

struct Part {
    points: Vec<V>,
    indices: Vec<u32>,
    bindings: Option<Vec<Binding>>,
    // Captured panels outside this interval hold the first or final state.
    animated: Option<[Vec<V>; 3]>,
}

impl Part {
    fn vertices(&self, tick: usize, skin: &[DMat4], tool: DMat4) -> Vec<V> {
        if let Some(bindings) = &self.bindings {
            self.points
                .iter()
                .zip(bindings)
                .map(|(&p, b)| {
                    skin[b.ids[0]].transform_point3(p) * b.weights[0]
                        + skin[b.ids[1]].transform_point3(p) * b.weights[1]
                })
                .collect()
        } else {
            let points = match &self.animated {
                Some(tracks) if tick < 340 => {
                    &tracks[usize::from(tick >= 324) + usize::from(tick >= 332)]
                }
                _ => &self.points,
            };
            points.iter().map(|&v| tool.transform_point3(v)).collect()
        }
    }
}

fn faces(points: &[V], indices: &[u32]) -> Vec<Face> {
    indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|tri| tri.map(|i| points[i as usize]))
        .collect()
}

fn visible(nodes: &[Prim<'_>], index: usize) -> bool {
    let mut index = Some(index);
    let mut purpose = None;
    while let Some(i) = index {
        let n = &nodes[i];
        if n.fields.get("visibility") == Some(&"\"invisible\"") {
            return false;
        }
        purpose = purpose.or(n.fields.get("purpose"));
        index = n.parent;
    }
    !matches!(purpose, Some(&"\"guide\"" | &"\"proxy\""))
}

// Venue depth originally used 32 segments on a rail or pin. Keep the
// silhouette independent of the standalone renderer's tessellation.
fn fixture(n: &Prim<'_>, world: DMat4) -> Result<Vec<Face>> {
    let dim = |name| -> Result<f64> {
        let [x] = vector(n.get(name)?)?;
        if x <= 0. {
            return Err("invalid fixture dimension".into());
        }
        Ok(x)
    };
    let (ring, z, axis) = if n.kind == "Cube" {
        let r = dim("size")? * 0.5;
        (vec![[-r, -r], [r, -r], [r, r], [-r, r]], r, "\"Z\"")
    } else {
        let r = dim("radius")?;
        let points = (0..32)
            .map(|i| {
                let (s, c) = (i as f64 * std::f64::consts::PI / 16.).sin_cos();
                [c * r, s * r]
            })
            .collect();
        (
            points,
            dim("height")? * 0.5,
            n.fields.get("axis").copied().unwrap_or("\"Z\""),
        )
    };
    let n = ring.len();
    let mut points = Vec::with_capacity(2 * n);
    for h in [-z, z] {
        for &[a, b] in &ring {
            let p = match axis {
                "\"X\"" => V::new(h, a, b),
                "\"Y\"" => V::new(a, h, b),
                "\"Z\"" => V::new(a, b, h),
                _ => return Err("invalid cylinder axis".into()),
            };
            points.push(world.transform_point3(p));
        }
    }
    let mut faces = Vec::with_capacity(4 * n - 4);
    for i in 0..n {
        let j = (i + 1) % n;
        for indices in [[i, j, i + n], [j, j + n, i + n]] {
            faces.push(indices.map(|k| points[k]));
        }
        if i > 0 && j != 0 {
            for offset in [0, n] {
                faces.push([0, i, j].map(|k| points[k + offset]));
            }
        }
    }
    Ok(faces)
}

/// Shared fixed room geometry and animation from the reviewed seven-iron stage.
pub struct Stage {
    pub venue: String,
    pub origin: V,
    cameras: BTreeMap<String, Camera>,
    ball: Vec<V>,
    pub blockers: Geometry,
    pub(crate) turf: Geometry,
    rig: Rig,
    player: Vec<Part>,
    pub(super) wall_mask: Vec<Face>,
}

impl Stage {
    pub fn open(root: &Path, venue: &str) -> Result<Self> {
        if !VENUES.contains(&venue) {
            return Err("unknown venue".into());
        }
        let source = flatten(&root.join(venue).join("Views.usda"))?;
        let mut nodes = prims(&source)?;
        let mut cameras = BTreeMap::new();
        for name in VIEWS {
            let n = node(&nodes, &format!("/World/{name}"))?;
            let f = |key| -> Result<f64> { Ok(vector::<1>(n.get(key)?)?[0] as f32 as f64) };
            cameras.insert(
                name.into(),
                Camera::new(
                    matrix(n, &nodes)?,
                    view_size(name)?,
                    f("focalLength")?,
                    [f("horizontalAperture")?, f("verticalAperture")?],
                )?,
            );
        }
        let ball = node(&nodes, "/World/ShotBall")?;
        let origin = V::from_array(vector(sample(
            ball,
            "xformOp:translate.timeSamples",
            IMPACT,
        )?)?);
        if (vector::<1>(ball.get("radius")?)?[0] - RADIUS).abs() > 1e-8 {
            return Err("expected regulation ball".into());
        }
        let ball = (IMPACT..=FINISH + 1)
            .map(|t| {
                Ok(V::from_array(vector(sample(
                    ball,
                    "xformOp:translate.timeSamples",
                    t,
                )?)?))
            })
            .collect::<Result<Vec<_>>>()?;
        let rig = Rig::read(&nodes, venue != "Bay")?;
        let mut player = Vec::new();
        let mut wall_mask = Vec::new();
        let mut blockers = Vec::new();
        let mut turf = Vec::new();
        for i in 0..nodes.len() {
            let n = &nodes[i];
            if !matches!(n.kind, "Cube" | "Cylinder" | "Mesh") || !visible(&nodes, i) {
                continue;
            }
            if n.kind != "Mesh" {
                blockers.extend(fixture(n, matrix(n, &nodes)?)?);
                continue;
            }
            let n = &mut nodes[i];
            let animated = if n.samples.contains_key("points.timeSamples") {
                n.fields
                    .insert("points", sample(n, "points.timeSamples", FINISH)?);
                if venue != "Bay" && n.path.starts_with(EQUIPMENT) {
                    let mut states = Vec::new();
                    for tick in [316, 324, 332] {
                        let flat = numbers::<f32>(sample(n, "points.timeSamples", tick)?)?;
                        states.push(
                            flat.as_chunks::<3>()
                                .0
                                .iter()
                                .map(|p| V::from_array(p.map(f64::from)))
                                .collect(),
                        );
                    }
                    Some(states.try_into().map_err(|_| "expected three club poses")?)
                } else {
                    None
                }
            } else {
                None
            };
            let (vertices, indices) = n.shape()?;
            let points = vertices
                .into_iter()
                .map(|x| V::from_array(x.map(f64::from)))
                .collect::<Vec<_>>();
            if n.path.starts_with(PLAYER) {
                let bindings = if n.path.starts_with(GOLFER) {
                    Some(n.skin(points.len())?)
                } else {
                    None
                };
                player.push(Part {
                    points,
                    indices,
                    bindings,
                    animated,
                });
                continue;
            }
            let n = &nodes[i];
            let world = matrix(n, &nodes)?;
            let points = points
                .into_iter()
                .map(|p| world.transform_point3(p))
                .collect::<Vec<_>>();
            let tris = faces(&points, &indices);
            if n.path.starts_with("/World/Venue/Set/Field/Turf") {
                turf.extend_from_slice(&tris);
            }
            if venue == "Home"
                && n.path.starts_with("/World/Venue/Set/Objects/")
                && points.iter().all(|p| p.x < 2.)
                && points.iter().any(|p| p.z > 0.01)
            {
                wall_mask.extend_from_slice(&tris);
            }
            blockers.extend(tris);
        }
        let mut stage = Self {
            venue: venue.into(),
            origin,
            cameras,
            ball,
            blockers: Geometry::new(vec![]),
            turf: Geometry::new(turf),
            rig,
            player,
            wall_mask,
        };
        blockers.extend(stage.player_faces(FINISH)?);
        stage.blockers = Geometry::new(blockers);
        Ok(stage)
    }

    pub(super) fn player_faces(&self, tick: usize) -> Result<Vec<Face>> {
        let (joints, tool) = self.rig.pose(tick)?;
        let mut out = Vec::new();
        for part in &self.player {
            let pts = part.vertices(tick, &joints, tool);
            if pts.len() != part.points.len() {
                return Err("changed club topology".into());
            }
            out.extend(faces(&pts, &part.indices));
        }
        Ok(out)
    }

    /// Evaluate the reference ball animation only in the captured interval.
    pub fn ball(&self, tick: f64) -> Result<V> {
        if !tick.is_finite() || tick > FINISH as f64 + 1. {
            return Err("time outside reference animation".into());
        }
        let t = (tick - IMPACT as f64).max(0.);
        let i = t.floor() as usize;
        Ok(if t.fract() == 0. {
            self.ball[i]
        } else {
            self.ball[i].lerp(self.ball[i + 1], t.fract())
        })
    }

    pub(super) fn club(&self, tick: usize) -> Result<Vec<Vec<V>>> {
        let (joints, tool) = self.rig.pose(tick)?;
        Ok(self
            .player
            .iter()
            .filter(|part| part.bindings.is_none())
            .map(|part| part.vertices(tick, &joints, tool))
            .collect())
    }

    pub fn camera(&self, name: &str) -> Result<Camera> {
        self.cameras
            .get(name)
            .copied()
            .ok_or_else(|| "unknown fixed camera".into())
    }

    pub fn series(&self, root: &Path, rooms: &PilotRooms) -> Result<Value> {
        if matches!(self.venue.as_str(), "Home" | "Bay") {
            return rooms.rebound(&self.venue, None, 0.);
        }
        let range = self.venue == "Range";
        let record = read(&root.join(if range { "level.json" } else { "physics.json" }))?;
        if record["fps"] != 240
            || record["impact"] != IMPACT
            || record["position_axes"] != json!(["forward", "right", "up"])
        {
            return Err("expected 240 Hz flight from address".into());
        }
        let mut path = positions(&record)?
            .into_iter()
            .map(|p| self.origin + p * V::new(1., -1., 1.))
            .collect::<Vec<_>>();
        let model = if range {
            let t = record["ground"]["contacts"][0]["t"]
                .as_f64()
                .ok_or("missing level contact")?;
            let old = IMPACT + (t * 240.).round_ties_even() as usize;
            path = self.turf.range_path(&path, self.origin, RADIUS, old)?;
            "First range turf intersection, then level rebound and rollout draped over local turf"
        } else {
            "Terrain-aware Arc Lab flight, bounce and roll"
        };
        let samples = path.iter().map(|p| p.to_array()).collect::<Vec<_>>();
        Ok(
            json!({"positions_m":samples,"fps":240,"impact":IMPACT,"rest_tick":path.len()-1,"model":model}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, path::PathBuf};
    #[test]
    fn fixtures_inherit_visibility_and_transform() -> Result<()> {
        let mut nodes = prims(
            r#"def Xform "Room"
{
    double3 xformOp:translate = (0, 0, -3)
    uniform token[] xformOpOrder = ["xformOp:translate"]
    def Cube "Mat"
    {
        double size = 2
    }
    def Cylinder "Rail"
    {
        double radius = 1
        double height = 2
        uniform token axis = "Y"
    }
}"#,
        )?;
        let camera = Camera::new(DMat4::IDENTITY, [960, 540], 1., [1., 1.])?;
        for index in [1, 2] {
            assert!(visible(&nodes, index));
            let shape = &nodes[index];
            let tris = fixture(shape, matrix(shape, &nodes)?)?;
            assert_eq!(tris.len(), if index == 1 { 12 } else { 124 });
            let geometry = Geometry::new(tris);
            assert!(!geometry.unobstructed(&camera, -6. * V::Z));
            assert!(geometry.unobstructed(&camera, -V::Z));
        }
        nodes[0].fields.insert("visibility", "\"invisible\"");
        assert!(!visible(&nodes, 1) && !visible(&nodes, 2));
        Ok(())
    }
    #[test]
    #[ignore = "requires LEAD_PACKAGE, LEAD_FULL_SHOT and native usdcat"]
    fn projected_landings_and_hidden_range_ball() -> Result<()> {
        let root = PathBuf::from(env::var_os("LEAD_PACKAGE").unwrap()).join("Release");
        let archive = PathBuf::from(env::var_os("LEAD_FULL_SHOT").unwrap());
        let rooms = PilotRooms::from_release(&root)?;
        let audit = read(&archive.join("visibility.json"))?;
        for venue in VENUES {
            let stage = Stage::open(&root, venue)?;
            let path = positions(&stage.series(&root, &rooms)?)?;
            let expected = positions(&read(&archive.join(format!("{venue}.json")))?)?;
            assert_eq!(path.len(), expected.len(), "{venue}");
            let max = path
                .iter()
                .zip(&expected)
                .map(|(a, b)| a.distance(*b))
                .fold(0_f64, f64::max);
            eprintln!("{venue}, {} samples, max error {max:e} m", path.len());
            assert!(max < 1e-7);
            for view in VIEWS {
                let camera = stage.camera(view)?;
                let visible = path
                    .iter()
                    .enumerate()
                    .map(|(t, &p)| {
                        camera.project(p).inside
                            && (t <= FINISH || stage.blockers.unobstructed(&camera, p))
                    })
                    .collect::<Vec<_>>();
                let last = visible.iter().rposition(|&x| x).unwrap();
                assert_eq!(
                    audit[format!("{venue}-{view}")]["last_visible_tick"],
                    last,
                    "{venue} {view}"
                );
                if view == "Behind" && matches!(venue, "Range" | "Fairway") {
                    let land = if venue == "Range" { 1190 } else { 1160 };
                    assert!(path[IMPACT..=land]
                        .iter()
                        .all(|&p| camera.project(p).inside));
                    assert!(camera.project(path[land]).radius < 0.5);
                    assert!(path[land].z <= path[land - 1].z && path[land].z < path[land + 1].z);
                    let hidden = (FINISH + 1..land + 6)
                        .filter(|&k| !visible[k])
                        .collect::<Vec<_>>();
                    assert_eq!(
                        hidden,
                        if venue == "Range" {
                            vec![1190, 1191, 1192]
                        } else {
                            vec![]
                        }
                    );
                }
            }
        }
        Ok(())
    }
}
