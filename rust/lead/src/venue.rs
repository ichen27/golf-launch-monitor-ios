//! Review of the coupled seven-iron release. Display guides, highlighted
//! balls and the held finish must never be used as training pixels.
use crate::{flight::PilotRooms, launch::RADIUS};
use glam::{DMat4, DVec2 as P, DVec3 as V};
use serde_json::Value;
use std::{fs, path::Path};
pub mod camera_study;
pub mod capture;
pub mod check;
pub mod depth;
pub mod draw;
pub mod flight_study;
pub mod indoor;
pub mod iron;
pub mod media;
pub mod omni_render;
pub mod omni_stage;
pub mod reference;
pub mod replay;
pub mod review;
pub mod rtx_metrics;
pub mod rtx_pack;
mod stage;
pub mod strike_location;
pub mod temporal;
pub mod ultrawide;
pub mod variants;
pub mod visibility;
pub use stage::Stage;

pub const IMPACT: usize = 324;
pub const FINISH: usize = 588;
pub const VIEWS: [&str; 3] = ["Behind", "Trail", "Lead"];
pub const VENUES: [&str; 4] = ["Fairway", "Range", "Home", "Bay"];
type Result<T> = std::result::Result<T, String>;
pub type Point = [f64; 3];

fn read(path: &Path) -> Result<Value> {
    let bytes = fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}
fn point(data: &Value) -> Result<V> {
    let [x, y, z] = serde_json::from_value::<Point>(data.clone()).map_err(|e| e.to_string())?;
    Ok(V::new(x, y, z))
}
fn positions(motion: &Value) -> Result<Vec<V>> {
    let points = motion["positions_m"]
        .as_array()
        .ok_or("missing ball positions")?;
    if points.is_empty() {
        return Err("empty path".into());
    }
    points.iter().map(point).collect()
}

/// Merge uniform samples with exact subframe collisions. Contact keys
/// override any samples at the same tick.
pub fn keyed_centers(motion: &Value) -> Result<Vec<(f64, Point)>> {
    let mut keys = positions(motion)?
        .into_iter()
        .enumerate()
        .map(|(i, p)| (i as f64, p.to_array()))
        .collect::<Vec<_>>();
    for hit in motion["contacts"]
        .as_array()
        .ok_or("missing room contacts")?
    {
        let t = hit["tick"].as_f64().ok_or("missing contact tick")?;
        let p = point(&hit["position_m"])?.to_array();
        match keys.binary_search_by(|(k, _)| k.total_cmp(&t)) {
            Ok(i) => keys[i].1 = p,
            Err(i) => keys.insert(i, (t, p)),
        }
    }
    Ok(keys)
}

#[derive(Clone, Copy, Debug)]
pub struct Projection {
    pub pixel: P,
    pub radius: f64,
    pub inside: bool,
}

/// Original fixed perspective camera, with pixel centres at integer positions.
#[derive(Clone, Copy)]
pub struct Camera {
    world: DMat4,
    inverse: DMat4,
    focal: P,
    half: P,
}

impl Camera {
    pub fn new(world: DMat4, size: [usize; 2], focal_mm: f64, aperture: [f64; 2]) -> Result<Self> {
        let sensor = P::from_array(size.map(|x| x as f64));
        let focal = sensor * focal_mm / P::from_array(aperture);
        if !world.is_finite()
            || world.determinant().abs() < 1e-10
            || !focal.is_finite()
            || focal.min_element() <= 0.
        {
            return Err("invalid view".into());
        }
        Ok(Self {
            world,
            inverse: world.inverse(),
            focal,
            half: sensor * 0.5,
        })
    }

    pub fn project(&self, pos: V) -> Projection {
        let p = self.inverse.transform_point3(pos);
        let depth = (-p.z).max(1e-6);
        let pixel = self.half - P::splat(0.5) + self.focal * P::new(p.x, -p.y) / depth;
        Projection {
            pixel,
            radius: RADIUS * self.focal.x / depth,
            inside: p.z < 0. && pixel.min_element() >= 0. && pixel.cmplt(2. * self.half).all(),
        }
    }
}

pub fn view_size(view: &str) -> Result<[usize; 2]> {
    match view {
        "Behind" => Ok([540, 960]),
        "Lead" | "Trail" => Ok([960, 540]),
        _ => Err("unknown fixed camera".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn contacts_override_samples_and_lens_rejects_behind_camera() {
        let keys = keyed_centers(&json!({"positions_m":[[0,0,0],[1,0,0]],"contacts":[
            {"tick":1,"position_m":[1,0,1]},{"tick":0.3,"position_m":[0.3,0,1]}]}))
        .unwrap();
        assert_eq!(
            keys,
            vec![(0., [0.; 3]), (0.3, [0.3, 0., 1.]), (1., [1., 0., 1.])]
        );
        let c = Camera::new(DMat4::IDENTITY, [100, 60], 10., [20., 12.]).unwrap();
        let p = c.project(-2. * V::Z);
        assert_eq!(p.pixel, P::new(49.5, 29.5));
        assert!(p.inside && (p.radius - 25. * RADIUS).abs() < 1e-12);
        assert!(!c.project(V::Z).inside);
    }
}
