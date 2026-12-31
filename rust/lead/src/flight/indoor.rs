//! Indoor continuation for the original four-venue Lead pilot. Integrate the
//! learned flight in the launch frame, then resolve room contact in USD world
//! coordinates. The material coefficients are scenario assumptions.
use super::{scene_trace, vector, Launch, Value, FPS, G, R, V};
use geometry::{at, Mesh};
use serde::Serialize;
use serde_json::json;
use std::path::Path;

mod geometry;
pub mod material;
#[cfg(test)]
mod tests;

const IMPACT: usize = 324;
const SIGN: V = V::new(1., -1., 1.);
/// Centre and extent of the temporary padded Home partition in USD metres.
pub const HOME_WALL_CENTER: [f64; 3] = [2.04, -0.85, 1.0395];
pub const HOME_WALL_SIZE: [f64; 3] = [0.08, 2., 2.10];

#[derive(Serialize, Clone, Copy)]
struct Surface {
    barrier: &'static str,
    restitution: f64,
    tangent_retained: f64,
    floor: &'static str,
    floor_restitution: f64,
    friction: f64,
    rolling_deceleration_mps2: f64,
}

const HOME: Surface = Surface {
    barrier: "Padded_practice_wall",
    restitution: 0.025,
    tangent_retained: 0.09,
    floor: "Ash_plank",
    floor_restitution: 0.55,
    friction: 0.23,
    rolling_deceleration_mps2: 0.48,
};
const BAY: Surface = Surface {
    barrier: "Projected_fairway",
    restitution: 0.045,
    tangent_retained: 0.10,
    floor: "Run_out",
    floor_restitution: 0.32,
    friction: 0.35,
    rolling_deceleration_mps2: 1.,
};

struct Room {
    surface: Surface,
    objects: Vec<Mesh>,
    floor: f64,
    reference: Vec<V>,
}

#[derive(Clone, Copy)]
struct Contact {
    tick: f64,
    position: V,
    before: V,
    after: V,
    object: &'static str,
}

struct Return {
    tick: f64,
    p: V,
    v: V,
    next: usize,
    samples: Vec<V>,
    contacts: Vec<Contact>,
}

impl Return {
    fn record(&mut self, object: &'static str, before: V) {
        self.contacts.push(Contact {
            tick: self.tick,
            position: self.p,
            before,
            after: self.v,
            object,
        });
    }

    // Exact motion between contacts under gravity or constant rolling drag.
    fn advance(&mut self, duration: f64, acceleration: V) {
        let end = self.tick + duration * FPS;
        let position = |t: f64| self.p + t * (self.v + 0.5 * t * acceleration);
        while (self.next as f64) < end {
            self.samples
                .push(position((self.next as f64 - self.tick) / FPS));
            self.next += 1;
        }
        self.p = position(duration);
        self.v += duration * acceleration;
        self.tick = end;
    }

    fn solve(
        tick: f64,
        center: V,
        incoming: V,
        normal: V,
        s: Surface,
        floor: f64,
    ) -> Result<Self, String> {
        let vn = incoming.dot(normal);
        if vn >= 0. || center.z <= floor {
            return Err("invalid approach to indoor barrier".into());
        }
        let mut path = Self {
            tick,
            p: center,
            v: (incoming - vn * normal) * s.tangent_retained - vn * s.restitution * normal,
            next: tick.ceil() as usize,
            samples: Vec::new(),
            contacts: Vec::new(),
        };
        path.record(s.barrier, incoming);
        for _ in 0..32 {
            let vz = path.v.z;
            let dt = (vz + (vz * vz + 2. * G * (path.p.z - floor)).sqrt()) / G;
            path.advance(dt, -G * V::Z);
            path.p.z = floor;
            let before = path.v;
            path.v.z *= -s.floor_restitution;
            if path.v.z.powi(2) / (2. * G) < 0.00025 {
                path.v.z = 0.;
            }
            let speed = path.v.truncate().length();
            if speed > 0. {
                // The screen model does not resolve spin. Limit each impulse
                // at the rolling transition for a non-spinning solid sphere.
                let loss = (2. * speed / 7.).min(s.friction * (path.v.z - before.z));
                path.v.x *= 1. - loss / speed;
                path.v.y *= 1. - loss / speed;
            }
            path.record(s.floor, before);
            if path.v.z == 0. {
                let duration = path.v.length() / s.rolling_deceleration_mps2;
                if duration > 0. {
                    path.advance(duration, -path.v / duration);
                }
                path.samples.extend([path.p, path.p]);
                return Ok(path);
            }
        }
        Err("indoor ball did not settle".into())
    }
}

impl Room {
    fn rebound(&self, out: &[V]) -> Result<Return, String> {
        let (tick, normal) = self.wall(out)?;
        let i = tick.floor() as usize - IMPACT;
        let incoming = (out.get(i + 1).ok_or("no sample after room contact")? - out[i]) * FPS;
        let path = Return::solve(
            tick,
            at(out, tick),
            incoming,
            normal,
            self.surface,
            self.floor + R,
        )?;
        // Reject secondary obstacles, including the step onto the hitting mat.
        for m in &self.objects {
            if m.name.starts_with(self.surface.floor) || m.name == self.surface.barrier {
                continue;
            }
            let mut previous = path.contacts[0].position;
            for &p in &path.samples {
                if m.bounds.swept(previous, p) {
                    return Err(format!("return intersects {}", m.name));
                }
                previous = p;
            }
        }
        Ok(path)
    }

    fn trajectory(&self, flight: Value) -> Result<Value, String> {
        let anchor = self.reference[0];
        let points = flight["positions_m"]
            .as_array()
            .ok_or("missing outgoing positions")?;
        let points = points
            .get(..49)
            .ok_or("insufficient indoor motion samples")?;
        let out = points
            .iter()
            .map(|p| Ok(anchor + SIGN * (vector(p)? - V::Z * R)))
            .collect::<Result<Vec<V>, String>>()?;
        let path = self.rebound(&out)?;
        let first = path.contacts[0];
        let relative = |p: V| ((p - anchor) * SIGN + V::Z * R).to_array();
        let elapsed = |tick: f64| (tick - IMPACT as f64) / FPS;
        let start = first.tick.ceil() as usize - IMPACT;
        let mut keys = out[..start]
            .iter()
            .chain(&path.samples)
            .enumerate()
            .map(|(i, &p)| ((IMPACT + i) as f64, relative(p)))
            .collect::<Vec<_>>();
        let mut events = vec![flight["events"][0].clone()];
        for (i, c) in path.contacts.iter().enumerate() {
            let pos = relative(c.position);
            match keys.binary_search_by(|(t, _)| t.total_cmp(&c.tick)) {
                Ok(i) => keys[i].1 = pos,
                Err(i) => keys.insert(i, (c.tick, pos)),
            }
            events.push(json!({
                "kind":if i==0{"barrier"}else{"floor"},"time_s":elapsed(c.tick),
                "position_m":pos,"object":c.object,
                "incoming_mps":(SIGN*c.before).to_array(),"outgoing_mps":(SIGN*c.after).to_array(),
            }));
        }
        let (times, positions): (Vec<_>, Vec<_>) =
            keys.into_iter().map(|(t, p)| (elapsed(t), p)).unzip();
        Ok(json!({
            "times_s":times,"positions_m":positions,"events":events,
            "summary":{"first_barrier_s":elapsed(first.tick),"rest_s":elapsed(path.tick),"rest_m":relative(path.p)},
            "materials":self.surface,"environment":flight["environment"],
        }))
    }
}

/// Static pilot room geometry. Load once per verified NativeSweep package.
pub struct PilotRooms {
    home: Room,
    bay: Room,
}

impl PilotRooms {
    /// Read only the original room and address geometry, never pilot outcomes.
    /// The caller verifies the reviewed package with [crate::package::verify].
    pub fn load(package: &Path) -> Result<Self, String> {
        Self::from_release(&package.join("Release"))
    }

    /// Read a standalone coupled venue release.
    pub fn from_release(root: &Path) -> Result<Self, String> {
        let views = |venue: &str| root.join(venue).join("Views.usda");
        let home = geometry::reference(&views("Home"))?;
        let bay = geometry::reference(&views("Bay"))?;
        if home[0] != bay[0]
            || home[0] != geometry::reference(&views("Fairway"))?[0]
            || home[0] != geometry::reference(&views("Range"))?[0]
            || home[0].z != R
        {
            return Err("inconsistent venue address origins".into());
        }
        Ok(Self {
            home: Room::load(&views("Home"), HOME, home)?,
            bay: Room::load(&views("Bay"), BAY, bay)?,
        })
    }

    pub fn anchor(&self, venue: &str) -> Result<[f64; 3], String> {
        match venue {
            "Fairway" | "Range" | "Home" | "Bay" => Ok(self.home.reference[0].to_array()),
            _ => Err("unknown pilot venue".into()),
        }
    }

    /// Compute the ball path for a v1 scene. Practice swings have no launch.
    pub fn path_for(
        &self,
        bundle: &Value,
        spec: &Value,
        launch: Option<Launch>,
    ) -> Result<Value, String> {
        let venue = spec["venue"].as_str().ok_or("missing pilot venue")?;
        self.anchor(venue)?;
        if spec["hit"].as_bool() != Some(launch.is_some()) {
            return Err("inconsistent launch and hit indicator".into());
        }
        let flight = scene_trace(bundle, spec, launch)?;
        match (venue, launch) {
            ("Home", Some(_)) => self.home.trajectory(flight),
            ("Bay", Some(_)) => self.bay.trajectory(flight),
            _ => Ok(flight),
        }
    }
}

impl PilotRooms {
    fn room(&self, venue: &str) -> Result<&Room, String> {
        match venue {
            "Bay" => Ok(&self.bay),
            "Home" => Ok(&self.home),
            _ => Err("expected Bay or Home".into()),
        }
    }

    /// First contact in the unmodified seven-iron room, before adding the pad.
    pub fn indoor_contact(&self, venue: &str) -> Result<Option<Value>, String> {
        if matches!(venue, "Range" | "Fairway") {
            return Ok(None);
        }
        let room = self.room(venue)?;
        let (tick, m) = room.first_hit(&room.reference)?;
        Ok(Some(json!({"tick":tick,"object":m.name})))
    }

    /// World-space 240 Hz path with exact subframe obstacle and floor events.
    /// A new delivery supplies offsets from address including the hold through
    /// tick 324. Without offsets use the coupled seven-iron room reference.
    pub fn rebound(
        &self,
        venue: &str,
        flight: Option<&[[f64; 3]]>,
        tee: f64,
    ) -> Result<Value, String> {
        let room = self.room(venue)?;
        let out = if let Some(offsets) = flight {
            if offsets.len() < IMPACT + 49
                || !(0.0..=0.102).contains(&tee)
                || !offsets.iter().flatten().all(|x| x.is_finite())
                || offsets[..=IMPACT].iter().flatten().any(|&x| x != 0.)
            {
                return Err("invalid address, tee or room flight".into());
            }
            let origin = room.reference[0] + tee * V::Z;
            offsets[IMPACT..IMPACT + 49]
                .iter()
                .map(|&p| origin + SIGN * V::from_array(p))
                .collect::<Vec<_>>()
        } else {
            room.reference.clone()
        };
        let path = room.rebound(&out)?;
        let start = path.contacts[0].tick.ceil() as usize - IMPACT;
        let mut positions = vec![out[0].to_array(); IMPACT];
        positions.extend(
            out[..start]
                .iter()
                .chain(&path.samples)
                .map(|p| p.to_array()),
        );
        let contacts = path
            .contacts
            .iter()
            .map(|c| {
                json!({
                    "tick":c.tick,"object":c.object,"position_m":c.position.to_array(),
                    "before_mps":c.before.to_array(),"after_mps":c.after.to_array()
                })
            })
            .collect::<Vec<_>>();
        let changed_objects = if venue == "Home" {
            json!([{"object":HOME.barrier,"center_m":HOME_WALL_CENTER,"size_m":HOME_WALL_SIZE}])
        } else {
            json!([])
        };
        Ok(
            json!({"positions_m":positions,"fps":FPS as usize,"impact":IMPACT,
            "contacts":contacts,"materials":room.surface,"changed_objects":changed_objects,
            "floor_z_m":room.floor,"rest_tick":path.tick}),
        )
    }
}
