# Can a single Lead camera recover a strike?

This offline Rust experiment isolates the geometry of one 1× Lead horizontal camera. It uses checked equipment transforms in the existing Omniverse OpenUSD scenes and exact named image coordinates on a 1920 × 1080 pinhole projection. The experiment requires no new renderer run or GPU rental. There are no images from a second camera, trained detectors, TrackMan answers or launch measurements in the reconstruction.

## What the estimator sees

1. Use a known right-handed head shape. Each in-frame point has a perfect identity and pixel coordinate, even when it might be hidden in an actual exposure. The four rim points are the heel, upper edge, toe and leading edge. The two other points are on the hosel and lower shaft. The face center and strike material point are excluded. A complete rim is required. These named points are a stronger assumption than a visible silhouette.
2. Convert each pixel to a ray with the correct focal length and principal point. A perfect resting ball center and diameter establish the ball in camera space under the same projection model. Each exposure is solved independently using planar initialization and nonlinear reprojection fitting of a rigid rotation and translation. The reconstruction has no access to the camera's world position.
3. For the synchronized control, determine the closest mesh point on the frame at nominal delivery and accept it only within 0.005 mm of tangency. This is a consistency check with a supplied clock.
4. For the primary test, sample the actual 960 Hz equipment keys at 240 Hz, four times per motion. The last observation leads nominal delivery by 1.04, 2.08, 3.13 or 4.17 ms. Each stream is independent. Only three consecutive preceding exposures are supplied, with no absolute clock or phase. The last two must solve. A missing third reduces the quadratic fit to constant velocity. The extrapolation uses face-center translation and short rotation vectors. Sweep the resting ball against the whole moving mesh using quarter-frame segments over a fixed 1.25-frame horizon. The extra quarter frame allows a slightly late prediction. A missing prediction counts against the 5 mm rate.
5. Compare the first predicted contact with the [separate mesh audit](LEAD-STRIKES.md). The strike error is the Euclidean distance in signed toe and height coordinates in millimeters. Surface agreement is scored separately. The 3D errors measure face-center position and the angle between the predicted and reference orientations. For these two metrics only, query the fitted motion at the audited instant after forecasting. A pose can be evaluated even when it produced no contact. Strike percentiles use nearest ranks on returned locations.

The four timings reuse each source motion. The two camera placements also reuse the same motions and are reported separately. The reference and prediction use the same rigid mesh and sphere definition. This tests reconstruction against those assumptions. It cannot validate the manufacturer's geometry, sensor calibration, motion blur, visibility or real-world contact physics. The simulator also applies a velocity correction near delivery. No detector of the impact window is tested.

## What the results mean

Each placement tests 274 OpenUSD scenes derived from 203 source groups and six base motions. The 252 scenes with audited contact comprise 248 face strikes, two leading-edge and two upper-edge contacts. Twenty-two additional scenes had no mesh contact by the prescribed stop time. We preserve those rows with null errors. They cannot establish a whiff or the absence of a later contact. Of 252 contacts, 184 are ordinary scenes and 68 come from diagnostic cases. Two driver identifiers share one mesh. The iron has a different mesh.

The aligned control recovered all 252 strikes within 5 mm at each position. It is deliberately optimistic. The forecast is the relevant result if the camera misses impact. Trials at four shutter phases produce 1,008 opportunities per position. They are repeated observations of 252 contacts.

![Main camera pose and contact scores](../examples/measurement/pose-standard.svg)

[Standard data](../examples/measurement/pose-standard.json) · [Closer camera chart](../examples/measurement/pose-close.svg) · [Closer data](../examples/measurement/pose-close.json)

### Sensitivity controls

The rim-only test removes the two shaft-side landmarks. The noise tests use one reproducible paired draw of independent Gaussian error per detected coordinate, in pixels. These are illustrative stress tests. No measured level of phone detector noise is assumed. The ball location and known shape stay perfect throughout. An exploratory test adds three hypothetical, uniquely identifiable shaft bands at 120, 240 and 360 mm above the socket. It retains the same noisy measurements of the original six points and perturbs each additional in-frame band by the same 0.25 px standard deviation. The positions of these bands are assumed known and cannot be inferred from a featureless shaft line.

### Results

| Lead placement and condition | Returned / trials | Within 5 mm (all trials) | Mean strike error | Mean 3D center error | Mean orientation error |
| --- | ---: | ---: | ---: | ---: | ---: |
| Standard, perfect before impact | 1,008 / 1,008 | 994 (98.6%) | 1.17 mm | 2.33 mm | 0.15° |
| Closer, perfect before impact | 1,006 / 1,008 | 963 (95.5%) | 1.69 mm | 2.89 mm | 0.18° |
| Standard, 0.25 px | 883 / 1,008 | 181 (18.0%) | 15.12 mm | 21.93 mm | 1.74° |
| Closer, 0.25 px | 956 / 1,008 | 272 (27.0%) | 11.35 mm | 13.89 mm | 1.35° |
| Standard, 0.25 px and bands | 1,007 / 1,008 | 688 (68.3%) | 4.47 mm | 5.14 mm | 1.00° |
| Closer, 0.25 px and bands | 1,005 / 1,008 | 806 (80.0%) | 3.44 mm | 4.30 mm | 0.80° |

At the standard placement, guessing face center averaged 16.53 mm with 48 of 1,008 within 5 mm. With perfect landmarks the mean strike error increased from 0.38 mm at a 1.04 ms lead to 2.20 mm at 4.17 ms. All 14 misses were in that last timing group. The closer placement lost the oldest usable exposure on 35 trials. Both placements had all six points in the latest frame across the 1,008 contact trials. The ideal four-point rim gave the same strike scores as the six points.

The ordinary development subset comprises 39 scenes at four timings. Perfect landmark forecasts were within 5 mm on 156/156 standard and 149/156 closer trials. No parameter fitting used those labels. The small number of base motions and repeated source groups limit generalization. On the four edge-contact scenes all 16 timing trials were within 5 mm at either placement, but the exact contacted surface was right on only 8/16. No shaft-hit accuracy can be inferred.

The 0.25 px stress test exposes a depth problem. At the standard position the mean last-frame center error along the viewing ray was 7.70 mm, compared with 0.19 mm perpendicular to it. Extrapolation increased the mean absolute depth error to 21.36 mm at the reference time. Adding bands reduced the corresponding depth errors to 1.43 and 4.18 mm. These idealized markers motivate a comparison with a joint multi-frame fit using the natural shaft contour. Test on independently marked clubs, with explicit visibility, imperfect calibration and realistic exposure timing, before making any product decision.

## Reproduce

Use the [Lead build and input instructions](LEAD-MAIN.md#offline-reproduction). The checked Main set and [projected labels](LEAD-OBSERVATIONS.md#reproduction) must correspond. Use new output directories for each placement.

```sh
"$b" label-geometry "$RUN/scenes" "$OUT/projected"
"$b" pose-study "$RUN/scenes" "$OUT/projected" "$OUT/study"
```

The command verifies the collection and projection hashes, checks each referenced scene, layer and projection, and compares the direct projections at three clock ticks to the previous export. `summary.json` contains aggregate errors, camera placement, diagnostic and development slices and hashes. `summary.svg` visualizes the comparison. Keep `trials.json` private along with the source recordings and delivery manifests. Only aggregate examples are published.
