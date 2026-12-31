//! Fixed twelve-frame track export for the retired club lab.
//! TCN flattens channels first. Attention flattens time first.
use super::{msg, wire, Network};
use crate::{
    delivery::{Head, Model},
    Result,
};
use std::path::Path;
impl Network {
    fn temporal_conv(&mut self, from: &str, name: &str, prefix: &str, d: usize) -> Result<()> {
        let kernel = self.get(prefix, "weight")?;
        let bias = self.get(prefix, "bias")?;
        let (output, input, w) = kernel.size3()?;
        if w != 3 || bias.size() != [output] {
            return Err("Invalid temporal kernel".into());
        }
        let pad = msg().message(
            1,
            msg()
                .message(10, msg())
                .message(10, msg().int(1, d).int(2, d)),
        );
        let params = msg()
            .int(1, output as usize)
            .int(2, input as usize)
            .int(10, 1)
            .ints(20, &[1, 3])
            .ints(30, &[1; 2])
            .ints(40, &[1, d])
            .message(50, pad)
            .int(70, 1)
            .floats(90, &Self::values(kernel)?)
            .floats(91, &Self::values(bias)?);
        let conv = format!("{name}_conv");
        self.layer(&[from], &conv, 100, params);
        self.relu(&conv, name);
        Ok(())
    }
    fn project(&mut self, from: &str, to: &str, prefix: &str) -> Result<()> {
        let w = self.get(prefix, "weight")?;
        let b = self.get(prefix, "bias")?;
        let (output, input) = w.size2()?;
        if b.size() != [output] {
            return Err("Invalid projection".into());
        }
        let params = msg()
            .int(5, input as usize)
            .int(6, output as usize)
            .int(7, 1)
            .floats(8, &Self::values(w)?)
            .floats(9, &Self::values(b)?);
        self.layer(&[from], to, 1045, params);
        Ok(())
    }
    fn attention(&mut self) -> Result<()> {
        self.layer(&["stem"], "channels", 1140, msg().ints(1, &[1, 32, 12]));
        self.layer(&["channels"], "tokens", 985, msg().ints(1, &[0, 2, 1]));
        for name in ["q", "k", "v"] {
            self.project("tokens", name, name)?;
        }
        self.layer(&["q", "k"], "dot", 1045, msg().int(2, 1));
        self.layer(
            &["dot"],
            "logits",
            130,
            msg().message(5, msg().float(1, 1. / 32_f32.sqrt())),
        );
        self.layer(&["logits"], "prob", 950, msg().int(1, 2));
        self.layer(&["prob", "v"], "attn", 1045, msg());
        self.layer(&["tokens", "attn"], "residual", 880, msg());
        self.project("residual", "ff0", "ff.0")?;
        self.relu("ff0", "hidden");
        self.project("hidden", "ff2", "ff.2")?;
        self.layer(&["residual", "ff2"], "features", 880, msg());
        Ok(())
    }
}
pub fn encode(model: &Model) -> Result<Vec<u8>> {
    let _guard = tch::no_grad_guard();
    let mut g = Network {
        vars: model.store.variables(),
        layers: msg(),
    };
    g.layer(&["track"], "transposed", 985, msg().ints(1, &[0, 2, 1]));
    g.layer(
        &["transposed"],
        "sequence",
        1140,
        msg().ints(1, &[1, 9, 1, 12]),
    );
    g.temporal_conv("sequence", "stem", "stem.0", 1)?;
    match model.kind {
        Head::Tcn => {
            g.temporal_conv("stem", "first", "context.0", 2)?;
            g.temporal_conv("first", "second", "context.2", 4)?;
            g.layer(&["stem", "second"], "features", 880, msg());
        }
        Head::Transformer => g.attention()?,
    }
    g.layer(&["features"], "flat", 1140, msg().ints(1, &[1, 384]));
    g.project("flat", "head", "head.1")?;
    g.relu("head", "active");
    g.project("active", "raw", "head.3")?;
    for (name, j) in [("mean", 0), ("rho", 3)] {
        g.layer(
            &["raw"],
            name,
            995,
            msg()
                .ints(1, &[0, j])
                .ints(2, &[0, 0])
                .ints(3, &[1, j + 3])
                .ints(4, &[0, 0])
                .ints(5, &[1, 1]),
        );
    }
    g.layer(&["rho"], "positive", 130, msg().message(70, msg()));
    g.layer(
        &["positive"],
        "deviation",
        130,
        msg().message(5, msg().float(1, 1.).float(2, 0.02)),
    );
    g.layer(&["mean", "deviation"], "delivery", 980, msg().int(1, 1));
    Ok(wire::model_output(
        "track",
        &[1, 12, 9],
        "delivery",
        g.layers,
    ))
}
#[cfg(target_os = "macos")]
fn check(model: &Model, file: &Path, exe: &Path) -> Result<f32> {
    let input = crate::delivery::Panel::data(12, 74501)?.input();
    let expected = model.predict(&input)?;
    let mut max = 0_f32;
    for i in 0..12 {
        max = max.max(super::verify_prediction(
            file,
            exe,
            "track",
            &input.get(i),
            &expected.get(i),
            false,
        )?);
    }
    Ok(max)
}
#[cfg(target_os = "macos")]
pub fn export_archived(dir: &Path, out: &Path) -> Result<f32> {
    let model = Model::selected(dir)?;
    let temp = tempfile::tempdir_in(out)?;
    let file = temp.path().join("delivery.mlmodel");
    std::fs::write(&file, encode(&model)?)?;
    let peak = check(&model, &file, &super::verifier(temp.path())?)?;
    std::fs::hard_link(file, out.join("Delivery.bin"))?;
    Ok(peak)
}
#[cfg(not(target_os = "macos"))]
pub fn export_archived(_: &Path, _: &Path) -> Result<f32> {
    Err("Delivery parity checks require the macOS Core ML runtime".into())
}
#[test]
fn selected_network_layouts() -> Result<()> {
    for kind in [Head::Tcn, Head::Transformer] {
        let bytes = encode(&Model::new(kind))?;
        assert!(bytes.len() > 100_000);
        assert!(bytes.windows(8).any(|v| v == b"delivery"));
    }
    Ok(())
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "original delivery networks, native Core ML compiler"]
fn original_checkpoints() -> Result<()> {
    tch::set_num_threads(1);
    let dir = std::path::PathBuf::from(std::env::var("LEAD_CLUB_LAB")?);
    let temp = tempfile::tempdir()?;
    let exe = super::verifier(temp.path())?;
    for kind in [Head::Tcn, Head::Transformer] {
        let m = Model::load_file(&dir.join(format!("{}.pt", kind.name())), kind)?;
        let file = temp.path().join(format!("{}.mlmodel", kind.name()));
        std::fs::write(&file, encode(&m)?)?;
        eprintln!("{} peak {}", kind.name(), check(&m, &file, &exe)?);
    }
    let old = temp.path().join("original.mlmodel");
    std::fs::copy(dir.join("Delivery.bin"), &old)?;
    eprintln!(
        "archived peak {}",
        check(&Model::selected(&dir)?, &old, &exe)?
    );
    Ok(())
}
