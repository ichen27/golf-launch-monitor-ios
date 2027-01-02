//! Prepare the paired 1× Lead box study without renting a GPU.
//!
//! From the repository root, supply the reviewed NativeSweep package, the
//! template collection, the native Main collection and a new output directory.
//! Both collections have a collection.json and a scenes/ subdirectory.
//!
//! ```sh
//! cargo run --locked --manifest-path rust/lead/Cargo.toml --example prepare_rtx -- \
//!   "$PACKAGE" "$TEMPLATES" "$MAIN_COLLECTION" "$OUT"
//! ```
//!
//! Render only rtx/ with /World/Lead at 1920×1080, frames 312–348 inclusive
//! at 240 Hz. Use cases.json to replay the matching NV12 files. Keep the
//! scoring data in guides/ and manifest.jsonl separate from the detector.
//! The Bay and Home variants reuse p's motion for a background comparison.
use glam::DVec3;
use lead::{
    camera::{number, xyz, Camera},
    camera_main::{self, HEIGHT, WIDTH},
    launch::RADIUS,
    venue::check::{checked_plan, Collection},
};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
mod pack;
// Reuse the mesh whose radius and topology are tested by the mount study.
#[path = "../../src/studies/mounts/mesh.rs"]
mod mesh;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// Downward pitch, roll, optical distance in cm and address x/y as percentages.
// Include short-flight and distant addresses even when they cannot be scored.
const POSES: [[i32; 5]; 18] = [
    [42, 3, 155, 34, 61],
    [50, 0, 155, 34, 61],
    [50, 0, 155, 24, 48],
    [50, 0, 155, 24, 68],
    [50, 0, 155, 39, 48],
    [50, 0, 155, 39, 68],
    [50, 0, 155, 20, 58],
    [50, 0, 155, 43, 58],
    [50, 0, 155, 30, 40],
    [50, 0, 155, 30, 74],
    [42, -3, 165, 24, 48],
    [42, 3, 165, 24, 68],
    [42, 3, 170, 39, 48],
    [42, -3, 155, 43, 68],
    [38, 3, 155, 30, 58],
    [47, -5, 165, 34, 58],
    [55, 0, 125, 47, 58],
    [50, 0, 205, 30, 78],
];

struct Scene {
    id: &'static str,
    motion: &'static str,
    venue: &'static str,
    group: String,
    source: Value,
    instant: Value,
    trajectory: Value,
    stage: String,
    template: String,
}

struct View {
    camera: Value,
    size_px: f64,
    room: f64,
    horizontal: f64,
    vertical: f64,
    distance_cm: i32,
}

fn view([tilt, roll, distance, x, y]: [i32; 5]) -> Result<View> {
    let f = camera_main::main_focal();
    let (s, c) = f64::from(tilt).to_radians().sin_cos();
    let (sr, cr) = f64::from(roll).to_radians().sin_cos();
    let right = DVec3::new(cr, -sr * s, sr * c);
    let up = DVec3::new(-sr, -cr * s, cr * c);
    let forward = DVec3::new(0., -c, -s);
    let horizontal = f64::from(x) / 100.;
    let vertical = f64::from(y) / 100.;
    // Trace the desired pixel back from the sphere center. USD and the
    // reference projections must use the very same physical camera.
    let ray = forward
        - right * ((0.5 - horizontal) * WIDTH as f64 / f)
        - up * ((vertical - 0.5) * HEIGHT as f64 / f);
    let center = DVec3::Z * RADIUS;
    let eye = center - ray * (f64::from(distance) / 100. / ray.length());
    let camera = json!({
        "view":"lead","landscape":true,"lens":"main","profile":camera_main::PROFILE,
        "sensor_size":[WIDTH,HEIGHT],"width":WIDTH,"height":HEIGHT,"clock_hz":240,
        "cx":959.5,"cy":539.5,"focal":f,"horizontal_fov_deg":camera_main::MAIN_FOV,
        "eye":eye.to_array(),"matrix":[right.to_array(),up.to_array(),forward.to_array()],
        "pitch_deg":tilt,"roll_deg":roll,
        "mount":format!("t{tilt}-r{roll}-d{distance}-x{x}-y{y}"),
        "world_axes":["forward_m","right_m","up_m"],"projection":"rectilinear",
        "residual_distortion_measured":false
    });
    let address = Camera::new(&camera)?.project(center.to_array());
    // Match the area-equivalent off-axis diameter used by LeadMount.
    let size_px = address[2] * ray.length_squared().powf(0.25);
    let room = (WIDTH as f64 - 0.5 - address[0]) / size_px;
    Ok(View {
        camera,
        size_px,
        room,
        horizontal,
        vertical,
        distance_cm: distance,
    })
}

fn project(camera: &Value, instant: &Value) -> Result<Vec<Value>> {
    let lens = Camera::new(camera)?;
    let frames = instant["frames"]
        .as_array()
        .ok_or("missing exposure samples")?;
    if frames.len() != 37 || xyz(&frames[0]["ball_m"])? != DVec3::Z * RADIUS {
        return Err("expected 37 samples starting with a ball on the mat".into());
    }
    let inside = |p: [f64; 3]| {
        (-0.5..WIDTH as f64 - 0.5).contains(&p[0]) && (-0.5..HEIGHT as f64 - 0.5).contains(&p[1])
    };
    let mut labels = Vec::with_capacity(37);
    for (i, frame) in frames.iter().enumerate() {
        let tick = i as i32 - 12;
        if frame["tick"] != tick
            || number(&frame["readout_s"])? != 0.
            || (number(&frame["time_s"])? - f64::from(tick) / 240.).abs() > 1e-9
        {
            return Err("instantaneous source is off the 240 Hz clock".into());
        }
        let ball = lens.project(xyz(&frame["ball_m"])?.to_array());
        let head = lens.project(xyz(&frame["club_m"])?.to_array());
        labels.push(json!({
            "tick":tick, "ball_px":ball, "ball_in_frame":inside(ball),
            "club_px":&head[..2], "club_in_frame":inside(head)
        }));
    }
    Ok(labels)
}

// Construct replay inputs explicitly so targets, poses in world space,
// exposure timing relative to contact and reference values stay private.
fn input(id: &str, camera: &Value) -> Value {
    json!({
        "id":id, "file":format!("{id}.nv12"), "format":"nv12",
        "pitch_deg":camera["pitch_deg"], "roll_deg":camera["roll_deg"],
        "focal":camera["focal"], "horizontal_fov_deg":camera["horizontal_fov_deg"]
    })
}

fn record(id: &str, shot: &Scene, venue: &str, view: &View) -> Result<Value> {
    let launch = &shot.source["club"]["separation_mph_deg_deg_rpm_deg"];
    let club = &shot.source["club"]["delivery"];
    let trace = &shot.trajectory;
    let original = venue == shot.venue;
    let frames = project(&view.camera, &shot.instant)?;
    Ok(json!({
        "id":id,"usd":format!("{id}.usda"),"clip_id":shot.id,
        "split":shot.source["split"],"source_group":shot.group,"motion":shot.motion,
        "venue":venue,"source_venue":shot.venue,"background_swap":!original,
        "camera":view.camera,"velocity":trace["velocities_mps"][0],"frames":frames,
        "readout_s":0.,"tee_mm":0,
        "speed_mph":launch[0],"elevation_deg":launch[1],"direction_deg":launch[2],
        "spin_rpm":launch[3],"spin_axis_deg":launch[4],
        "club_mph":club["club_mph"],"path_deg":club["path_deg"],"attack_deg":club["attack_deg"],
        "face_deg":club["face_deg"],"toe_mm":club["toe_mm"],"high_mm":club["high_mm"],
        "carry_yd":original.then_some(&trace["summary"]["carry_yd"]),
        "landing_m":original.then_some(&trace["summary"]["landing_m"]),
        "address_x":view.horizontal,"address_y":view.vertical,"distance_cm":view.distance_cm,
        "diameter_px":view.size_px,"room_diameters":view.room,
        "impact_frame":324,"first_frame":312,"last_frame":348,
    }))
}

fn run(package: &Path, templates: &Path, collection: &Path, out: &Path) -> Result<()> {
    if out.try_exists()? {
        return Err("select a new output directory".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    for source in [package, templates, collection] {
        if parent.starts_with(source.canonicalize()?) {
            return Err("keep the output outside each input collection".into());
        }
    }
    checked_plan(package, Collection::Sweep)?;
    let sources = pack::sources(collection, templates)?;
    let views = POSES.map(view).into_iter().collect::<Result<Vec<_>>>()?;
    fs::create_dir(out)?;
    let stages = out.join("rtx");
    let guides = out.join("guides");
    fs::create_dir(&stages)?;
    fs::create_dir(&guides)?;
    fs::write(
        stages.join("fine.usda"),
        format!(
            "#usda 1.0\nover \"World\" {{\n{}}}\n",
            mesh::calibration_mesh()
        ),
    )?;
    let mut manifest = fs::File::create_new(out.join("manifest.jsonl"))?;
    let mut inputs = vec![];
    for (prefix, shot, venue) in [
        ("p", &sources[0], "Fairway"),
        ("q", &sources[1], "Range"),
        ("r", &sources[2], "Fairway"),
        ("s", &sources[0], "Bay"),
        ("t", &sources[0], "Home"),
    ] {
        let origin = xyz(&shot.source["club"]["tool_origin_usd_m"])?;
        let base = pack::bundle(package, &stages, shot, venue)?;
        for (i, view) in views.iter().enumerate() {
            let id = format!("{prefix}{i:02}");
            let camera = camera_main::usd(&view.camera, origin)?;
            pack::stage(&stages, &id, &base, &camera)?;
            let label = record(&id, shot, venue, view)?;
            writeln!(manifest, "{label}")?;
            fs::write(
                guides.join(format!("{id}.json")),
                serde_json::to_vec(&label)?,
            )?;
            inputs.push(input(&id, &view.camera));
        }
    }
    fs::write(out.join("cases.json"), serde_json::to_vec_pretty(&inputs)?)?;
    eprintln!(
        "{} stages, 3 delivery groups, 4 venues. Render only rtx/.",
        inputs.len()
    );
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [package, templates, collection, out] = args.as_slice() else {
        return Err("usage: prepare_rtx PACKAGE TEMPLATES MAIN_COLLECTION NEW_OUTPUT".into());
    };
    run(package, templates, collection, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_view_projects_the_requested_address() {
        for pose in POSES {
            let shot = view(pose).unwrap();
            let camera = Camera::new(&shot.camera).unwrap();
            let p = camera.project([0., 0., RADIUS]);
            assert!((p[0] + 0.5 - shot.horizontal * 1920.).abs() < 1e-8);
            assert!((p[1] + 0.5 - shot.vertical * 1080.).abs() < 1e-8);
        }
        assert!(view(POSES[12]).unwrap().room > 31.5);
        assert!(view(POSES[13]).unwrap().room < 31.5);
    }

    #[test]
    fn input_has_only_id_format_and_camera_measurements() {
        let probe = view(POSES[0]).unwrap();
        assert_eq!(
            input("p00", &probe.camera),
            json!({
                "id":"p00","file":"p00.nv12","format":"nv12","pitch_deg":42,"roll_deg":3,
                "focal":camera_main::main_focal(),"horizontal_fov_deg":camera_main::MAIN_FOV
            })
        );
    }
    #[test]
    fn refuses_existing_output_directory() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let err = run(path, path, path, path).unwrap_err();
        assert!(err.to_string().contains("new output"));
    }
}
