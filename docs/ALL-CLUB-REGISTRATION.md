# Registration across the bag

The experiment tests whether a fixed burst contains a strike or a practice pass. The experimental build accepted a measured clearance for each regulation-ball club, including zero for a driver and positive values for irons and wedges. Measure vertically from the local hitting surface to the bottom of the ball. Do not include the buried stem, ball radius or vertical impact point on the face. Positions from 0 to 102 mm in 1 mm steps are supported setup values. Very high settings are stress tests.

## Scope

The picker has 39 labels. Eleven are explicit wedge lofts and four are generic wedges. The remaining 24 cover irons and hybrids numbered 2–9, woods numbered 3–9 and Driver. Several labels represent similar equipment. Nominal dimensions, ball and impact inputs are assumptions. See [the training catalog](../course/engine/trainingBag.js), [visual equipment](../rust/lead/src/venue/omni_stage/equipment.rs) and [scene notes](SCENE-FIDELITY.md). Generic dimensions fill the gaps in the 13-profile equipment library.

- Trail and Lead remember the measured setup for each selected club. Behind also stores setup heights. A first driver setup suggests 35 mm and other clubs begin on the ground. Changing the height requires a fresh calibration or lock.
- Behind uses geometric launch measurements for regulation clubs its learned club model cannot handle. These attempts have no inferred spin, carry or score. Existing support checks still govern foam scoring and shared flight refinements.
- This offline experiment does not install a new camera classifier on the phone. It uses matched, known strike zones and fixed sampling times. A real app must locate impact in a continuous camera stream. Run independent phone trials before accepting a new detector.

## Study design

One family has one incoming delivery and control, captured at Behind, Trail and Lead. All six sequences share one partition. Count physical families once. Assign roles before rendering, freeze the extraction and scoring code before evaluation and never reuse scored tests as fresh evaluations.

| Partition | Per club | All clubs | Strike views | Practice views |
| --- | ---: | ---: | ---: | ---: |
| Train | 16 | 624 | 1,872 | 1,872 |
| Development | 2 | 78 | 234 | 234 |
| Test | 4 | 156 | 468 | 468 |

The final test is 18.18% of the edition. Each club contributes one ground strike and one in each of the 1–34, 35–68 and 69–102 mm bands. The whole training split and the whole test split each cover every integer clearance. Each tested club has four unique evaluation swings. A sweep across all 4,017 combinations exercises setup and trajectory support. It does not provide 4,017 independent camera results.

The USD scene shows the impact zone, club, tee and ball on turf. The 192 × 192 camera products use the three station geometries with randomized placement and framing. The samples are at ticks −5, −2, −1, 0, 1, 2, 3 around contact on a 240 Hz clock. They omit the rest of the body, full swing, rolling shutter, sensor readout and phone codec. The launch is driven by prescribed club dynamics. The tee stays fixed. A visual clamp limits excessive post-impact head sink. No turf reaction or tee fracture is simulated. The practice pass displaces the same club, keeping the ball still. This control cannot represent every false trigger on a range. Reusing scenery within each club limits claims about generalization.

## Reproduce

The [original capture protocol](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/cec19469e8f970729d14cfdd648ba89f1b41f364/docs/ALL-CLUB-REGISTRATION.md#reproduce) records the dated Isaac Sim configuration. Use the Rust archive checks and the same Node course engine for the historical replay. The commands below need no GPU. Keep physical plans, keys, capture bundles and inventories outside the trainer.

```sh
node --test course/bag_events.test.mjs
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::temporal::plan
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::omni_stage
```

With an existing private edition, set `EDITION` to its root. The first check compares both saved and refitted classifiers on 1,404 development and test decisions. The second verifies the support heights, poses and camera assignments in the 39 original capture plans.

```sh
LEAD_TEE="$EDITION" cargo test --release --locked --manifest-path rust/lead/Cargo.toml \
  --lib archived_registration_and_design original_club_panels_preserve_all_visible_clearances -- --nocapture
```

The [planner](../rust/lead/src/venue/temporal/plan.rs) draws independent seeds for each new study. Preserve the plans and allocations to reproduce an assignment. The [archived capture API](../rust/lead/src/venue/omni_stage/capture.rs) prepares OpenUSD layers and requests frames through an explicitly supplied local Kit render service. The capture host needs a compatible NVIDIA runtime and the authorized [texture maps](../examples/omniverse/fidelity/maps/SOURCES.md). Only render geometry and camera settings enter the render request. These offline tests check composition and how camera products are handled. They cannot establish pixel equivalence between Kit and the original Isaac renderer.

Keep each `clubNN.npz` under `captures/` and each `clubNN-features.npz` under `measurements/clubNN.npz`. Compare source and destination hashes. The [feature extractor](../rust/lead/src/zones.rs) records measurements and raw RGB sequence hashes. The classifier receives no club, height, camera label, reference centroids, shot identifiers or simulation parameters. The [scorer](../rust/lead/src/venue/temporal/plan/tee.rs) prepares the measurements and freezes the candidate before evaluation.

The learner is logistic regression on localized color and motion measurements. Each independent prediction uses a fixed zero logit threshold. The scoring step verifies the model and feature digests, saves decisions before grouping and refuses to overwrite predictions. Report both misses among strikes and false triggers among practice passes. Use development data to choose changes and reserve a different edition for later confirmation. Never interpret a positive registration as an accurate estimate of spin or distance.
