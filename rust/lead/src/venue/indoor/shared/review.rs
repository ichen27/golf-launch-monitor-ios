//! Offline-only room review. Supply evaluated static sets with a checked
//! shared rig. The optional render request is explicit and local to Kit.
use super::*;
use crate::{
    rtx::kit::Service,
    venue::{media::Frame, omni_stage::geometry::Layer},
};
use optics::{Pose, PAD};
use std::process::Command;
fn request(
    path: &Path,
    out: &Path,
    view: &str,
    tick: usize,
    [w, h]: [usize; 2],
    samples: usize,
) -> Result<Value> {
    let file = path.canonicalize()?;
    let url = file
        .to_str()
        .ok_or("invalid USD path")?
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"_/.~-".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect::<String>();
    Ok(json!({"usd_file":format!("file:{url}"),"render_settings":{
 "camera":format!("/{view}"),"range_type":0,"fps":240,"start_frame":tick,"end_frame":tick,"capture_every_nth_frames":1,
 "res_width":w,"res_height":h,"spp_per_iteration":samples,"path_trace_spp":samples,"ptmb_subframes_per_frame":1,
 "ptmb_fso":0.,"ptmb_fsc":0.,"output_folder":out.canonicalize()?,"file_name":"still","file_name_num_pattern":".####","file_type":".png",
 "save_alpha":false,"hdr_output":false,"overwrite_existing_frames":false},"render_start_delay":3,"bad_frame_size_threshold":0,"max_bad_frame_threshold":0}))
}
pub(in crate::venue) struct CameraFrame<'a> {
    pub(in crate::venue) view: &'a str,
    pub(in crate::venue) tick: usize,
    pub(in crate::venue) size: [usize; 2],
    pub(in crate::venue) samples: usize,
}
impl CameraFrame<'_> {
    pub(in crate::venue) fn capture(&self, kit: &Service, stage: &Path, file: &Path) -> Result<()> {
        let out = tempfile::tempdir_in(file.parent().ok_or("missing output parent")?)?;
        let params = request(
            stage,
            out.path(),
            self.view,
            self.tick,
            self.size,
            self.samples,
        )?;
        kit.run(&params)?;
        let images = fs::read_dir(out.path())?.collect::<std::io::Result<Vec<_>>>()?;
        let [image] = images.as_slice() else {
            return Err("expected one new rendered image".into());
        };
        if !image.file_type()?.is_file()
            || image.path().extension().is_none_or(|s| s != "png")
            || Frame::read(&image.path())?.size() != self.size
        {
            return Err("render output has wrong size or format".into());
        }
        fs::File::create_new(file)?.write_all(&fs::read(image.path())?)?;
        Ok(())
    }
}
pub fn shared_archived(
    root: &Path,
    out: &Path,
    views: &[&str],
    keys: &[usize],
    width: usize,
    samples: usize,
    port: u16,
) -> Result<()> {
    if !(128..=4096).contains(&width)
        || !width.is_multiple_of(16)
        || !(1..=1024).contains(&samples)
        || keys.is_empty()
        || keys.iter().any(|k| *k > 592)
        || views.is_empty()
        || views
            .iter()
            .any(|v| !["Behind", "Trail", "Lead"].contains(v))
    {
        return Err("invalid review dimensions, tick, or camera".into());
    }
    let info = check(root)?;
    let kit = Service::connect(port)?;
    fs::create_dir(out)?;
    for name in ROOMS {
        for &view in views {
            let h = width * 9 / 16;
            let size = if view == "Behind" {
                [h, width]
            } else {
                [width, h]
            };
            for &tick in keys {
                CameraFrame {
                    view,
                    tick,
                    size,
                    samples,
                }
                .capture(
                    &kit,
                    &root.join(format!("{name}.usda")),
                    &out.join(format!("{name}-{view}-{tick:03}.png")),
                )?;
            }
        }
    }
    save(
        &out.join("capture.json"),
        &json!({"sets":ROOMS,"views":views,"keys":keys,"width":width,"samples":samples,"rig_id":info["rig_id"]}),
    )
}
fn additions(style: &str) -> String {
    let mut l = Layer::default();
    if style == "cream" {
        l.paint("Linen", [0.9387, 0.8308, 0.7682], 0.91, 0.);
        l.paint("Sand", [0.6584, 0.5457, 0.4678], 0.88, 0.);
        l.cuboid("Edge", [0., 0.218, 0.003], [0.528, 0.964, 0.006], "Linen");
        l.cuboid("Cream", [0., 0.218, 0.008], [0.503, 0.939, 0.005], "Sand");
        for j in 0..8 {
            for i in 0..5 {
                l.cylinder(
                    &format!("Tuft{i}_{j}"),
                    0.0104,
                    0.0111,
                    0.016,
                    "Sand",
                    [-0.192 + 0.096 * i as f64, -0.191 + 0.111 * j as f64],
                );
            }
        }
    }
    if style == "wood" {
        l.paint("Rose", [0.41, 0.10, 0.15], 0.83, 0.);
        l.paint("Steel", [0.28, 0.31, 0.34], 0.24, 0.7);
        l.cylinder("Bottle", 0., 0.242, 0.04, "Steel", [0.76, 0.12]);
        l.cylinder("Cap", 0.242, 0.272, 0.027, "Steel", [0.76, 0.12]);
        l.cuboid("Throw", [1.3, 1.41, 0.41], [0.48, 0.62, 0.058], "Rose");
    }
    format!(
        "def Xform \"World\" {{\ndef Scope \"Looks\" {{\n{}}}\n{}\n}}\n",
        l.materials("/World"),
        l.world
    )
}
pub(super) fn room(pose: Pose, size: [usize; 2], visible: bool, dof: bool) -> Result<String> {
    let mut layer = format!(
        r#"#usda 1.0
(
 defaultPrim = "Room"
 metersPerUnit = 1
 upAxis = "Z"
)
def Xform "Room" (prepend references = @./Home/Set.usdc@</Set>) {{
 double3 xformOp:translate = (0,0,{PAD})
 uniform token[] xformOpOrder = ["xformOp:translate"]
 over "Objects" {{
"#
    );
    for name in [
        "Stance_pad",
        "green_edge",
        "green_pad",
        "Cotton_label",
        "Label_stripe",
    ] {
        if name == "Stance_pad" || pose.style != "green" {
            writeln!(
                layer,
                "over \"{name}\" {{\ntoken visibility = \"invisible\"\n}}"
            )?;
        }
    }
    layer.push_str("}\n");
    if !visible {
        let f = pose.focal;
        let gain = 2_f64.powf(-1.09 + (f % 6. - 2.) * 0.051);
        writeln!(layer,"over \"Lights\" {{\nover \"Ceiling_softbox\" {{\nfloat inputs:intensity = {}\n}}\nover \"Ceiling_softbox_001\" {{\nfloat inputs:intensity = {}\n}}\n}}",16100.*gain*(357.+(f%7.-3.)*10.)/357.,11025.*gain*(41.+(f%5.)*7.)/41.)?;
    }
    layer.push_str("}\n");
    layer.push_str(&additions(pose.style));
    if visible {
        writeln!(layer,"def \"Ball\" (prepend references = @./Ball.usdc@</Ball>) {{\ndouble3 xformOp:translate = (0,0,{})\nuniform token[] xformOpOrder = [\"xformOp:translate\"]\n}}",R+if pose.style=="wood"{0.}else{PAD})?;
    }
    let mut camera = pose.stage("Lens", size)?;
    if dof {
        camera = camera.replace(
            "float fStop = 0",
            &format!(
                "float fStop = 6.3\nfloat focusDistance = {}",
                pose.eye.distance(V::Z * (R + PAD))
            ),
        );
    }
    layer.push_str(&camera);
    Ok(layer)
}
pub enum Mode {
    Probe,
    Bank,
    Scene,
    Review,
}
/// This historical camera exercise is separate from a coupled shot replay.
pub fn room_archived(root: &Path, out: &Path, mode: Mode, port: u16) -> Result<()> {
    model(&root.join("Home"))?;
    let kit = Service::connect(port)?;
    fs::create_dir(out)?;
    let tmp = tempfile::tempdir_in(out)?;
    rig::copy_tree(&root.join("Home"), &tmp.path().join("Home"))?;
    fs::copy(root.join("Ball.usdc"), tmp.path().join("Ball.usdc"))?;
    let layer = tmp.path().join("Camera.usda");
    let draw =
        |pose: Pose, size: [usize; 2], visible: bool, count: usize, path: &Path| -> Result<()> {
            fs::write(
                &layer,
                room(pose, size, visible, matches!(mode, Mode::Review))?,
            )?;
            CameraFrame {
                view: "Lens",
                tick: 4,
                size,
                samples: count,
            }
            .capture(&kit, &layer, path)
        };
    let mut records = vec![];
    match mode {
        Mode::Bank | Mode::Probe => {
            let probe = matches!(mode, Mode::Probe);
            for (i, pose) in optics::trail().into_iter().enumerate() {
                let file = format!("trail-{i:02}.png");
                let mut row = pose.project([960, 540])?;
                draw(
                    pose,
                    [960, 540],
                    false,
                    if probe { 4 } else { 8 },
                    &out.join(&file),
                )?;
                row["file"] = json!(file);
                row["view"] = json!("trail");
                records.push(row);
                if probe {
                    break;
                }
            }
            save(&out.join("bank.json"), &json!(records))
        }
        Mode::Scene => {
            for (name, pose) in optics::stations(true) {
                let size = if name == "Behind" {
                    [810, 1440]
                } else {
                    [1440, 810]
                };
                let mut row = pose.project(size)?;
                let file = format!("{name}.png");
                draw(pose, size, true, 14, &out.join(&file))?;
                fs::copy(&layer, out.join(format!("{name}.usda")))?;
                row["file"] = json!(file);
                row["view"] = json!(name.to_lowercase());
                records.push(row);
            }
            fs::rename(tmp.path().join("Home"), out.join("Home"))?;
            fs::rename(tmp.path().join("Ball.usdc"), out.join("Ball.usdc"))?;
            save(&out.join("views.json"), &json!(records))
        }
        Mode::Review => {
            for i in 0..optics::FRAMES {
                let pose = optics::approach(i as f64 / (optics::FRAMES - 1) as f64)?;
                draw(
                    pose,
                    [832, 468],
                    true,
                    4,
                    &tmp.path().join(format!("{i:03}.png")),
                )?;
            }
            let status = Command::new("ffmpeg")
                .args(["-nostdin", "-loglevel", "error", "-framerate", "18", "-i"])
                .arg(tmp.path().join("%03d.png"))
                .args([
                    "-an",
                    "-c:v",
                    "libx264",
                    "-crf",
                    "15",
                    "-pix_fmt",
                    "yuv420p",
                    "-threads",
                    "2",
                    "-movflags",
                    "+faststart",
                ])
                .arg(out.join("Room.mp4"))
                .status()?;
            if !status.success() {
                return Err("failed to encode approach movie".into());
            }
            let file = tmp.path().join("poster.png");
            draw(optics::approach(1.)?, [1440, 810], true, 12, &file)?;
            crate::venue::media::poster(&out.join("Room.jpg"), &Frame::read(&file)?)?;
            Ok(())
        }
    }
}
