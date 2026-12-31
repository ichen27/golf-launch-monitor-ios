//! Run the unchanged Swift tracker on five luma planes. No reference data,
//! impact frames or post-impact frames enter the native process.
use super::*;
use std::{
    io::Write,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
pub fn build(binary: &Path, learned: bool) -> Result<()> {
    let mut c = Command::new("xcrun");
    c.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args([
            "swiftc",
            "-O",
            "-DCLUB_APPROACH_REPLAY",
            "iOS/Core/Calibration.swift",
            "iOS/Core/Ball.swift",
            "iOS/App/PortraitClubTrace.swift",
        ]);
    if learned {
        c.args([
            "iOS/App/PortraitClubHead.swift",
            "vision/portrait_club_replay.swift",
        ]);
    } else {
        c.arg("vision/club_approach.swift");
    }
    let dest = std::path::absolute(binary).map_err(error)?;
    if !c.arg("-o").arg(dest).status().map_err(error)?.success() {
        return Err("building native club replay failed".into());
    }
    Ok(())
}
pub struct Native {
    child: Child,
    input: Option<ChildStdin>,
    out: BufReader<ChildStdout>,
    learned: bool,
}
impl Native {
    pub fn open(binary: &Path, model: Option<&Path>) -> Result<Self> {
        let mut child = Command::new(binary)
            .args(model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(error)?;
        let input = child.stdin.take();
        let out = BufReader::new(child.stdout.take().ok_or("missing native stdout")?);
        Ok(Self {
            child,
            input,
            out,
            learned: model.is_some(),
        })
    }
    pub fn measure(&mut self, meta: &Value, frames: &[u8], short: bool) -> Result<Value> {
        let source_rows = if self.learned { 256 } else { 192 };
        if frames.len() != 5 * source_rows * 464 {
            return Err("invalid native burst".into());
        }
        let rows = if !self.learned || short {
            192
        } else {
            let n = 960usize.saturating_sub(index(&meta["offset"][1])?).min(256);
            if n < 192 {
                return Err("invalid camera offset".into());
            }
            n
        };
        let address = point(&meta["address"])?;
        let input = self.input.as_mut().ok_or("tracker closed")?;
        for d in [address.x, address.y, diameter(meta)?, rows as f64]
            .into_iter()
            .take(if self.learned { 4 } else { 3 })
        {
            input.write_all(&d.to_le_bytes()).map_err(error)?;
        }
        for frame in frames.chunks_exact(464 * source_rows) {
            input.write_all(&frame[..464 * rows]).map_err(error)?
        }
        input.flush().map_err(error)?;
        let mut line = String::new();
        self.out.read_line(&mut line).map_err(error)?;
        serde_json::from_str(&line).map_err(error)
    }
    pub fn finish(mut self) -> Result<()> {
        let mut input = self.input.take().ok_or("tracker closed")?;
        input
            .write_all(&[0; 32][..if self.learned { 32 } else { 24 }])
            .map_err(error)?;
        drop(input);
        if !self.child.wait().map_err(error)?.success() {
            return Err("club tracker failed".into());
        }
        Ok(())
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        self.input.take();
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
pub fn replay(
    binary: &Path,
    model: &Path,
    folder: &Path,
    ids: &[String],
    destination: &Path,
    short: bool,
) -> Result<()> {
    let parent = destination
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(error)?;
    let mut native = Native::open(binary, Some(model))?;
    let mut seen = BTreeSet::new();
    for key in ids {
        if key.is_empty() || key.contains('/') || !seen.insert(key) {
            return Err("invalid or repeated replay ID".into());
        }
        let (m, frames) = data::read_input(&folder.join(format!("{key}.json")))?;
        let r = native.measure(&m, &frames, short)?;
        let row = json!({"id":key,"m":m,"learned":r["learned"],"legacy":r["legacy"]});
        writeln!(tmp, "{row}").map_err(error)?;
    }
    native.finish()?;
    tmp.persist_noclobber(destination).map_err(error)?;
    Ok(())
}
