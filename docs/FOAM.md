# Foam at Home · Archived transfer study

> **Retired models.** This page describes the original conversion study. The app now uses [club-based scoring](FOAM-PHYSICS.md#club-based-scoring). Historical flights can still be replayed. See the [model inventory](../vision/models/README.md#deprecated-foam-translation) for deployment status.

See [foam impact, aerodynamics and experimental replay](FOAM-PHYSICS.md) for the current physics and comparison. See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

What would a regulation ball have done under the same club delivery? SwingScope tracks the foam ball on camera and uses a separate model to estimate that counterfactual. The projection is experimental. Two balls of the same size and weight can rebound differently enough to imply different swings from the same observed launch.

[Try a replay](../iOS/README.md) · [Inspect the results](../examples/motion/foam.json) · [View the flight screen](../examples/ios/foam-flight.png)

## What the camera sees

The [orange and yellow](COLOR.md), plain and dotted foam replays share a synthetic iron delivery, seed 860003. The renderer positions the club, ground and 42.6 mm ball in 3D, changes the club and ball velocities at impact, then samples the ball under gravity and quadratic drag. A 1080p virtual camera records 240 fps with a short exposure, rolling readout, lens distortion, blur and noise. The replay supplies camera setup and ball profile. The detector and rotation solver work from decoded frames. These two clips exercise the video pipeline on one swing. They cannot establish camera accuracy.

In live mode, enter the actual mass (3–14 g) and diameter (40–45 mm). The defaults are 9 g EVA and 42.6 mm. Soft sponge, EVA, polyurethane and compressed foam have starting masses of 4, 9, 9 and 13 g. The short-flight fit uses the radius for scale and a constant drag coefficient of 0.35 with the selected area and mass. The camera still needs alignment, lens height and a level hitting surface.

## How the conversion learns

1. Sample a 3D club delivery including face angle, path, loft, attack, speed and head mass. Resolve two centered collisions from that same delivery with a normal impulse and friction-limited tangential impulse. One uses a 45.93 g regulation ball. The other varies foam grade, mass, diameter, compliance and restitution. The four foam rebound coefficients center on 0.28, 0.42, 0.47 and 0.56 in the order above. These are scenario assumptions. The renderer does not model deformation of individual cells or measure the material properties of any product.
2. Train a small neural network on 36,000 such pairs. Inputs are foam launch speed, elevation and direction, ball profile and optional optical spin. Half the examples mask spin at random. Simulated observation noise has standard deviations of 1.5 mph, 0.75° elevation, 0.65° direction, 150 rpm and 3° tilt. Training uses launch quantities. It does not render 36,000 videos or use club labels as inputs.
3. Predict the change in speed and angles plus regulation spin and tilt. Integrate the resulting regulation trajectory through still air with gravity, drag, lift and spin decay. Carry ends at first landing. A no-read or launch outside the training limits can suppress the projection. Projected spin remains an estimate even if the foam rotation is visible.

## Extended coverage for low and wide launches

When the observed speed or angles fall outside the original training ranges, the app can use a second network trained on 72,000 synthetic pairs. This set includes partial swings, delofted irons and club paths up to 19° in either direction. The app retains the original model for observations within its range. It withholds a projection outside both models. Saved projections identify the original model as version 1 and the extended model as version 2.

The [extended evaluation](../examples/motion/foam-extended.json) tests the second model alone on 4,000 unseen simulated deliveries per condition. For plain balls with the baseline rebound assumptions, all 4,000 returned a projection and mean absolute carry error was 9.79 yards. This measures the full extended distribution. Errors for the subset routed to the second model in play may differ. Real material behavior and camera calibration still require independent validation.

## Synthetic validation

Four evaluations reuse the same 4,000 unseen deliveries. The optical condition supplies noisy simulated rotation. It does not measure the likelihood of obtaining optical spin on a phone. Errors include returned projections only.

| Foam input | Returned | Mean absolute carry error | 90th percentile absolute error |
| --- | ---: | ---: | ---: |
| Plain | 4,000 | 9.92 yd | 22.96 yd |
| With spin | 3,987 | 8.75 yd | 19.55 yd |
| Plain, rebound increased by 0.15 | 3,983 | 20.35 yd | 41.85 yd |
| With spin, rebound increased by 0.15 | 3,970 | 17.50 yd | 35.50 yd |

On the plain set the model reduced mean absolute speed error from 7.68 mph (copying foam speed) to 4.37 mph. Under the rebound shift, copying foam speed did better at 6.87 mph versus 8.99 mph. That reversal matters for an unknown ball. The TrackMan calibration informs regulation flight only. It cannot establish foam rebound.

Before using distances for club selection, measure foam rebound across speeds and record alternating shots with verified club delivery, ball model and player IDs. Prefer a repeatable swing rig or independent club tracking to match deliveries. Hold out entire ball models and players, include misses and compare with a simple speed baseline. Report error, direction and no-read rates by ball and environment.

## Reproduce

Follow the [Rust vision setup](../rust/vision/README.md), then run these checks from the repository root. The first command checks the paired-delivery physics, including compression and short shots. The second runs the historical predictors. The last fits the 36,000- and 72,000-pair controls and scores both with spin hidden and visible, before and after the rebound change.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --release --lib -- spin_evidence::simulation::curriculum::
cargo test --locked --manifest-path rust/vision/Cargo.toml --release --lib -- foam::
cargo test --locked --manifest-path rust/vision/Cargo.toml --release --lib -- --ignored foam::tests::two_training_panels_and_held_out_rebound_controls --nocapture
```

The replay tests use the default flight coefficients. The published report used a private regulation fit. To reproduce it with that fit, pass its five coefficients to [`dimple_vision::foam::reproduce_archived`](../rust/vision/src/foam.rs). That library function returns the historical model and report in memory. It never stages a phone model. The source checkout includes synthetic clips and omits private weights. See the [app setup](../iOS/README.md) for current inference and validation.
