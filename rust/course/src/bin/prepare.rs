//! Rebuild the Pebble Beach vector and one-metre height layers from the
//! two original OpenStreetMap responses and a USGS 3DEP GeoTIFF.
use dimple_course::{repo, Result};
use flate2::{Compression, GzBuilder};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, env, fs, io::Write, path::Path};

#[path = "prepare/grid.rs"]
mod grid;
#[path = "prepare/native.rs"]
mod native;
#[path = "prepare/shapes.rs"]
mod shapes;
#[cfg(test)]
#[path = "prepare/tests.rs"]
mod tests;

type Pt = [f64; 2];
type Polygon = Vec<Vec<Pt>>;
const WEST: f64 = 593800.;
const NORTH: f64 = 4048200.;
const WIDTH: usize = 2300;
const HEIGHT: usize = 2200;
const BLUE: [u16; 18] = [
    378, 509, 397, 333, 189, 498, 107, 416, 483, 444, 370, 202, 401, 559, 393, 400, 182, 541,
];

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Node,
    Way,
    Relation,
}
#[derive(Deserialize)]
struct Member {
    #[serde(rename = "ref")]
    id: u64,
    role: String,
}
#[derive(Deserialize)]
struct Element {
    #[serde(rename = "type")]
    kind: Kind,
    id: u64,
    lat: Option<f64>,
    lon: Option<f64>,
    #[serde(default)]
    nodes: Vec<u64>,
    #[serde(default)]
    members: Vec<Member>,
    #[serde(default)]
    tags: HashMap<String, String>,
}
#[derive(Deserialize)]
struct Extract {
    elements: Vec<Element>,
}

#[derive(Serialize, Default)]
struct Layers {
    fairway: Vec<Polygon>,
    tee: Vec<Polygon>,
    bunker: Vec<Polygon>,
    green: Vec<Polygon>,
}
#[derive(Serialize)]
struct Layout {
    width: usize,
    height: usize,
    paths: Vec<Vec<Pt>>,
    layers: Layers,
}

// Match decimal rounding at two digits, including binary half-way cases.
fn centimeters(x: f64) -> f64 {
    format!("{x:.2}").parse().expect("finite decimal")
}
fn distance(a: Pt, b: Pt) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}
fn length(path: &[Pt]) -> f64 {
    path.windows(2).map(|p| distance(p[0], p[1])).sum()
}
fn along(path: &[Pt], mut d: f64) -> Pt {
    for pair in path.windows(2) {
        let n = distance(pair[0], pair[1]);
        if n > 0. && d < n {
            return std::array::from_fn(|j| pair[0][j] + (pair[1][j] - pair[0][j]) * (d / n));
        }
        d -= n;
    }
    path[path.len() - 1]
}

/// Start with the OSM start point. Add a representative point and the
/// nearest playable point for each tee box close to the target yardage.
fn adjust(context: &shapes::Context, paths: &mut [Vec<Pt>], tees: &[Polygon]) -> Result<()> {
    let inset = tees
        .iter()
        .map(|p| context.polygon(p)?.buffer(-0.6))
        .collect::<Result<Vec<_>>>()?;
    for (path, yards) in paths.iter_mut().zip(BLUE) {
        if path.len() < 2 {
            return Err("missing a numbered golf route".into());
        }
        let meters = f64::from(yards) * 0.9144;
        let goal = along(path, (length(path) - meters).max(0.));
        let target = context.point(goal)?;
        let cost = |p: Pt| {
            (distance(p, path[1]) + length(&path[1..]) - meters).abs() + 0.05 * distance(p, goal)
        };
        let mut best = path[0];
        for shape in &inset {
            if let Some(options) = shape.tee_options(&target)? {
                for p in options {
                    if cost(p) < cost(best) {
                        best = p;
                    }
                }
            }
        }
        path[0] = best.map(centimeters);
    }
    Ok(())
}

#[derive(Default)]
struct Map {
    index: HashMap<(Kind, u64), usize>,
    elements: Vec<Element>,
}
impl Map {
    fn extend(&mut self, extract: Extract) {
        for element in extract.elements {
            let key = (element.kind, element.id);
            if let Some(&i) = self.index.get(&key) {
                // The east response replaces duplicate objects, retaining
                // their original iteration order in the western response.
                self.elements[i] = element;
            } else {
                self.index.insert(key, self.elements.len());
                self.elements.push(element);
            }
        }
    }
    fn layout(&self, tile: &grid::Tile) -> Result<Layout> {
        let context = shapes::Context::new()?;
        let extent = context.polygon(&[vec![
            [WIDTH as f64, 0.],
            [WIDTH as f64, HEIGHT as f64],
            [0., HEIGHT as f64],
            [0., 0.],
        ]])?;
        let nodes = self
            .elements
            .iter()
            .filter(|e| e.kind == Kind::Node)
            .collect::<Vec<_>>();
        let lon_lat = nodes
            .iter()
            .map(|e| {
                Ok([
                    e.lon.ok_or("missing longitude")?,
                    e.lat.ok_or("missing latitude")?,
                ])
            })
            .collect::<Result<Vec<_>>>()?;
        let coords = nodes
            .iter()
            .map(|e| e.id)
            .zip(tile.project(&lon_lat)?)
            .collect::<HashMap<_, _>>();
        let points = |e: &Element| {
            e.nodes
                .iter()
                .map(|id| {
                    coords
                        .get(id)
                        .copied()
                        .ok_or_else(|| format!("missing node {id} in way {}", e.id).into())
                })
                .collect::<Result<Vec<_>>>()
        };
        let mut paths = vec![Vec::new(); BLUE.len()];
        let mut layers = Layers::default();
        for element in &self.elements {
            let Some(tag) = element.tags.get("golf") else {
                continue;
            };
            if tag == "hole" && element.tags.contains_key("dist:gold") {
                let number = element
                    .tags
                    .get("ref")
                    .ok_or("missing golf hole number")?
                    .parse::<usize>()?;
                if !(1..=BLUE.len()).contains(&number) {
                    return Err("invalid golf hole number".into());
                }
                paths[number - 1] = points(element)?;
                continue;
            }
            let layer = match tag.as_str() {
                "green;fairway" | "fairway" => &mut layers.fairway,
                "tee" => &mut layers.tee,
                "green" => &mut layers.green,
                "bunker" => &mut layers.bunker,
                _ => continue,
            };
            let shape = match element.kind {
                Kind::Node => continue,
                Kind::Way => context.polygon(&[points(element)?])?.buffer(0.)?,
                Kind::Relation => {
                    let rings = |role: &str| {
                        let lines = element
                            .members
                            .iter()
                            .filter(|m| m.role == role)
                            .filter_map(|m| self.index.get(&(Kind::Way, m.id)))
                            .map(|&k| points(&self.elements[k]))
                            .collect::<Result<Vec<_>>>()?;
                        context.rings(&lines)
                    };
                    rings("outer")?.difference(&rings("inner")?)?
                }
            };
            layer.extend(shape.clipped(&extent)?);
        }
        adjust(&context, &mut paths, &layers.tee)?;
        Ok(Layout {
            width: WIDTH,
            height: HEIGHT,
            paths,
            layers,
        })
    }
}
fn build(raw: &Path) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut map = Map::default();
    for file in ["map.json", "east.json"] {
        map.extend(serde_json::from_slice(&fs::read(raw.join(file))?)?);
    }
    let tile = grid::Tile::open(&raw.join("dem.tif"))?;
    let mut layout = serde_json::to_vec(&map.layout(&tile)?)?;
    layout.push(b'\n');
    let mut heights = GzBuilder::new()
        .filename("height")
        .mtime(0)
        .write(Vec::new(), Compression::best());
    heights.write_all(&tile.elevations()?)?;
    Ok((layout, heights.finish()?))
}
fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (raw, out) = match args.as_slice() {
        [] => (repo().join("private"), repo().join("course")),
        [raw, out] => (raw.into(), out.into()),
        _ => return Err("usage: prepare [RAW_DIR OUTPUT_DIR]".into()),
    };
    let (layout, compressed) = build(&raw)?;
    fs::create_dir_all(&out)?;
    for (name, bytes) in [("layout.json", layout), ("height.gz", compressed)] {
        let mut temp = tempfile::NamedTempFile::new_in(&out)?;
        temp.write_all(&bytes)?;
        temp.persist(out.join(name))?;
    }
    Ok(())
}
