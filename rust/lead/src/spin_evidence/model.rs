//! Use a common pair of spin vector components across the axis wrap.
use super::{Inputs, Pair, Result};
use crate::impact::contact::forest::spin_forest;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subset {
    Launch,
    Motion,
    Strike,
    Face,
    Full,
}

impl Subset {
    pub const ALL: [Self; 5] = [
        Self::Launch,
        Self::Motion,
        Self::Strike,
        Self::Face,
        Self::Full,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Launch => "launch",
            Self::Motion => "motion",
            Self::Strike => "strike",
            Self::Face => "face",
            Self::Full => "full",
        }
    }

    fn columns(self) -> &'static [usize] {
        match self {
            Self::Launch => &[0, 1, 2],
            Self::Motion => &[0, 1, 2, 3, 4, 5],
            Self::Strike => &[0, 1, 2, 3, 4, 5, 8, 9],
            Self::Face => &[0, 1, 2, 3, 4, 5, 6, 7],
            Self::Full => &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        }
    }
}

pub fn features(x: Inputs, name: Subset) -> Vec<f64> {
    let [speed, elevation, direction, club, attack, path, loft, face, _, _] = x;
    let mut out = Vec::with_capacity(20);
    out.extend(name.columns().iter().map(|&j| x[j]));
    out.push(speed * elevation.to_radians().sin());
    if name != Subset::Launch {
        out.extend([
            speed / club,
            elevation - attack,
            direction - path,
            club * (elevation - attack).to_radians().sin(),
            club * (direction - path).to_radians().sin(),
        ]);
    }
    if matches!(name, Subset::Face | Subset::Full) {
        out.extend([
            loft - attack,
            face - path,
            club * (loft - attack).to_radians().sin(),
            club * (face - path).to_radians().sin(),
        ]);
    }
    out
}

fn vector([rpm, axis]: Pair) -> Pair {
    let a = axis.to_radians();
    [rpm * a.cos(), rpm * a.sin()]
}

fn polar([a, b]: Pair) -> Pair {
    [a.hypot(b), b.atan2(a).to_degrees()]
}

fn regression<const N: usize>(
    train: &[Inputs],
    labels: &[Pair],
    name: Subset,
    test: &[Inputs],
) -> Result<Vec<Pair>> {
    let design = |x: Inputs| -> Result<[f64; N]> {
        let row = features(x, name);
        if row.iter().any(|&v| !(v as f32).is_finite()) {
            return Err("invalid training or prediction features".into());
        }
        row.try_into()
            .map_err(|_| "unexpected feature count".into())
    };
    let x = train
        .iter()
        .copied()
        .map(design)
        .collect::<Result<Vec<_>>>()?;
    if labels.iter().flatten().any(|v| !v.is_finite()) {
        return Err("missing spin label".into());
    }
    let y = labels.iter().copied().map(vector).collect::<Vec<_>>();
    let mut rows = vec![];
    let mut valid = vec![];
    for (i, &t) in test.iter().enumerate() {
        if t[0] > 0.
            && (name == Subset::Launch || t[3] > 0.)
            && name.columns().iter().all(|&j| t[j].is_finite())
        {
            valid.push(i);
            rows.push(design(t)?);
        }
    }
    let mut out = vec![[f64::NAN; 2]; test.len()];
    for (i, p) in valid
        .into_iter()
        .zip(spin_forest(&x, &y, &rows, 128, 718, 3, true)?)
    {
        out[i] = polar(p);
    }
    Ok(out)
}

pub fn estimate(
    train: &[Inputs],
    labels: &[Pair],
    name: Subset,
    test: &[Inputs],
) -> Result<Vec<Pair>> {
    match name {
        Subset::Launch => regression::<4>(train, labels, name, test),
        Subset::Motion => regression::<12>(train, labels, name, test),
        Subset::Strike => regression::<14>(train, labels, name, test),
        Subset::Face => regression::<18>(train, labels, name, test),
        Subset::Full => regression::<20>(train, labels, name, test),
    }
}

/// Weight the two fitted models equally even when the training corpora differ in size.
pub fn blend(real: Pair, synthetic: Pair) -> Pair {
    let a = vector(real);
    let b = vector(synthetic);
    polar([(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.])
}

pub fn eight_inputs(x: Inputs) -> [f64; 8] {
    let mut out = std::array::from_fn(|j| x[j]);
    out[7] -= out[5];
    out
}
