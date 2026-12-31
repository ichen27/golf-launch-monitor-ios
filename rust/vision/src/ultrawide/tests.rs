use super::*;

fn examples(n: usize) -> Examples {
    let x = (0..n)
        .map(|i| std::array::from_fn(|j| ((i * 13 + j * 7) % 61) as f32 / 30. - 1.))
        .collect::<Vec<_>>();
    let y = (0..n)
        .map(|i| match i % 3 {
            0 => [0.; 6],
            1 => [1., -1., 0.5, 1., 0., 0.],
            _ => [2., 0., 0., 0., 0.1, 0.2],
        })
        .collect();
    Examples {
        data: Data {
            x,
            y,
            coverage: [0; 4],
        },
        importance: vec![1.; n],
        counts: [n / 3; 3],
    }
}
fn dense(layer: &Value, inputs: &[f64]) -> Result<Vec<f64>> {
    let weights: Vec<f64> = serde_json::from_value(layer["weights"].clone())?;
    let bias: Vec<f64> = serde_json::from_value(layer["bias"].clone())?;
    Ok(weights
        .chunks(inputs.len())
        .zip(bias)
        .map(|(row, b)| b + row.iter().zip(inputs).map(|(x, y)| x * y).sum::<f64>())
        .collect())
}
#[test]
fn export_matches_three_tied_temporal_windows_and_gradient_step() -> Result<()> {
    tch::set_num_threads(2);
    tch::manual_seed(5391);
    let net = Network::new();
    let examples = examples(60);
    let (mean, scale) = normalize(&examples.data.x)?;
    for k in 43..103 {
        assert_eq!(mean[k], mean[k - 15]);
        assert_eq!(scale[k], scale[k - 15]);
    }
    let model = net.export(&mean, &scale)?;
    let batch = Batch::new(&examples, &mean, &scale);
    let prediction = net.predict(&batch.x, false);
    let actual = Vec::<Vec<f32>>::try_from(&prediction)?;
    for (row, y) in Vec::<Vec<f32>>::try_from(&batch.x)?.iter().zip(actual) {
        let x = row.iter().copied().map(f64::from).collect::<Vec<_>>();
        let mut hidden = x[..28].to_vec();
        for k in [28, 43, 58] {
            hidden.extend(
                dense(&model["temporal"], &x[k..k + 45])?
                    .into_iter()
                    .map(|v| v.max(0.)),
            );
        }
        for key in ["first", "second"] {
            hidden = dense(&model[key], &hidden)?
                .into_iter()
                .map(|v| v.max(0.))
                .collect();
        }
        for (a, b) in dense(&model["output"], &hidden)?.iter().zip(y) {
            assert!((a - b as f64).abs() < 1e-5);
        }
    }
    let mut optimizer = nn::AdamW::default()
        .wd(0.003)
        .build(&net.variables, 0.003)?;
    let weights = Tensor::from_slice(&[1f32, 1., 1.]);
    let loss = batch.loss(&prediction, &weights);
    let before = loss.double_value(&[]);
    optimizer.backward_step_clip_norm(&loss, 5.);
    let after = batch
        .loss(&net.predict(&batch.x, false), &weights)
        .double_value(&[]);
    assert!(after < before);
    Ok(())
}
