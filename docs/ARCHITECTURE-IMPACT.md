# Impact architecture comparison

[Architecture implementations](../rust/lead/src/impact/contact.rs) · [Shared mechanical constraints](HYBRID-IMPACT.md) · [Synthetic tests](../rust/lead/src/impact/contact/tests.rs)

These experiments hold the impact physics fixed while changing how a model estimates the missing contact response. An input record contains the selected club, handedness and seven delivery measurements. The output is ball speed in mph, elevation and direction in degrees, spin rate in rpm and spin axis in degrees. The implementation preserves the existing right-handed scope, raw strike offsets and no-read positions. It never uses a ball reading, date or landing during prediction.

## Shared contact representation

Start from the dry contact prior plus the same half-strength gear correction as `contact_gear`. Fit the remaining three components of local velocity and two components of angular impulse. Impulses are normalized by club speed. The respective training scales are 0.08, 0.008, 0.02, 0.025 and 0.012. These fixed scales balance optimization and do not describe measurement uncertainty. When either spin label is missing, both rotational targets are masked.

The predictors use swing speed, attack, face relative to path, dynamic loft relative to attack, toe and height offsets, dynamic loft and five club families. A shared horizontal rotation of face and path changes the outgoing heading through the physics layer. The regressors use the relative angle, so they do not learn a separate effect of target alignment. Neural and tree variants also use squared offsets, offsets interacted with driver selection, a speed and loft interaction and an intercept.

Apply the learned correction **before** the final contact projection. Each individual model uses one impulse for ball speed, direction and spin. The projection constrains normal rotation, restitution, tangential force ratio and energy, including recoil of the effective head mass. The assumptions and equations are in [the contact guide](HYBRID-IMPACT.md). The selected club and generic head mass remain proxies. Plausible predictions cannot establish true equipment identity or strike coordinates.

## Architectures

| Model | Structure | Fit |
| --- | --- | --- |
| `impulse_mlp` | Two 32-unit tanh hidden layers and a five-coordinate linear readout | Adam, 200 epochs, L2 gradient coefficient 0.004 |
| `impulse_resnet` | Same widths and nonlinearities, with the first hidden representation added to the second before readout | Same optimizer and budget as the MLP |
| `impulse_experts` | A trainable softmax gate mixes four affine, five-output experts alongside a shared linear prediction | Adam, 100 epochs, L2 gradient coefficient 0.04 |
| `impulse_forest` | Separate ensembles for translation and rotation, each with 40 extremely randomized trees | Squared error, 80% feature sampling, depth at most 8, minimum four training observations per leaf |
| `impulse_multiscale` | Separate local regressions for normal, tangential and angular impulse | Three iteratively reweighted ridge solves per head, with bounded kernel dictionaries |

The neural objective sums $\sqrt{0.4^2+e^2}$ over observed coordinates for each shot, averages over the batch and adds an L2 penalty. Each epoch shuffles examples into batches of at most 256. The learning rate is $0.009/(1+\mathrm{epoch}/50)$ with zero-based epochs. Adam uses decay factors 0.9 and 0.999. Initial weights and shuffles depend on the seed. The gate learns soft partitions from delivery coordinates. No observation tells it which expert corresponds to a particular mishit.

The multiscale model uses a powered exponential kernel $K=\exp(-(d/3)^{1.5})$, where $d$ is the Euclidean distance between scaled feature vectors. The normal head prioritizes speed, attack and club family. Its distance scales in feature order are 11 mph, 5°, 20°, 50°, 35 mm, 26 mm and 12°, with the family vector multiplied by 1.6. The other heads use 20 mph, 8°, 10°, 25°, 20 mm, 15 mm and 18°, with an additional dynamic-loft coordinate scaled by 6°. Their separate robust weights let an angular outlier have a different influence on tangential transfer. Coefficients use a 0.08 kernel penalty with diagonal stabilization. For each head a row's influence decreases with its mean squared residual scaled by twice each coordinate's median absolute residual. The fit chooses up to 384 unique training centers per head with a fixed subset seed of 13. It processes 512 observations at a time. This caps the costly matrix dimension while allowing new shots to contribute.

## Interpreting the experiment

Development comparisons explored widths of 20, 32 and 48, schedules from 100 to 300 epochs, different shrinkage strengths, distance scales and gear-prior strengths. Whole development dates were left out during exploratory comparisons. The final configuration set therefore reflects those dates. Only a later, previously unseen collection can test a locked choice independently. A seed comparison measures optimizer or sampling sensitivity. It cannot measure uncertainty from a new player or club.

The saved numeric arrays support Rust inference. Forest serialization contains split indices, thresholds, child links and response vectors. Multiscale dictionaries contain transformed training features and must stay private. Run `cargo test --locked --manifest-path rust/lead/Cargo.toml impact::contact` to check the three neural gradients against directional finite differences, verify serialized tree replay, verify partial-label and no-read handling and exercise the dictionary cap on synthetic inputs.

## Gaussian process comparator

The [Gaussian process](../rust/lead/src/impact/contact/gaussian.rs) shares a Matérn 3/2 covariance across five latent contact corrections. It uses the same club-family encoding and mechanical projection as the earlier kernel model. Center the model on the gear prior. Scale residuals by their training median absolute magnitude and compress the tails with the inverse hyperbolic sine. Estimate seven continuous length scales, one shared family scale and one noise scale by regularized marginal likelihood with analytic gradients and a projected quasi-Newton search. Use the posterior mean in the transformed coordinates, clip to ±6 and apply the inverse transformation before the contact projection.

Above 384 samples, assign all training records to nearby training anchors and fit on cell means with noise variance divided by cell size. This is an approximation to bound matrix costs. It can lose fine detail in sparsely sampled regions. The transformed predictions do not give calibrated physical uncertainty. Numerical gradient, compression and serialization checks are in [the study tests](../rust/lead/src/impact/contact/gaussian.rs).
