//! Compile the same portable Swift contact and Codable audit targets as the
//! application. Neither tool can access private shots or model training labels.
use super::*;
use std::{
    io::Write,
    path::PathBuf,
    process::Stdio,
    sync::atomic::{AtomicUsize, Ordering},
};

pub(crate) struct Tools(PathBuf);
impl Drop for Tools {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn compile(c: &mut Command) -> Result<()> {
    if !c.current_dir(root()).status()?.success() {
        return Err("Swift contact audit build failed".into());
    }
    Ok(())
}
pub(crate) fn batch(c: &mut Command, data: Vec<u8>) -> Result<Vec<u8>> {
    let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let mut writer = child.stdin.take().ok_or("missing input pipe")?;
    let writes = std::thread::spawn(move || writer.write_all(&data));
    let out = child.wait_with_output()?;
    writes.join().map_err(|_| "failed sending measurements")??;
    if !out.status.success() {
        return Err("Swift audit failed".into());
    }
    Ok(out.stdout)
}

impl Tools {
    pub fn build() -> Result<Self> {
        Self::compile(&["SharedContact", "SharedImpactAudit"])
    }
    pub(crate) fn scratch() -> Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let mut options = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            options.mode(0o700);
        }
        let tools = loop {
            let path = std::env::temp_dir().join(format!(
                "shared-impact-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match options.create(&path) {
                Ok(()) => break Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        Ok(tools)
    }
    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    pub(crate) fn compile(targets: &[&str]) -> Result<Self> {
        let tools = Self::scratch()?;
        let work = &tools.0;
        // The replay includes FoamFlight for its delivery type. Its import of
        // JavaScriptCore needs the same portable module as the strike audit.
        let portable: &[&str] = if !cfg!(target_os = "linux") {
            &[]
        } else if targets.contains(&"HorizontalReplay") {
            &["simd", "JavaScriptCore"]
        } else {
            &["simd"]
        };
        for &module in portable {
            compile(
                Command::new("swiftc")
                    .args([
                        "-O",
                        "-parse-as-library",
                        "-module-name",
                        module,
                        "-emit-object",
                        "-emit-module",
                        "-emit-module-path",
                    ])
                    .arg(work.join(format!("{module}.swiftmodule")))
                    .arg(format!("iOS/Tools/portable/{module}.swift"))
                    .arg("-o")
                    .arg(work.join(format!("{module}.o"))),
            )?;
        }
        for &name in targets {
            let mut cmd = Command::new("swiftc");
            cmd.args([
                "-O",
                "-whole-module-optimization",
                "-num-threads",
                "2",
                "-j",
                "2",
            ]);
            if !portable.is_empty() {
                cmd.arg("-I").arg(work);
                for &module in portable {
                    cmd.arg(work.join(format!("{module}.o")));
                }
            }
            for stem in [
                "Ball",
                "Calibration",
                "Launch",
                "Spin",
                "HorizontalDelivery",
            ] {
                cmd.arg(format!("iOS/Core/{stem}.swift"));
            }
            if name == "SharedImpactAudit" {
                cmd.arg("iOS/Core/SharedImpact.swift");
            }
            if name == "HorizontalReplay" {
                cmd.args(["iOS/Core/FoamFlight.swift", "iOS/Core/StudySpin.swift"]);
            }
            compile(
                cmd.arg(format!("iOS/Tools/{name}.swift"))
                    .arg("-o")
                    .arg(work.join(name)),
            )?;
        }
        Ok(tools)
    }

    pub fn forward(&self, deliveries: &[(usize, [f64; 7])]) -> Result<Vec<[f64; 5]>> {
        self.forward_named(&CLUBS, deliveries)
    }
    pub(super) fn forward_named(
        &self,
        clubs: &[&str],
        deliveries: &[(usize, [f64; 7])],
    ) -> Result<Vec<[f64; 5]>> {
        let mut data = Vec::with_capacity(64 * deliveries.len());
        for &(club, values) in deliveries {
            if club >= clubs.len() {
                return Err("invalid contact club".into());
            }
            data.extend_from_slice(&(club as f64).to_ne_bytes());
            for value in values {
                data.extend_from_slice(&value.to_ne_bytes());
            }
        }
        let bytes = batch(Command::new(self.0.join("SharedContact")).args(clubs), data)?;
        if bytes.len() != 40 * deliveries.len() {
            return Err("incomplete Swift contact response".into());
        }
        Ok(bytes
            .as_chunks::<40>()
            .0
            .iter()
            .map(|b| {
                std::array::from_fn(|i| f64::from_ne_bytes(b[8 * i..8 * i + 8].try_into().unwrap()))
            })
            .collect())
    }

    pub(super) fn saved(&self, model: &Path, rows: &[Case]) -> Result<Vec<Value>> {
        let mut data = Vec::new();
        for r in rows {
            serde_json::to_writer(&mut data, &r.encoded())?;
            data.push(b'\n');
        }
        let bytes = batch(
            Command::new(self.0.join("SharedImpactAudit")).arg(model),
            data,
        )?;
        let out = std::str::from_utf8(&bytes)?
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<_>>>()?;
        if out.len() != rows.len() {
            return Err("incomplete Swift audit response".into());
        }
        Ok(out)
    }
}
