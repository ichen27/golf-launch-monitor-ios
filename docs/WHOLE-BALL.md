# Ball visibility and detection during a whole swing

Run this check on **each view of the same simulated swing**. It measures ball localization near impact. It cannot establish live trigger reliability, launch accuracy, spin, or device performance.

## Reproduce

This archived check runs through the [Rust vision library](../rust/vision/README.md). The deprecated standalone scorer stays disabled. Set up LibTorch, then exercise both detector scales, coordinate mapping, label validation, distractor ranking and no-read accounting.

```sh
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib -- trajectory::whole_ball::
```

For an authorized historical replay, call `trajectory::whole_ball::infer` with the movie and private DenseBall and PrecisionNet checkpoint directory. Pass its prediction and the corresponding answer to `score`. Use the same two SHA-256 digests for every view. A training candidate can differ from the public checkpoints or the weights on a phone.

Each synthetic input must have upright decoded dimensions of 1080 × 1920 or 1920 × 1080, constant 240 fps, and impact at 2.00 s. The JSON file must specify matching numeric `width`, `height`, `fps`, `impact` in seconds and one entry per video frame in `frames`. Each entry supplies `ball` as [x, y, diameter] in full-resolution pixels from the top left and `visible` as an estimated fraction in [0, 1]. Pair files by swing and view before scoring. Matching dimensions and timing alone cannot establish that two files depict the same shot.

## Interpretation

The detector reads only the video and weights. All views use the same inclusive window of frames 468–492 (50 ms either side of impact). The first frame provides the appearance reference. Upright RGB frames are reduced by two along both axes for patch refinement and by four for the dense search. Each prediction is converted back to full-resolution coordinates. There is no portrait stretching, annotated crop, orientation-specific threshold, or timing search. This fixed-window comparison assumes perfect knowledge of the recording protocol. Real recordings need independent synchronization.

The scorer opens the labels only after inference. The output breaks counts down by `pre` (12 frames), `impact` (one frame), `post` (12 frames), and `all` (25 frames). Inspect `frames` for each selected [x, y, diameter, confidence] or a null no-read.

- **Framing.** `in_frame` requires a positive ball diameter and the projected center inside the image. `visible` additionally requires an estimated visible fraction of at least 0.5.
- **Candidate coverage.** `candidate_hits` counts visible frames with any refined center within one ball radius. Only positive diameters with confidence at least 0.18 qualify. This upper bound includes lower-ranked candidates.
- **Selected coverage.** `selected_hits` counts hits from the highest-confidence qualifying candidate alone. This per-frame decision does not run the app’s temporal tracker. Use `selected_hits / total` to include framing losses, occlusions and missed detections, and `selected_hits / visible` only to isolate localization on visible frames. Leave a zero denominator undefined.
- **Precision and misses.** `no_reads` counts frames without a qualifying prediction. `visible_no_reads` restricts that count to visible frames. `selected_mae_px` averages Euclidean center distance on all visible frames with a prediction, including wrong selections. `within_2px` counts those within two full-resolution pixels. The median projected diameter `median_ball_px` uses all visible frames.

Report the number of paired swings separately. Nearby frames from a single swing are correlated. Use the [frozen launch benchmark](LAUNCH-BENCHMARK.md) for comparisons of launch estimators.
