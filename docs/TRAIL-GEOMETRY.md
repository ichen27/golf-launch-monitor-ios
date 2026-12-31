# Standard Trail launch refit

The [fixed-track candidate](../rust/lead/src/venue/camera_study/geometry.rs) estimates initial ball velocity from the same timestamped detections as a successful native Trail launch. It runs offline on regulation-ball recordings with two-marker calibration and no radial distortion. The app, optical spin, club estimates and gameplay remain unchanged.

## Why refit

The primary [native solver](../iOS/Core/Launch.swift) models gravity and drag along the initial velocity. Its alternative fit for blurred driver tracks already approximates lift. During the first few metres of flight, lift can make the ball rise above a gravity-only model. A trajectory fit can explain that rise with excess launch angle and a change in inferred depth.

This candidate evaluates [aerodynamic acceleration](../rust/lead/src/launch.rs) once at the native velocity, using the speed-dependent lift and drag coefficients from the native centers-only fit. It assumes zero axis tilt and no wind. It never consumes a spin estimate. With acceleration held fixed over the short flight, it fits three velocity components and impact time by robust least squares against center positions and apparent diameters. Each native timestamp already includes its sensor row correction.

The candidate requires at least five points spanning 15–90 ms. It keeps the original result for unsupported setups, timing gaps, invalid diameters, solver failure, excessive reprojection residual or a change above 6 mph or 3° per angle. It cannot create a new reading on a missed strike or whiff.

## Reproduce

The signed launch check uses the two-marker pose, saved row timestamps and fixed-track residuals. Render pose, spin and club estimates are excluded. See the [combined camera check](CAMERA-ACCURACY.md#reproduce-privately) for the original private panels.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::camera_study::geometry
```

## Paired development results

On the December 17 synthetic replay, both pipelines returned 500 of 500 strikes. Joint passes improved from 494 to 500, with all 50 whiffs quiet in both runs. Every refit retained the original track. The three launch limits were 3 mph and 1.5° on each angle.

| Metric | Native MAE | Refit MAE | Native p95 absolute | Refit p95 absolute |
| --- | ---: | ---: | ---: | ---: |
| Speed, mph | 1.079 | 0.368 | 2.140 | 1.212 |
| Elevation, degrees | 0.471 | 0.104 | 0.643 | 0.260 |
| Direction, degrees | 0.108 | 0.045 | 0.221 | 0.116 |

The development comparison tried the speed-dependent prior, the recorded spin estimate and its zero-tilt variant, each with and without diameter constraints. All six reached 500 joint passes. The speed-dependent prior with the native diameter weight of 0.55 gave the lowest sum of errors normalized by the three limits. This panel informed selection. Independent confirmation and real phone validation remain separate requirements. The replay uses simulated calibration and prealigned bursts, so it cannot measure live trigger performance or sensitivity to physical setup errors. See the [measurement standard](MEASUREMENT-STANDARD.md) for reporting requirements.
