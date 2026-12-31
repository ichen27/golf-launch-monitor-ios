//! Five normalized channels and five temporal residuals are combined in a
//! fixed 1×1 convolution before the six fitted conv/BN/ReLU layers.
use super::*;
use crate::club;
const DIMS: [usize; 4] = [1, 5, 88, 160];
fn kernel(
    graph: &mut Network,
    from: &str,
    to: &str,
    weights: &Tensor,
    bias: &Tensor,
    stride: usize,
) -> Result<()> {
    let (out, input, h, w) = weights.size4()?;
    if w != h || ![1, 3, 5].contains(&w) || bias.size() != [out] {
        return Err("invalid locator convolution".into());
    }
    let params = msg()
        .int(1, out as usize)
        .int(2, input as usize)
        .int(10, 1)
        .ints(20, &[w as usize; 2])
        .ints(30, &[stride; 2])
        .ints(40, &[1; 2])
        .message(50, border(w as usize / 2))
        .int(70, 1)
        .floats(90, &Network::values(weights)?)
        .floats(91, &Network::values(bias)?);
    graph.layer(&[from], to, 100, params);
    Ok(())
}
pub fn encode(model: &club::Model) -> Result<Vec<u8>> {
    let _guard = tch::no_grad_guard();
    let mut graph = Network {
        vars: model.store.variables(),
        layers: msg(),
    };
    let mut transforms = [0f32; 50];
    let mut offsets = [0f32; 10];
    for i in 0..5 {
        transforms[5 * i + i] = 1. / 80.;
        offsets[i] = -110. / 80.;
        for j in 0..5 {
            transforms[25 + 5 * i + j] = if i == j { 0.02 } else { -0.005 };
        }
    }
    kernel(
        &mut graph,
        "pixels",
        "features",
        &Tensor::from_slice(&transforms).view([10, 5, 1, 1]),
        &Tensor::from_slice(&offsets),
        1,
    )?;
    let mut prev = "features".to_string();
    for k in 0..6 {
        let bn = format!("layers.{}", 3 * k + 1);
        let gain = graph.get(&bn, "weight")? / (graph.get(&bn, "running_var")? + 1e-5).sqrt();
        let weights = graph.get(&format!("layers.{}", k * 3), "weight")? * gain.view([-1, 1, 1, 1]);
        let bias = graph.get(&bn, "bias")? - graph.get(&bn, "running_mean")? * gain;
        let conv = format!("conv{k}");
        let activation = format!("activation{k}");
        kernel(
            &mut graph,
            &prev,
            &conv,
            &weights,
            &bias,
            if k == 0 { 2 } else { 1 },
        )?;
        graph.relu(&conv, &activation);
        prev = activation;
    }
    graph.convolution(&prev, "result", "layers.18", 1, false)?;
    Ok(wire::model("pixels", &DIMS, graph.layers))
}
#[cfg(not(target_os = "macos"))]
pub fn export_archived(_: &Path, _: &Path) -> Result<f32> {
    Err("portrait locator export requires the macOS Core ML runtime".into())
}
#[cfg(target_os = "macos")]
pub fn export_archived(dir: &Path, out: &Path) -> Result<f32> {
    let net = club::Model::load(dir, Device::Cpu)?;
    let _guard = tch::no_grad_guard();
    let temp = tempfile::tempdir_in(out)?;
    let file = temp.path().join("locator.mlmodel");
    fs::write(&file, encode(&net)?)?;
    let exe = verifier(temp.path())?;
    tch::manual_seed(2741);
    let mut peak = 0f32;
    for pixels in [
        Tensor::randint(256, DIMS.map(|n| n as i64), (tch::Kind::Int64, Device::Cpu))
            .to_kind(tch::Kind::Uint8),
        Tensor::full(DIMS.map(|n| n as i64), 110, (tch::Kind::Uint8, Device::Cpu)),
    ] {
        let reference = net.forward(&pixels, false)?;
        peak = peak.max(verify_prediction(
            &file, &exe, "pixels", &pixels, &reference, false,
        )?);
    }
    fs::hard_link(file, out.join("PortraitClub.bin"))?;
    Ok(peak)
}
#[test]
fn native_locator_protocol() -> Result<()> {
    let model = club::Model::new(Device::Cpu);
    let out = encode(&model)?;
    assert!(out.windows(6).any(|part| part == b"pixels"));
    assert!(out.windows(6).any(|part| part == b"result"));
    assert!(out.len() > 200_000);
    Ok(())
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "private portrait checkpoints and macOS Core ML"]
fn archived_club_checkpoints() -> Result<()> {
    use lead::video_club::portrait::{data, replay};
    use std::path::PathBuf;
    let root = if let Some(folder) = std::env::var_os("LEAD_CLUB") {
        PathBuf::from(folder)
    } else {
        let path = PathBuf::from(std::env::var("LEAD_PACKAGE")?);
        path.ancestors()
            .nth(5)
            .ok_or("missing study archive")?
            .join("tmp/dimple-portrait-v4-1215/club-v5")
    };
    let work = tempfile::tempdir()?;
    let binary = work.path().join("replay");
    replay::build(&binary, true)?;
    let ids = data::input_ids(&root.join("phone"))?;
    tch::set_num_threads(2);
    for folder in ["cnn", "adapted/final"] {
        let model = root.join(folder);
        let out = tempfile::tempdir_in(work.path())?;
        let peak = export_archived(&model, out.path())?;
        eprintln!("locator {folder} peak native difference {peak}");
        let mut saved = replay::Native::open(&binary, Some(&model.join("PortraitClub.bin")))?;
        let mut new = replay::Native::open(&binary, Some(&out.path().join("PortraitClub.bin")))?;
        let mut tracks = 0;
        for id in &ids {
            let (meta, pixels) = data::read_input(&root.join("phone").join(format!("{id}.json")))?;
            let a = saved.measure(&meta, &pixels, false)?;
            let b = new.measure(&meta, &pixels, false)?;
            assert_eq!(a["legacy"], b["legacy"]);
            assert_eq!(a["learned"].is_null(), b["learned"].is_null());
            if !a["learned"].is_null() {
                tracks += 1;
                for i in 0..5 {
                    for d in ["x", "y"] {
                        let f = |v: &Value| v["learned"]["points"][i][d].as_f64().unwrap();
                        assert!((f(&a) - f(&b)).abs() < 0.002);
                    }
                }
            }
        }
        saved.finish()?;
        new.finish()?;
        assert!(tracks > 0);
        eprintln!("locator {folder} native tracks {tracks} of {}", ids.len());
    }
    Ok(())
}
