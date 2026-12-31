//! Historical portrait regression heads. Keep the pre-fit feature projection
//! separate from the exported forest, which uses the original Swift indices.
use super::*;
use crate::spin_evidence::{
    boost::{self, Boost, Params},
    dual::FlatForest,
};

pub(super) fn fit<const N: usize, const M: usize>(
    x: &[[f64; N]],
    y: &[[f64; M]],
    params: Params,
) -> Result<FlatForest> {
    let x = x
        .iter()
        .map(|row| row.map(|v| v as f32 as f64))
        .collect::<Vec<_>>();
    let mut models = Vec::new();
    for i in 0..M {
        let target = y.iter().map(|r| r[i]).collect::<Vec<_>>();
        models.push(Boost::regress(
            &x,
            &target,
            Params {
                seed: params.seed + i as u32,
                ..params
            },
        )?);
    }
    let forest = boost::pack(&models)?;
    for row in x.iter().take(1024) {
        let decoded = forest.apply::<M>(row)?;
        for (pred, model) in decoded.iter().zip(&models) {
            if !pred.is_finite() || (pred - model.predict(row)).abs() > 1e-8 {
                return Err("packed tree prediction differs from fit".into());
            }
        }
    }
    Ok(forest)
}

#[test]
fn scalar_and_circular_predictions_survive_flattening() -> Result<()> {
    let rows: Vec<_> = (0..96).map(|i| [i as f64, (i % 7) as f64]).collect();
    let target: Vec<_> = rows.iter().map(|[v, _]| [v.sin(), v.cos()]).collect();
    let params = Params {
        iterations: 24,
        leaves: 9,
        minimum: 4,
        rate: 0.1,
        depth: 4,
        l2: 1.,
        seed: 44,
        early_stopping: false,
    };
    let m = fit(&rows, &target, params)?;
    assert_eq!(m.roots.len(), 48);
    assert_ne!(m.apply::<2>(&rows[0])?, m.apply::<2>(&rows[56])?);
    assert!(fit(&[[f64::NAN]], &[[0.]], params).is_err());
    Ok(())
}
