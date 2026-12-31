//! Inspect individual components before assembly. A receipt belongs to a
//! particular implementation, source map and pair of finish textures.
use super::{
    camera::{self, COUNT, STILLS},
    color, components, finishes,
    geometry::lattice,
    labels::Fonts,
    placement,
    preview::Scene,
    terrain::Ground,
    transform,
};
use crate::{repo, unreal, Result};
use glam::{DVec3 as V, Mat4};
use image::{imageops, Rgb, RgbImage};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

const UNITS: [&str; 12] = [
    "cypress", "pine", "willow", "fescue", "broom", "lupine", "ball", "marker", "stone", "flag",
    "pole", "cup",
];
pub(super) fn names() -> Vec<String> {
    UNITS
        .into_iter()
        .chain([
            "tee",
            "fairway",
            "first cut",
            "pond",
            "distant hills",
            "sky",
            "ocean",
        ])
        .map(str::to_owned)
        .chain((1..=5).map(|i| format!("green {i:02}")))
        .chain((1..=11).map(|i| format!("sand {i:02}")))
        .collect()
}
pub(super) fn signature(folder: &Path) -> Result<String> {
    let mut digest = Sha256::new();
    for path in [
        "mod.rs",
        "terrain.rs",
        "geometry.rs",
        "vegetation.rs",
        "placement.rs",
        "finishes.rs",
        "preview.rs",
        "preview/resources.rs",
        "preview/context.rs",
        "preview/look.vert",
        "review.rs",
    ] {
        digest.update(fs::read(repo().join("rust/course/src/cove").join(path))?);
    }
    for path in [
        "rust/lead/src/impact/contact/random.rs",
        "studies/cove/look.frag",
        "Unity/Assets/Resources/Cove.json",
        "Unity/Assets/Resources/LinksRange.bytes",
        "course/range/terrain.js",
        "Unity/Assets/CoastalKit/Generated/Textures/Ryegrass.png",
    ] {
        digest.update(fs::read(repo().join(path))?);
    }
    for key in ["Sky.jpg", "Ground.jpg"] {
        digest.update(fs::read(folder.join("finishes").join(key))?);
    }
    Ok(format!("{:x}", digest.finalize()))
}
pub(super) fn approved(folder: &Path) -> Result<()> {
    let report: Value = serde_json::from_slice(&fs::read(folder.join("review.json"))?)?;
    let accepted: Vec<String> = serde_json::from_value(report["accepted"].clone())?;
    if report["signature"] != signature(folder)?
        || accepted.len() != names().len()
        || accepted.into_iter().collect::<BTreeSet<_>>() != names().into_iter().collect()
    {
        return Err("Review both images of every piece before placing the course".into());
    }
    Ok(())
}
fn view(
    scene: &Scene,
    target: &Path,
    name: &str,
    j: usize,
    eye: V,
    aim: V,
    fov: f64,
) -> Result<()> {
    let pose = json!({"eye":eye.to_array(),"aim":aim.to_array(),"fov":fov});
    let img = scene.render(&pose, &[], 0., None)?;
    finishes::jpeg(&target.join(format!("{name}-{j}.jpg")), &img, 94, false)
}
pub fn inspect(out: &Path) -> Result<()> {
    let target = out.join("details");
    fs::create_dir_all(&target)?;
    let tex = out.join("finishes");
    if !tex.join("Ground.jpg").is_file() || !tex.join("Sky.jpg").is_file() {
        finishes::generate(&tex, 14)?;
    }
    let mut meshes = components()?;
    meshes.insert(
        "floor".into(),
        lattice(2, 2, |i, j| {
            (
                V::new(i as f64 * 20. - 10., 0., j as f64 * 20. - 10.),
                color("89977d"),
            )
        }),
    );
    let mut scene = Scene::new(&tex, &meshes, 560, 360)?;
    for slug in UNITS {
        let (lo, hi) = meshes[slug].bounds();
        let size = ((hi - lo).as_dvec3() * V::new(0.72, 1., 0.72)).max_element();
        let center = ((lo + hi) / 2.).as_dvec3();
        let foot = transform(
            -center.x / size,
            -(lo.y as f64) / size,
            -center.z / size,
            [1. / size; 3],
            0.,
        );
        scene.stage(
            &vec![
                (slug.into(), foot),
                ("floor".into(), transform(0., -0.002, 0., [1.; 3], 0.)),
            ],
            V::Y * 0.5,
            1.55,
        )?;
        for (j, mut dir) in [V::new(0.6, 0.46, -1.92), V::new(-1.69, 0.83, -0.94)]
            .into_iter()
            .enumerate()
        {
            let mut aim = V::Y * ((hi.y - lo.y) as f64 / (2. * size));
            if slug == "pole" && j == 1 {
                aim.y = 0.97;
                dir = V::new(0.15, 0.02, -0.11);
            }
            if slug == "cup" {
                dir = if j == 0 {
                    V::new(1., 1.95, -1.)
                } else {
                    V::new(0., 2.15, -0.32)
                };
            }
            view(&scene, &target, slug, j, aim + dir, aim, 38.)?;
        }
    }
    let g = Ground::load()?;
    let mut views = vec![
        (0., 0., 5.),
        (0., 220., 23.),
        (-42., 80., 15.),
        (38., 60., 34.),
        (0., 100., 260.),
        (0., 0., 200.),
        (0., 0., 80.),
    ];
    views.extend(g.spots.iter().map(|s| (s.x, s.z, s.w * 1.4)));
    views.extend(
        g.bunkers
            .iter()
            .map(|&[x, z, w, d, _]| (x, z, w.max(d) * 1.65)),
    );
    let titles = names();
    for (i, (x, z, r)) in views.into_iter().enumerate() {
        let name = &titles[UNITS.len() + i];
        let center = V::new(x, g.height(x, z).max(-9.), z);
        let visible: &[&str] = match name.as_str() {
            "pond" => &["ground", "water"],
            "distant hills" => &["hills"],
            "ocean" => &["ocean"],
            "sky" => &[],
            _ => &["ground"],
        };
        scene.stage(
            &visible
                .iter()
                .map(|&k| (k.to_owned(), Mat4::IDENTITY))
                .collect(),
            center,
            2.35 * r,
        )?;
        for (j, mut dir) in [V::new(-0.54, 0.94, -1.35), V::new(0.16, 1.98, -0.25)]
            .into_iter()
            .enumerate()
        {
            let mut aim = center;
            if i == 6 {
                aim = V::new(0., -11., 340.);
                dir = V::new(-0.66 * j as f64, 0.22 + 0.3 * j as f64, -1.63);
            }
            if matches!(i, 4 | 5) {
                aim = V::new(100. * j as f64, 40. + (i - 4) as f64 * 80., 340.);
                dir = V::new(-0.82 * j as f64, -0.17 - (i - 4) as f64 * 0.18, -1.28);
            }
            view(&scene, &target, name, j, aim + dir * r, aim, 49.)?;
        }
    }
    let fonts = Fonts::load()?;
    for (a, b, title) in [
        (0, 12, "specimens"),
        (12, 24, "surfaces"),
        (24, 35, "bunkers"),
    ] {
        let mut sheet = RgbImage::from_pixel(1240, 1368, Rgb([24, 37, 40]));
        for (k, name) in titles[a..b].iter().enumerate() {
            for j in 0..2 {
                let x = ((2 * k + j) % 4 * 310) as i32;
                let y = (k / 2 * 228) as i32;
                let small = image::open(target.join(format!("{name}-{j}.jpg")))?
                    .resize_exact(305, 196, imageops::FilterType::Lanczos3)
                    .into_rgb8();
                imageops::replace(&mut sheet, &small, x.into(), y.into());
                fonts.draw(
                    &mut sheet,
                    &format!("{}   {}", name.to_uppercase(), ["A", "B"][j]),
                    [x + 7, y + 210],
                    14,
                    0.,
                    [244, 235, 217],
                );
            }
        }
        finishes::jpeg(&out.join(format!("{title}.jpg")), &sheet, 92, false)?;
    }
    let report = json!({"signature":signature(out)?,"pieces":titles,"accepted":[]});
    fs::write(
        out.join("review.json"),
        serde_json::to_string_pretty(&report)? + "\n",
    )?;
    Ok(())
}
// The original samples were saved by a different math library. Keep the
// 1e-7 absolute tolerance of the published camera regression on all 268 poses.
pub(super) struct Tracks {
    pub frames: Vec<Value>,
    pub views: BTreeMap<String, Value>,
    pub balls: Vec<V>,
}
impl Tracks {
    pub fn load(root: &Path) -> Result<Self> {
        let read = |name: &str, count: usize| -> Result<Vec<Value>> {
            let v: Vec<Value> = serde_json::from_slice(&fs::read(root.join(name))?)?;
            let original: Vec<Value> =
                serde_json::from_slice(&fs::read(repo().join("studies/cove/media").join(name))?)?;
            if v.len() != count || original.len() != count {
                return Err(format!("Invalid Cove track length for {name}").into());
            }
            for (a, b) in v.iter().zip(original) {
                for key in ["eye", "aim", "ball"] {
                    if !camera::vector(&a[key])?.abs_diff_eq(camera::vector(&b[key])?, 1e-7) {
                        return Err(format!("Changed {name} {key}").into());
                    }
                }
                if (a["fov"].as_f64().ok_or("missing fov")?
                    - b["fov"].as_f64().ok_or("missing fov")?)
                .abs()
                    > 1e-7
                {
                    return Err("Changed Cove field of view".into());
                }
            }
            Ok(v)
        };
        let frames = read("frames.json", COUNT)?;
        let views = STILLS
            .map(str::to_owned)
            .into_iter()
            .zip(read("stills.json", STILLS.len())?)
            .collect();
        let balls = frames
            .iter()
            .map(|f| camera::vector(&f["ball"]))
            .collect::<Result<_>>()?;
        Ok(Self {
            frames,
            views,
            balls,
        })
    }
    pub fn pose(&self, stem: &str) -> Result<(&Value, &[V], Option<usize>)> {
        if let Ok(n) = stem.parse::<usize>() {
            let p = self.frames.get(n).ok_or("Cove frame outside clock")?;
            let end = (n + 1).min(camera::REST + 1);
            return Ok((p, &self.balls[camera::LAUNCH.min(end)..end], Some(n)));
        }
        Ok((self.views.get(stem).ok_or("Unknown Cove view")?, &[], None))
    }
}
pub fn assemble(out: &Path, tracks: &Path, action: &str) -> Result<()> {
    approved(out)?;
    let meshes = components()?;
    let instances = placement(&meshes)?;
    let track = Tracks::load(tracks)?;
    let finishes = out.join("finishes");
    if action == "export" {
        let folder = out.join("Cove");
        let stage = unreal::export(
            &folder,
            &meshes,
            &instances,
            &track.frames,
            &track.views,
            &finishes,
        )?;
        println!("{}", unreal::pack(&stage, &folder)?.display());
        return Ok(());
    }
    let indices = match action {
        "movie" => (0..COUNT).collect::<Vec<_>>(),
        "check" => vec![0, 50, 78, 112, 154, 180, 225, 260],
        _ => return Err("Expected check, movie or export".into()),
    };
    let mut scene = Scene::new(&finishes, &meshes, 1280, 720)?;
    scene.stage(&instances, V::Z * 160., 230.)?;
    for dir in ["study", "reference"] {
        fs::create_dir_all(out.join(dir))?;
    }
    for stem in STILLS
        .map(str::to_owned)
        .into_iter()
        .chain(indices.into_iter().map(|i| format!("{i:04}")))
    {
        let (pose, trail, n) = track.pose(&stem)?;
        let file = format!("{stem}.jpg");
        let plate = image::open(tracks.join(&file))?.into_rgb8();
        for (name, bg) in [("study", None), ("reference", Some(&plate))] {
            let img = scene.render(pose, trail, n.unwrap_or(0) as f32 / 24., bg)?;
            finishes::jpeg(&out.join(name).join(&file), &img, 97, true)?;
        }
    }
    Ok(())
}
