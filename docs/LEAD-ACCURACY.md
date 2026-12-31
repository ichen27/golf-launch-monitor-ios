# Recover motion-blurred Lead launches

This offline fallback operates on the [paired camera replay](PAIRED-CAMERAS.md). It keeps the original frames, shutter and camera pack. The camera must have identified a resting ball. A complete or partial native launch is left unchanged. A recovered launch adds no club, spin, contact or flight readings.

## Run

The historical jig used a 960 × 540 image. The recovery check opens burst pixels only for an entirely missing native launch with a supported rest observation. Partial native readings remain unchanged. See the [combined camera check](CAMERA-ACCURACY.md#reproduce-privately) for the original private panels.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::camera_study::geometry
```

## What changes

- The native candidate search expects a compact ball. During a long exposure, a fast ball can leave a streak several diameters long. Subtract the first stationary background, find brighter silhouettes, check their thickness perpendicular to the ray from the ball and keep their bounding-box midpoints.
- Require four distinct moving frames on a coherent ray with at least 160 pixels of horizontal travel. Estimate the initial velocity and impact time using a pinhole projection and each observation's sensor row time. Refine with a robust loss including gravity and a short-time quadratic drag approximation. Reject implausible launches and fits with at least one pixel of median or 2.5 pixels of maximum residual.
- The replay assumes a fixed, square 960 × 540 Lead mount at 240 fps and 58° downward tilt. It adds **measured camera and tee heights and sensor readout** to the native baseline. These setup values are exact in the renderer. Treat this as a system comparison. The stored native `positions` and `processing_ms` still describe the original run. `lead_recovery` records the additional frame indices and pixel centers, estimated impact time in seconds and median reprojection error.

This experiment has no learned weights or path to live scoring. It cannot recover a missed trigger, validate autoexposure or substitute for testing calibration and sensor timing on actual phones. In particular, a visible club or other moving bright object can also leave a streak. Include clutter and practice swings in follow-up testing.

## Development results

On the original 500 paired regulation strikes, the fallback added 269 launches. All 269 were within 3 mph and 1.5° on both angles. It retained every original launch, including the seven outside tolerance. The 50 whiffs produced no false launches in either run. None of the whiffs had a native resting observation to trigger the fallback, limiting what this negative panel tests.

| Launch result | Original | With recovery |
| --- | ---: | ---: |
| Complete reading | 228 / 500 | 497 / 500 |
| Joint pass | 221 / 500 | 490 / 500 |
| Indoor joint pass | 67 / 250 | 244 / 250 |
| Outdoor joint pass | 154 / 250 | 246 / 250 |
| No reading | 272 / 500 | 3 / 500 |

The paired gain was 53.8 percentage points. A 95% percentile interval was 49.4 to 58.0 points using 10,000 resamples of the 500 strike families with NumPy default_rng seed 17. This interval describes variation within the synthetic panel. Development included inspection of sample streaks and prototype outputs. Independent field validation remains open.

| Absolute error | Original 228 MAE | Additional 269 MAE | Combined 497 MAE | Combined 497 p95 |
| --- | ---: | ---: | ---: | ---: |
| Ball speed, mph | 0.849 | 0.124 | 0.456 | 1.688 |
| Elevation, ° | 0.320 | 0.178 | 0.243 | 0.699 |
| Direction, ° | 0.341 | 0.109 | 0.215 | 0.684 |

Errors on the original 228 reads are unchanged by construction. When refitting the 269 recovered tracks with the same observed centers and zero readout, 246 still passed. Perturbing the camera height by either +2 or −2 cm, with original readout, retains all 269 passes in this panel. These sensitivity checks cover the solver alone. No captured phone image, variable frame timing or imperfect tilt calibration was tested.
