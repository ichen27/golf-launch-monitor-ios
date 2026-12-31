//! Read canonical USDA emitted by usdcat, including the macOS viewer tool.
//! Scope is deliberately limited to the Cove interchange contract.
use super::*;
use std::{collections::BTreeMap, process::Command};
pub(super) fn usdcat(path: &Path) -> Result<String> {
    let result = Command::new("usdcat")
        .arg("--flatten")
        .arg(path.canonicalize()?)
        .output()?;
    if !result.status.success()
        || String::from_utf8_lossy(&result.stderr).contains("Could not open asset")
    {
        return Err(format!("usdcat failed: {}", String::from_utf8_lossy(&result.stderr)).into());
    }
    Ok(String::from_utf8(result.stdout)?)
}
pub(super) fn compile(src: &Path, dst: &Path) -> Result<()> {
    let status = Command::new("usdcat")
        .arg(src.canonicalize()?)
        .arg("-o")
        .arg(dst)
        .status()?;
    if !status.success() {
        return Err("USD component conversion failed".into());
    }
    Ok(())
}
pub(super) fn numbers<T: std::str::FromStr>(s: &str) -> Result<Vec<T>> {
    s.trim_end_matches(" (")
        .split(|c: char| c.is_ascii_whitespace() || ",()[]".contains(c))
        .filter(|x| !x.is_empty())
        .map(|x| {
            x.parse()
                .map_err(|_| format!("invalid numeric value {x}").into())
        })
        .collect()
}
pub(super) fn fixed<const N: usize>(s: &str) -> Result<[f64; N]> {
    numbers::<f64>(s)?
        .try_into()
        .map_err(|_| format!("expected {N} coordinates").into())
}
#[derive(Default)]
pub(super) struct Prim<'a> {
    pub path: String,
    pub kind: &'a str,
    props: BTreeMap<&'a str, &'a str>,
}
impl<'a> Prim<'a> {
    pub fn geometry(&self) -> Result<String> {
        let root = if let Some(reference) = self.props.get("references") {
            reference
                .strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .ok_or("unexpected external reference in flattened layer")?
        } else {
            &self.path
        };
        Ok(format!("{root}/Geometry"))
    }
    pub fn get(&self, key: &str) -> Result<&'a str> {
        self.props
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing {key} on {}", self.path).into())
    }
    pub fn samples<const N: usize>(&self, key: &str) -> Result<Vec<[f64; N]>> {
        self.get(key)?
            .lines()
            .filter(|row| !row.trim().is_empty())
            .enumerate()
            .map(|(i, row)| {
                let (t, value) = row.split_once(':').ok_or("expected a time sample")?;
                if t.trim().parse::<usize>()? != i {
                    return Err("missing sample time".into());
                }
                fixed(value)
            })
            .collect()
    }
    pub fn tuples<const N: usize>(&self, key: &str) -> Result<Vec<[f32; N]>> {
        let data = numbers::<f32>(self.get(key)?)?;
        let (values, extra) = data.as_chunks::<N>();
        if !extra.is_empty() || values.is_empty() || data.iter().any(|x| !x.is_finite()) {
            return Err(format!("invalid {key} on {}", self.path).into());
        }
        Ok(values.to_vec())
    }
}
pub(super) struct Layer<'a> {
    pub prims: Vec<Prim<'a>>,
    pub global: Prim<'a>,
}
impl<'a> Layer<'a> {
    pub fn open(src: &'a str) -> Result<Self> {
        let mut global = Prim::default();
        let mut prims: Vec<Prim<'a>> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut rest = src;
        while let Some((line, after)) = rest.split_once('\n') {
            rest = after;
            let s = line.trim_start();
            // USD preserves instanceable designs as unnamed-type overrides
            // when flattening. The instances reference those shared prims.
            if let Some(def) = s.strip_prefix("def ").or_else(|| s.strip_prefix("over ")) {
                let depth = (line.len() - s.len()) / 4;
                if depth > stack.len() {
                    return Err("missing prim parent".into());
                }
                stack.truncate(depth);
                let mut fields = def.split('"');
                let kind = fields.next().unwrap().trim();
                let name = fields.next().ok_or("missing prim name")?;
                let parent = stack.last().map_or("", |i| prims[*i].path.as_str());
                let path = format!("{parent}/{name}");
                stack.push(prims.len());
                prims.push(Prim {
                    kind,
                    path,
                    ..Default::default()
                });
            } else if let Some((k, v)) = s.split_once(" = ") {
                let key = k
                    .split_whitespace()
                    .next_back()
                    .ok_or("missing attribute")?;
                let val = if v == "{" && key.ends_with(".timeSamples") {
                    let (data, end) = rest.split_once('}').ok_or("unterminated samples")?;
                    rest = end;
                    data
                } else {
                    v
                };
                prims
                    .last_mut()
                    .unwrap_or(&mut global)
                    .props
                    .insert(key, val);
            }
        }
        if global.get("upAxis")? != "\"Z\"" || global.get("metersPerUnit")?.parse::<f64>()? != 0.01
        {
            return Err("expected a Z-up stage measured in centimetres".into());
        }
        Ok(Self { prims, global })
    }
    pub fn find(&self, path: &str) -> Result<&Prim<'a>> {
        self.prims
            .iter()
            .find(|p| p.path == path)
            .ok_or_else(|| format!("missing {path}").into())
    }
}
