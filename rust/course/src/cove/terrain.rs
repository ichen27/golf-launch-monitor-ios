//! Sample the same signed-distance field and banks as LinksTerrain on Range.
//! Coordinates are yards east of the tee, up, and downrange.
use crate::{repo, Result};
use flate2::read::GzDecoder;
use serde::Deserialize;
use std::{fs, io::Read};

#[derive(Deserialize)]
pub(super) struct Spot {
    pub x: f64,
    pub z: f64,
    pub w: f64,
    pub d: f64,
}
#[derive(Deserialize)]
pub(super) struct Wood {
    pub x: f64,
    pub z: f64,
    pub h: f64,
    pub w: f64,
}
#[derive(Deserialize)]
struct Model {
    heights: Vec<f64>,
    spots: Vec<Spot>,
    woods: Vec<Wood>,
}
pub struct Ground {
    banks: Vec<f64>,
    field: Vec<u8>,
    pub(super) spots: Vec<Spot>,
    pub(super) woods: Vec<Wood>,
    pub(super) bunkers: Vec<[f64; 5]>,
}
pub fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn grid<const N: usize>(
    width: usize,
    height: usize,
    u: f64,
    v: f64,
    sample: impl Fn(usize, usize) -> f64,
) -> [f64; N] {
    let (u, v) = (
        u.clamp(0., width as f64 - 1.001),
        v.clamp(0., height as f64 - 1.001),
    );
    let k = v as usize * width + u as usize;
    let (a, b) = (u.fract(), v.fract());
    std::array::from_fn(|c| {
        let row = |k| (1. - a) * sample(k, c) + a * sample(k + 1, c);
        (1. - b) * row(k) + b * row(k + width)
    })
}
impl Ground {
    pub fn load() -> Result<Self> {
        let root = repo().join("Unity/Assets/Resources");
        let Model {
            heights,
            spots,
            woods,
        } = serde_json::from_slice(&fs::read(root.join("Cove.json"))?)?;
        let mut field = vec![];
        GzDecoder::new(fs::File::open(root.join("LinksRange.bytes"))?)
            .take(720 * 400 * 4 + 1)
            .read_to_end(&mut field)?;
        let spec = fs::read_to_string(repo().join("course/range/terrain.js"))?;
        let list = spec
            .split_once("export const bunkers = ")
            .and_then(|(_, r)| r.split_once(';'))
            .ok_or("Missing bunker plan")?
            .0;
        let bunkers: Vec<[f64; 5]> = serde_json::from_str(&list.replace(",\n]", "]"))?;
        if heights.len() != 181 * 101
            || field.len() != 720 * 400 * 4
            || spots.len() != 5
            || bunkers.len() != 11
        {
            return Err("Cove terrain grid or feature count changed".into());
        }
        Ok(Self {
            banks: heights,
            field,
            spots,
            woods,
            bunkers,
        })
    }
    pub fn greens(&self) -> Vec<[f64; 2]> {
        self.spots.iter().map(|s| [s.x, s.z]).collect()
    }
    pub fn sand(&self) -> Vec<[f64; 2]> {
        self.bunkers.iter().map(|s| [s[0], s[1]]).collect()
    }
    pub fn cuts(&self, x: f64, z: f64) -> [f64; 4] {
        grid(
            400,
            720,
            (x + 100.) * 2. - 0.5,
            (340. - z) * 2. - 0.5,
            |k, c| (self.field[4 * k + c] as f64 - 128.) / 32.,
        )
    }
    pub fn height(&self, x: f64, z: f64) -> f64 {
        let [green, sand, _, shore] = self.cuts(x, z);
        let d = 1. + sand * 0.22;
        let lip = smooth(0.85, 1.03, d) * (1. - smooth(1.03, 1.45, d));
        let bunker = (lip * (0.28 + 0.14 * (x * 0.84 + z * 0.45).sin())
            - 0.91 * (1. - smooth(0.58, 1.02, d)))
            * smooth(-0.3, 0.55, green);
        let turf = smooth(0., 3.8, green);
        let folds = 0.49 * (0.19 * x + 0.057 * z).sin() + 0.38 * (0.22 * z - 0.068 * x).sin();
        let fan = smooth(3., 26., z + x.abs() * 0.48);
        let valley = -7.4 * (1. - (-0.067 * (z - 2.5).max(0.)).exp()) + 5.65 * smooth(65., 322., z);
        let [banks] = grid(101, 181, (x + 100.) * 0.5, (340. - z) * 0.5, |k, _| {
            self.banks[k]
        });
        let y = valley
            + fan
                * (banks
                    + turf * folds * (0.7 + smooth(26., 78., x.abs()))
                    + 0.32 * (1. - turf)
                    + bunker);
        -10.3 + (10.3 + y) * smooth(-2.2, 3.95, shore)
    }
    // ShowCourse uses the triangles of the half-yard mesh, not a smooth surface.
    pub fn camera_ground(&self, x: f64, z: f64) -> f64 {
        let (left, top) = ((x * 2.).floor() * 0.5, (z * 2.).ceil() * 0.5);
        let (u, v) = (2. * (x - left), 2. * (top - z));
        let a = self.height(left + 0.5, top);
        let b = self.height(left, top - 0.5);
        if u + v <= 1. {
            (1. - u - v) * self.height(left, top) + u * a + v * b
        } else {
            (u + v - 1.) * self.height(left + 0.5, top - 0.5) + (1. - v) * a + (1. - u) * b
        }
    }
}
