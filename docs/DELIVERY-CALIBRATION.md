# Can club delivery independently explain spin?

This offline study tests whether a camera pose is precise enough to use a relationship found among fields of a launch monitor export. It also checks whether the fields may be related by construction. The app's scoring and model files stay unchanged.

## Run the study

Use stable Rust and Cargo from the repository root. Prepare the earlier primary history CSV and one day's paired archive using [the spin study](SPIN-EVIDENCE.md#session-and-history-inputs). When the CSV has a `measurement_kind` column, this study requires `Measurement` on each training row. This excludes blank and derived types. For older files without that column, supply only known primary records. Keep inputs, fitted parameters and shot-level output private. The output directory must be new.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib spin_evidence::delivery::
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- \
  delivery-calibration private/history.csv private/session.npz private/delivery
```

Add `--archive private/study/spin.npz` for the eight-input Hybrid comparison. The archive must contain the previous study's frozen Hybrid results, shot IDs and replay predictions in matching order. Supply the identical input session. Matching IDs and replay alone cannot verify the provenance of an archive.

To replay the split-axis candidate in [flight calibration](FLIGHT-CALIBRATION.md), pass `--delivery private/delivery/predictions.npz` with the same session. The flight reader checks the IDs, phone inputs, replay estimates and unchanged spin rates. The [Rust implementation](../rust/lead/src/spin_evidence/delivery.rs) keeps this offline comparison separate from app scoring.

On the original Mac replay, the Rust output matched the stored session predictions to within 0.0000001 in their respective units. Regenerating the chronological forest fits changed the reported mean absolute errors by at most 0.109 rpm and 0.00725°. The read and joint pass counts did not change. The archived tables retain the original values.

## Check field dependence before interpreting accuracy

Let **b** be the unit direction from ball launch elevation and azimuth, **n** the unit normal from dynamic loft and face angle, and **v** the ball speed in mph. The transverse speed is `v × |b × n|`, equivalent to speed times the sine of the angle between the two unit vectors. On preceding primary records, estimate one coefficient as the median ratio of reported rpm to nonzero transverse speed. Multiply the next day's transverse speed by this coefficient to estimate rate. The coefficient is empirical and specific to the input conventions. [TrackMan defines dynamic loft and face angle at the actual point of contact](https://www.trackman.com/blog/club-data-definitions). A rigid head fit at the geometric center can differ from that orientation, particularly on a curved wood.

A near-exact fit using reference fields can result from shared inputs or a field calculated from other fields. This analysis cannot establish the launch monitor's internal method or which quantity came first. Even a small orientation error matters. Near parallel directions, a one-degree error changes transverse speed by about 1.75 mph on a 100 mph shot. Multiply by the fitted coefficient to see the corresponding rpm sensitivity.

The `coupling` table scores this expression twice on the same rows, first with primary reference fields, then with phone estimates. It also substitutes just the phone speed or just the phone's angular separation, leaving the other term at its reference value. These mixed inputs are sensitivity checks. The separation uses the acute angle with the observed sine. The local sensitivity in degrees per 100 rpm holds speed fixed and excludes zero slopes. It describes this equation only.

The same table compares signed tilts from the club-motion and launch plane and from the launch and face-normal plane. Both tilts are scored against reported spin axis on their common available rows, without a strike correction. A small difference between tilts can coexist with large errors against spin axis. Inspect this control before treating reference club measurements as independent evidence for a camera model.

## Compare frozen candidates

| Key | Rate | Signed axis |
| --- | --- | --- |
| `constant` | Historical median | Historical median |
| `forest` | Earlier ten-input forest | Same vector predictor |
| `hybrid` | Archived eight-input impact estimate | Archived motion plane |
| `raw` | Transverse speed from the observed face | Motion plane plus a linear strike correction |
| `filtered` | Same formula after delivery filtering | Same correction with filtered motion |
| `replay` | Frozen [camera replay](BURST-REPLAY.md) | Frozen camera replay |
| `split` | Frozen replay rate | Raw motion plane plus the strike correction |

The strike correction regresses the signed, wrapped residual between reported axis and the motion plane on toe-positive offset in mm. A zero intercept and a unit ridge penalty stabilize the slope. One shared slope cannot capture head-specific gear effects. Undefined planes produce no axis. Rate and axis are fitted separately for the geometry models.

The filter estimates club speed, attack, path, loft and face using the mean and covariance of earlier complete contacts. It keeps the input launch and strike coordinates fixed. It skips incomplete observations. The assumed independent error standard deviations in column order are 2 mph ball speed, 1° elevation, 1° direction, 6 mph club speed, 2° attack, 2° path, 3° loft, 2° face, 4 mm lateral impact and 7 mm vertical impact. Real pose errors can be biased and correlated. The paired camera replay has already informed exploratory work, including the scale of plausible errors.

The `implied` orientation is a **one-way diagnostic**. It places a face normal in the motion and launch plane at the angle implied by the frozen replay rate and the historical coefficient. If the ratio exceeds one or the plane is undefined, it returns missing angles. Passing this pose back into the rate equation would simply recover the input rate. Its agreement with reported loft and face cannot demonstrate an independent improvement in spin.

## Interpret the outputs

- `summary.json` separates total recording opportunities, matched impacts, reads and strict joint successes below 100 rpm and 1°. The spin tables report mean and 90th percentile absolute error on complete reads, in rpm and wrapped degrees. Divide joint successes by all attempts to retain misses. For `vs_replay`, negative differences favor the candidate. Shot-resampled intervals describe one session and ignore dependence across nearby swings and exploratory model selection.
- `forward` reserves the earliest historical date for initial training. Each later day uses only preceding dates. The measured panel checks agreement among primary monitor fields. The perturbed panel adds one seeded Gaussian draw to each held-out input using the filter's own assumed noise. This favors the assumed filter and cannot establish phone accuracy.
- `predictions.npz` includes session IDs, the original `phone_inputs`, one pair of rate and axis columns per candidate, `filtered_inputs` and `implied_inputs` in [contact order](SPIN-EVIDENCE.md#what-each-estimator-sees), and `paired_rate` with reference-input and phone-input predictions on common rows. NaN denotes a missing reading. The session's comparison fields never train a predictor.

To validate a change, hold the model fixed and collect another day with independently verified club orientation, strike marks and rotation. Retain every attempt, including swings without a recording.
