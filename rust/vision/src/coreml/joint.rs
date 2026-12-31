//! Core ML export of the historical two-head camera study. The feature
//! tensor is shared, but the two heat maps keep independent weights.
use super::*;
use crate::joint;
const DIMS: [usize; 4] = [1, 6, 96, 96];

pub fn encode(model: &joint::Model) -> Result<Vec<u8>> {
    let _guard = tch::no_grad_guard();
    let mut graph = Network {
        vars: model.store.variables(),
        layers: msg(),
    };
    graph.input("pixels", DIMS[1]);
    let mut prev = "rgb".to_owned();
    for (i, stride) in [2, 2, 1, 1, 1].into_iter().enumerate() {
        let key = format!("encoded{i}");
        let conv = format!("conv{i}");
        graph.convolution(&prev, &conv, &format!("encoder.{i}"), stride, true)?;
        graph.silu(&conv, &key);
        prev = key;
    }
    for name in ["ball", "club"] {
        let conv = format!("{name}_conv");
        let key = format!("{name}_hidden");
        graph.convolution(&prev, &conv, &format!("{name}.0"), 1, true)?;
        graph.silu(&conv, &key);
        graph.convolution(&key, name, &format!("{name}.1"), 1, false)?;
    }
    graph.layer(&["ball", "club"], "result", 320, msg());
    Ok(wire::model("pixels", &DIMS, graph.layers))
}
#[cfg(not(target_os = "macos"))]
pub fn export_archived(_dir: &Path, _out: &Path) -> Result<f32> {
    Err("joint export requires the macOS Core ML runtime".into())
}
#[cfg(target_os = "macos")]
pub fn export_archived(dir: &Path, out: &Path) -> Result<f32> {
    let model = joint::Model::load(dir, Device::Cpu)?;
    let _guard = tch::no_grad_guard();
    let temp = tempfile::tempdir_in(out)?;
    let file = temp.path().join("joint.mlmodel");
    fs::write(&file, encode(&model)?)?;
    let exe = verifier(temp.path())?;
    tch::manual_seed(joint::SEED as i64);
    let shape = DIMS.map(|n| n as i64);
    let opts = (tch::Kind::Uint8, Device::Cpu);
    let mut peak = 0f32;
    for pixels in [
        Tensor::randint(256, shape, opts),
        Tensor::full(shape, 128, opts),
    ] {
        let reference = model.forward(&pixels, false)?;
        peak = peak.max(verify_prediction(
            &file, &exe, "pixels", &pixels, &reference, false,
        )?);
    }
    fs::hard_link(file, out.join("joint.bin"))?;
    Ok(peak)
}
#[test]
#[cfg(target_os = "macos")]
#[ignore = "archived training checkpoint and macOS native runtime"]
fn original_joint_export() -> Result<()> {
    let dir = std::path::PathBuf::from(std::env::var("LEAD_JOINT")?);
    let temp = tempfile::tempdir()?;
    let peak = export_archived(&dir, temp.path())?;
    eprintln!("joint export max abs error {peak}");
    assert!(temp.path().join("joint.bin").metadata()?.len() > 200_000);
    Ok(())
}
