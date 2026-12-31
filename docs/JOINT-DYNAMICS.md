# Whole-body inverse dynamics

[The motion audit](../rust/lead/src/venue/variants/orbit/dynamics.rs) reads the **exported** fairway skeleton and animated blade, including the shot's reaction to the ball and grass. It asks what net joint loads and foot support would reproduce that motion. The animation remains driven by the original joint trajectories and the [reaction model](../rust/lead/src/venue/variants/response.rs). This analysis does not generate swing motion, infer muscles or predict spin.

## Reproduce

Use a stable Rust toolchain, the native OpenUSD `usdcat` utility and the [Rust study commands](RUST-IMPACT.md) on PATH. The optional recording analysis reads HDF5 in Rust. Run from the repository root. Give each analysis a fresh output directory. Set `SHOT_BUNDLE` to an exported shot containing `physics.json` and the `Fairway` directory.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::variants::orbit::dynamics::
lead joint-dynamics "$SHOT_BUNDLE/Fairway/Swing.usdc" "$OUT/rig"
lead joint-dynamics "$SHOT_BUNDLE/Fairway/Swing.usdc" "$OUT/comparison" \
  --manifest "$MOTION/manifest.csv" --participants "$MOTION/Participant Metadata.csv" \
  --shot "$SHOT_ID"
```

The optional CSV indexes private local extracts of [MultiSenseGolf v4](https://doi.org/10.7910/DVN/LCCLLW). It needs `shot`, `golfer` (participant code), `club`, `front_impact_unix_s` and `imc_file` (relative HDF5 path). Participant Metadata.csv comes from the study's Documentation.zip. Only the code, swing side and mass enter this audit. The study's spin and launch labels play no role.

- `summary.json` reports impact, the window from −800 through +300 ms, and the sensitivity to 20, 30 and 40 ms Gaussian smoothing.
- `rig.npz` stores each joint's three-axis force in N and moment in N·m, foot force, center of pressure, free moment, root residual, energy and power discrepancy. Coordinates in metres use X downrange, Y left and Z up. All joint vectors are in world axes and act on the distal subtree.
- `attempts.json` records exclusions and outcomes per recording. `recording.npz` appears only for an accepted selected shot. Keep participant-level data private.

## Physical assumptions

1. Use the segment masses and center fractions in [the swing response module](../rust/lead/src/venue/variants/response.rs). Split the trunk between the lower and upper spine and use hip and shoulder widths for axial inertia. Each proxy has center mass plus a second moment of mass times squared span divided by 12. Limb twist about its own axis has no inertia in this approximation. Hands are point masses at the wrists.
2. Differentiate smoothed positions twice. Sum gravity-corrected linear and angular momentum rates. The effective club mass acts at the blade. Spread the ball and soil impulses over the same filter width, preserving impulse. Divide the resulting club wrench equally between wrists. Motion alone cannot identify grip sharing or millisecond peak forces. The recording has no synchronized blade track, so its body-only demand omits the club.
3. Estimate normal force by projecting the required center of pressure onto the stance line. Shift the application points by up to 50 mm across and 130 mm along each assumed shoe. A toe below 40 mm or ankle below 100 mm enables support. Opposing shear supplies yaw. Each foot has nonnegative normal load, a friction coefficient of 0.7 and an effective torsion radius of 55 mm. These are scenario assumptions. This approximation does not search every feasible distribution.
4. Propagate the remaining wrenches to both wrists, elbows, shoulders, ankles, knees, hips, the neck and mid-spine. Keys Hand, ForeArm, Arm, Foot, Leg and UpLeg denote those bilateral joints in order. Check the residual at the pelvis. Closure requires both force and moment residuals below 0.00001 in SI units. Failure shows the assumed contacts did not balance the motion. Success alone cannot verify actual foot loading.
5. Compare the numerical derivative of kinetic plus potential energy with the summed inertial and gravitational power terms. The integrated absolute difference checks numerical consistency. It cannot establish muscle work or biological efficiency. Vertical forces in BW divide by the golfer's weight, excluding equipment.

If synchronized force plates become available, pass `plates=[left, right]` to `solve`. Each entry contains three arrays shaped samples × 3 in the same clock and coordinates as the motion. Supply ground force, total moment about the world origin including the application-point lever arm, and center of pressure. These replace the estimated support split. Root residuals then test consistency with independent loads.

## Motion and pressure checks

The [study description](https://doi.org/10.1038/s41597-026-08648-4) documents the wearable sensors. We use the 21-joint position stream with joint 0 as pelvis, 3 and 6 as ankles, and 16 and 20 as wrists. Remove tied timestamps, require coverage from −1 to +0.5 s with gaps at most 50 ms, interpolate at 100 Hz and align the early ankle baseline downrange. Infer toes from ankles. Screen stance width (18–65 cm), lead-foot drift (at most 10 cm), pelvis height and hand separation. A rejected recording may still be a valid swing.

The hand comparison measures the mean 3D distance between pelvis-relative wrist midpoints. A separate diagnostic requires one increasing midpoint crossing of the pelvis in X within ±150 ms in each motion. It shifts time by the difference between crossings. The original timestamps and dynamics stay unchanged. This crossing does not identify ball contact.

The prior 78 kg fairway export balanced **112 of 265 samples** at 30 ms smoothing. Impact demand was 1.088 BW, split 0.918 lead and 0.170 trail. At 20 and 40 ms the demand was 1.003 and 1.143 BW, respectively. The 40 ms case failed closure at impact. For scale, the seven-iron bars in [published force-plate measurements, Fig. 2b](https://doi.org/10.1371/journal.pone.0331051.g002) read approximately 0.59 lead and 0.51 trail at impact. That separate cohort illustrates why total load alone is a weak check.

Of 200 development recordings, 82 from 18 golfers passed screening. The remaining 118 had lead-foot drift (83), stance issues (15), unreliable landmarks (13), clock gaps (5) or short coverage (2). Only 9 of 82 balanced at annotated impact. Among 80 valid paired insole traces, the median within-shot Pearson correlation of left-minus-right raw pressure-map readings against estimated left-minus-right vertical force was **0.066**. The other two traces failed input validation. The 10 Hz readings are uncalibrated ADC values and supply no matched force in newtons. Treat the bilateral estimates and joint moments as diagnostic. A credible validation requires synchronized club motion and calibrated forces and moments under each foot.
