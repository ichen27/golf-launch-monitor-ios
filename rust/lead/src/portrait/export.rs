use super::*;
use crate::spin_evidence::dual;
const HEADS: [&str; 12] = [
    "target0",
    "target1",
    "target2",
    "target3",
    "target4",
    "target5",
    "target6",
    "target7",
    "target8",
    "target9",
    "contactRate",
    "contactAxis",
];

/// Each preorder tree ends at the next root. A branch consumes a threshold
/// and two child offsets; a leaf carries either one value or an axis pair.
pub fn forest(nodes: &[Vec<f64>], roots: &[i64], inputs: usize, axis: bool) -> Result<Vec<u8>> {
    let width = if axis { 6 } else { 5 };
    if !(1..=4096).contains(&roots.len())
        || roots[0] != 0
        || roots.windows(2).any(|r| r[1] <= r[0])
        || nodes.len() > i32::MAX as usize
        || *roots.last().unwrap() >= nodes.len() as i64
        || nodes
            .iter()
            .any(|row| row.len() != width || row.iter().any(|v| !v.is_finite()))
    {
        return Err("invalid portrait forest".into());
    }
    let mut out = Vec::new();
    out.extend((roots.len() as u32).to_le_bytes());
    out.extend((nodes.len() as u32).to_le_bytes());
    for &root in roots {
        out.extend((root as i32).to_le_bytes());
    }
    let mut tree = 0;
    for (index, node) in nodes.iter().enumerate() {
        if roots.get(tree + 1) == Some(&(index as i64)) {
            tree += 1;
        }
        let end = roots.get(tree + 1).copied().unwrap_or(nodes.len() as i64);
        let (feature, right, value) = if node[0] >= 0. {
            if node[0] >= inputs as f64
                || node[0].fract() != 0.
                || node[2] != (index + 1) as f64
                || node[3] <= node[2]
                || node[3] >= end as f64
                || node[3].fract() != 0.
            {
                return Err("invalid portrait split".into());
            }
            (node[0] as i32, node[3] as i32, node[1])
        } else {
            (-1, 0, node[4])
        };
        out.extend(feature.to_le_bytes());
        out.extend(right.to_le_bytes());
        out.extend(value.to_le_bytes());
        if axis {
            out.extend(node[5].to_le_bytes());
        }
    }
    Ok(out)
}
pub fn solver(dir: &Path) -> Result<Vec<u8>> {
    let (mut data, blend, _) = dual::load_frozen(dir, "portrait")?;
    let mut out = MAGIC.to_vec();
    for x in blend {
        out.extend(x.to_le_bytes());
    }
    let specs = clubs();
    out.extend((specs.len() as u32).to_le_bytes());
    for (label, [loft, _, length, mass]) in specs {
        if label.len() > 8 {
            return Err("club name too long".into());
        }
        let mut name = [0; 8];
        name[..label.len()].copy_from_slice(label.as_bytes());
        out.extend(name);
        for x in [loft, length, mass] {
            out.extend(x.to_le_bytes());
        }
    }
    for (i, key) in HEADS.iter().enumerate() {
        let n = if (3..10).contains(&i) { 99 } else { 19 };
        let nodes = data.matrix(&format!("{key}Nodes"))?;
        let roots = data.integers(&format!("{key}Roots"))?;
        out.extend(forest(&nodes, &roots, n, i == 11)?);
    }
    Ok(out)
}
pub fn export(dir: &Path, destination: &Path) -> Result<()> {
    let data = solver(dir)?;
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    fs::write(destination, data).map_err(err)
}
