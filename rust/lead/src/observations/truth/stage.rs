//! Reader for the generated Lead override only. The caller checks its digest.
//! The scene JSON has rolling-row poses, which do not match these frames.
use crate::{camera::SIGN, local::geometry::vector};
use glam::{DMat4, DVec3};
use std::collections::BTreeMap;

const BALL: &str = "over \"ShotBall\" {\n        double3 xformOp:translate.timeSamples = {";
const CLUB: &str = "over \"Equipment\" {\n            uniform token[] xformOpOrder = [\"xformOp:transform\"]\n            matrix4d xformOp:transform.timeSamples = {";

fn samples<const N: usize>(
    stage: &str,
    marker: &str,
    rate: f64,
) -> Result<BTreeMap<i32, [f64; N]>, String> {
    let (_, rest) = stage
        .split_once(marker)
        .ok_or("missing generated sample block")?;
    if rest.contains(marker) {
        return Err("ambiguous generated sample block".into());
    }
    let (body, _) = rest.split_once('}').ok_or("unterminated sample block")?;
    let mut values = BTreeMap::new();
    let mut prev = f64::NEG_INFINITY;
    for line in body.trim().lines() {
        let (code, data) = line.trim().split_once(':').ok_or("malformed USD sample")?;
        let code = code.parse::<f64>().map_err(|_| "invalid time code")?;
        if !(310.0..=350.0).contains(&code) || code <= prev {
            return Err("invalid USD sample order or time".into());
        }
        prev = code;
        let key = code * rate;
        // Ignore the interleaved rolling-row and flight-event knots.
        if key.fract() == 0. {
            values.insert(key as i32, vector::<N>(data)?);
        }
    }
    Ok(values)
}

fn pose(mut rows: [f64; 16]) -> Result<DMat4, String> {
    // Undo generate::layer's parent Rx(+90) compensation. USD rows are glam columns.
    for row in rows.as_chunks_mut::<4>().0 {
        row.swap(1, 2);
        row[1] = -row[1];
    }
    let m = DMat4::from_cols_array(&rows);
    if !m.is_finite()
        || (m.determinant() - 1.).abs() > 1e-6
        || !m.transpose().w_axis.abs_diff_eq(glam::DVec4::W, 1e-8)
        || ![m.x_axis, m.y_axis, m.z_axis]
            .iter()
            .all(|v| (v.length_squared() - 1.).abs() < 1e-8)
    {
        return Err("invalid rigid club transform".into());
    }
    Ok(m)
}

pub(in crate::observations) struct Stage {
    balls: BTreeMap<i32, [f64; 3]>,
    poses: BTreeMap<i32, DMat4>,
    pub origin: DVec3,
}
impl Stage {
    pub fn parse(text: &str, origin: DVec3) -> Result<Self, String> {
        if ![
            "#usda 1.0",
            "framesPerSecond = 240",
            "timeCodesPerSecond = 240",
            "metersPerUnit = 1",
            "upAxis = \"Z\"",
        ]
        .iter()
        .all(|item| text.lines().take(10).any(|line| line.trim() == *item))
        {
            return Err("unsupported Lead stage clock or units".into());
        }
        Ok(Self {
            origin,
            balls: samples(text, BALL, 1.)?,
            poses: samples(text, CLUB, 4.)?
                .into_iter()
                .map(|(k, v)| Ok((k, pose(v)?)))
                .collect::<Result<_, String>>()?,
        })
    }
    pub fn ball(&self, tick: i32) -> Result<DVec3, String> {
        let p = self
            .balls
            .get(&(324 + tick))
            .ok_or("missing integer ball key")?;
        Ok((DVec3::from_array(*p) - self.origin) * SIGN)
    }
    pub fn club(&self, tick: i32, quarter_offset: i32) -> Result<DMat4, String> {
        self.poses
            .get(&(4 * (324 + tick) + quarter_offset))
            .copied()
            .ok_or_else(|| format!("missing club key at tick {tick} + {quarter_offset}/4"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_rolling_knots_and_rejects_ambiguous_keys() {
        let v = samples::<3>(
            "xyz{310: (1,2,3),\n310.016: (3,4,5),\n310.25: (6,7,8),}",
            "xyz{",
            4.,
        )
        .unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[&1241], [6., 7., 8.]);
        assert!(samples::<3>("xyz{310: (1,2,3),\n310: (1,2,3),}", "xyz{", 4.).is_err());
    }
    #[test]
    fn restores_parent_and_checks_rigidity() {
        let mut raw = [
            1., 0., 0., 0., 0., 0., -1., 0., 0., 1., 0., 0., 4., 6., -5., 1.,
        ];
        assert_eq!(
            pose(raw).unwrap(),
            DMat4::from_translation(DVec3::new(4., 5., 6.))
        );
        raw[0] = 2.;
        assert!(pose(raw).is_err());
    }
}
