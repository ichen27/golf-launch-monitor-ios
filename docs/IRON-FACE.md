# Standard Trail iron strike refinement

The rear-oblique camera sees the back of a moving iron. The contact point on the front face is hidden. The [outline fit](../rust/lead/src/spin_evidence/contrast/iron.rs) estimates a correction to an existing seven-iron pose using the upper lip, sole, toe and heel. Keep both outputs marked **inferred**. Dynamic loft, face angle, speed and attack are supplied estimates. This fit cannot independently identify loft.

## Replay a calibrated clip

Use stable Rust with FFmpeg and ffprobe on the path. Supply a 1920 × 1080 landscape movie, the [burst setup file](CLUB-ROTATION.md#replay-one-phone-recording) and [a seven-iron camera input](IRON-SPIN.md). The input contains the phone's `speed`, `loft` and `direction` in `phone` and the estimated `delivery`. Keep monitor measurements outside this step. A missing burst, missing launch or insufficient motion returns `null`.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- iron-face private/shot.mov private/setup.json private/camera-input.json
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib contrast::iron::
```

## Interpreting results

1. Subtract the median background and sample profiles perpendicular to the projected edges of the [generic club](CLUB-POSE.md). Exclude the 1.5 ms on either side of impact and frames farther than 13 ms from impact. Cross-frame motion and occlusion blur the closest observations.
2. Measure displacement around each contour with an outward gradient and contrast score. Require both vertical and lateral evidence in at least two frames before and two after impact. Each edge receives bounded influence regardless of how many samples lie on it.
3. Use finite differences of the calibrated projection to estimate millimetres from pixel offsets. Additional independent slopes before and after impact absorb trajectory drift. The fit regularizes the corrections toward zero. The Arc face bounds and minimum support can trigger an abstention.

The output gives toe-positive `side` and high-positive `height` in mm, supported `frames` and two conditional scale estimates in mm from the regularized linear system. The scales depend on assumed edge noise and priors. They omit systematic errors from the head geometry, glare, shadows, strike time and camera alignment. They are unsuitable as calibrated confidence intervals.

In the development replay, 21 of 22 matched Trail seven-iron clips had a usable launch and clock. The edge fit returned 15 offsets. Across these 15, mean absolute changes from the prior were 1.34 mm laterally and 0.88 mm vertically. These changes measure how much the estimates moved. Only separately paired impact labels can establish accuracy. Preserve abstentions and disclose any fallback to the original pose.
