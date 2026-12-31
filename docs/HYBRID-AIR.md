# Learning a flight response from supplied launch

The [air experiment](../rust/lead/src/impact/air.rs) estimates how a regulation ball flies from a supplied launch in the normalized simulator frame. The target is TrackMan's computed first landing, peak height, flight time and descent angle. Agreement on those outputs cannot establish real outdoor carry or identify the actual drag of a particular ball.

## Inputs and outputs

Each training pair uses one normalized launch and its own normalized flight labels. Cross-validation holds out entire dates. The simulator receives five numbers in the [standalone flight command's](../rust/lead/src/launch/cli.rs) input order.

| Input | Unit |
| --- | --- |
| Launch speed | mph |
| Elevation and horizontal heading | degrees |
| Spin rate | rpm |
| Axis tilt | degrees |

Heading and tilt are positive to the right. Predictions are radial carry and signed right displacement in yards, peak height in feet, flight time in seconds and descent in degrees. Keep radial carry distinct from downrange distance. A planar landing error reconstructed from radial carry and side assumes a forward landing. Predictions outside the shared launch domain remain missing. Training requires carry and side and masks any unavailable auxiliary labels. The study's input inventory can require stricter completeness for common scoring.

## Shared physics

All candidates use the [explicit midpoint integrator](../rust/lead/src/launch.rs). The assumed ball has mass 45.93 g and radius 21.335 mm. Air is still, at density 1.184 kg/m³. Landing and launch are at the same height. The spin axis is fixed and spin decays exponentially at 0.04 per second. The acceleration is

```
dv/dt = -g e_z + ρ π R² u / (2m) × [CL (axis × v) - CD v]
u = |v|
s = min(0.6, R ω / u)
CD = base + spin s / (1 + saturation s) + slow / (1 + (u / 28)⁶)
CL = slope s / (1 + limit s) + low s exp(-s / 0.018)
```

Speed is in m/s, spin in radians per second and gravity is 9.80665 m/s². Positive drag removes energy. Lift is perpendicular to velocity and vanishes without spin. The saturation and low-spin terms follow Arc Lab's experimental force law. The fixed curve width, parameter ranges and residual limits are modeling assumptions. The physics baseline sets both additional terms to zero and uses the public Dimple profile. The experiment leaves these public defaults in place.

## What is learned

The [global calibration](../rust/lead/src/impact/trust.rs) fits seven shared coefficients on training dates using bounded trust-region least squares and soft L1 loss. It includes a prior toward the baseline and doubles normalized residuals for launch spin ratios below 0.07. The solver estimates sensitivities at a 40 ms integration step. When a step crosses a physical bound it compares shortened, reflected and steepest-descent steps. A fit must converge within 45 objective evaluations.

**Launch-conditioned coefficients.** Nine Gaussian basis functions of log-scaled spin ratio interact with ten combinations of launch speed, elevation and mirror-symmetric tilt. The resulting 90 features predict small log multipliers on drag and lift. A finite-difference sensitivity of all five outputs to the multipliers is computed on training launches at an 18 ms step. Fit the output layer on this local approximation. Predictions always integrate the actual modified forces at 10 ms. No correction is added to the final landing position.

**Dynamic alternative.** Two additional network outputs modulate drag and lift according to the instantaneous airspeed during integration. The signed speed factor is clipped to the interval from −1 to 1 around 40 m/s with a scale of 20 m/s. The slope weights have three times the regularization scale of the static weights. Combined log multipliers are bounded to ±0.06 throughout the trajectory. Static variants use ±0.04.

| Candidate | Optimizer and loss | Residual scales in output order |
| --- | --- | --- |
| `physics` | Fixed control | None |
| `global` | Bounded trust region with soft L1 | 0.6, 0.4, 1, 0.06, 0.75 |
| `rbf_ridge` | Ridge with squared loss | 0.45, 0.35, 6, 0.35, 6 |
| `rbf_robust` | Three reweighted ridge solves | 0.45, 0.35, 6, 0.35, 6 |
| `rbf_balanced` | Three reweighted solves with greater emphasis on height, time and angle | 0.6, 0.4, 1, 0.06, 0.75 |
| `rbf_dynamic` | Four learned multipliers with three reweighted solves | 0.45, 0.35, 1.2, 0.07, 1.2 |

The reweighted loss takes one weight per shot from the norm of its scaled residual vector. Each iteration downweights a shot by the reciprocal square root of one plus the squared norm divided by 1.5². The ridge penalty is 25 times the sum of squared static weights and 225 times the sum of squared speed slopes. The fixed network size gives 180 or 360 weights regardless of the number of examples. Training accumulates the normal equations one shot at a time. Each thread caches its two most recent calibrations and sensitivities. Reuse requires bit-identical launches and targets in the same order, including missing values.

## Checks and limits

Run `cargo test --locked --manifest-path rust/lead/Cargo.toml impact::air` for the synthetic controls. They check mirror symmetry, the public baseline, finite-domain handling, dissipation, zero-spin lift, landing speed in a vacuum, refitting and JSON replay. The Rust function `air::predict_with_speed` returns the five landing measurements and terminal speed in m/s. The standalone `launch::simulate` also exposes signed forward distance in yards.

The learned coefficients may absorb simulator conventions, calibration errors and unmodeled motion. The dynamic and static variants both depend on initial conditions. Neither identifies a unique material property. Physical validation requires independently observed launch and timed flight in known conditions, including first landing. Evaluate predicted launch through the frozen air model separately from supplying TrackMan launch.
