//! Read the two animated channels authored on /Equipment. Native usdcat
//! expands the checked binary crate without running package scripts.
use super::*;
use glam::DQuat;
use std::{process::Command, sync::Arc};

#[derive(Clone)]
pub(crate) struct Tool(Arc<Vec<(V, DQuat)>>);

pub(crate) fn usdcat(path: &Path, mask: Option<&str>) -> Result<String> {
    let mut command = Command::new("usdcat");
    if let Some(mask) = mask {
        command.args(["--flatten", "--mask", mask]);
    }
    let out = command
        .arg(path)
        .output()
        .map_err(|e| format!("usdcat: {e}"))?;
    let details = String::from_utf8_lossy(&out.stderr);
    if !out.status.success()
        || details.contains("Could not open")
        || details.contains("Unresolved reference")
    {
        return Err(format!("cannot compose {}: {details}", path.display()));
    }
    String::from_utf8(out.stdout).map_err(err)
}

pub(crate) fn channel<const N: usize>(src: &str, key: &str) -> Result<Vec<(f64, [f64; N])>> {
    let (_, samples) = src
        .split_once(&format!("xformOp:{key}.timeSamples = {{"))
        .ok_or_else(|| format!("missing {key} samples"))?;
    let (samples, _) = samples.split_once('}').ok_or("unterminated time samples")?;
    let mut track = vec![];
    for s in samples.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let (t, v) = s.split_once(':').ok_or("invalid sample")?;
        let tick: f64 = t.parse().map_err(err)?;
        let vector = v
            .trim()
            .trim_end_matches(',')
            .trim_start_matches('(')
            .trim_end_matches(')')
            .split(',')
            .map(|x| x.trim().parse::<f64>().map_err(err))
            .collect::<Result<Vec<_>>>()?;
        if !tick.is_finite()
            || vector.iter().any(|x| !x.is_finite())
            || track.last().is_some_and(|(t, _)| *t >= tick)
        {
            return Err("invalid sample values or clock".into());
        }
        track.push((tick, vector.try_into().map_err(|_| "bad sample dimension")?));
    }
    Ok(track)
}
impl Tool {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        let src = usdcat(path, None)?;
        Self::parse(&src)
    }
    pub(crate) fn parse(src: &str) -> Result<Self> {
        let (_, body) = src
            .split_once(r#"def Xform "Equipment""#)
            .ok_or("missing equipment")?;
        let p = channel::<3>(body, "translate")?;
        let q = channel::<4>(body, "orient")?;
        if p.len() != 593
            || q.len() != 593
            || !body.contains(r#"["xformOp:translate", "xformOp:orient"]"#)
        {
            return Err("unexpected equipment channels".into());
        }
        let mut track = vec![];
        for (i, ((t, xyz), (s, wxyz))) in p.into_iter().zip(q).enumerate() {
            // Orient is authored as quatf. Round the text back to its native precision.
            let [w, x, y, z] = wxyz.map(|v| v as f32 as f64);
            let rotation = DQuat::from_xyzw(x, y, z, w);
            if t != i as f64 || s != t || (rotation.length_squared() - 1.).abs() > 1e-5 {
                return Err("invalid equipment sample".into());
            }
            track.push((V::from_array(xyz), rotation));
        }
        Ok(Self(Arc::new(track)))
    }
    pub(crate) fn at(&self, tick: f64) -> Result<DMat4> {
        if !tick.is_finite() || !(0.0..=592.).contains(&tick) {
            return Err("time outside swing".into());
        }
        let i = tick as usize;
        let (p, a) = self.0[i];
        let (r, b) = self.0[(i + 1).min(592)];
        let f = tick.fract();
        let q = a.normalize().slerp(b.normalize(), f);
        Ok(DMat4::from_rotation_translation(q, p.lerp(r, f)))
    }
}
