# TrackMan deliveries in Lead horizontal scenes

The [Rust generator](../rust/lead) reconstructs the interval from 50 ms before contact to 100 ms after it. The [Main camera](LEAD-MAIN.md) is the physical rear 1× in landscape at 1920 × 1080 and 240 Hz. The generator replaces the pilot's pose, field of view, camera transform and sensor grid before computing labels. One row drives the swing, contact model, flight and ground response. The output is a private synthetic review set. Keep it separate from approved detector inputs and real camera evaluation.

## What is measured

[Selection](../rust/lead/src/source.rs) reads the right-handed club selection, speed in mph, attack, path, face angle and dynamic loft in degrees, plus signed toe and high offsets in millimetres. All seven values come from one row. Negative offsets mean heel and low. The source may be a course or range session. Missing fields are never filled with zero. Outcome warnings alone leave the delivery usable. Ball readings, IDs, flags and dates never enter the impact predictor. Preserve the recorded location even if the rendered head cannot reach it.

The [evidence inventory](IMPACT-EVIDENCE.md) and its complete date map must agree. When a source lacks accuracy metadata, keep the attempt in the inventory and exclude it from scene selection. Other eligible deliveries in the same export remain usable. The historical later dates (fold −1) remain together in the synthetic test split. Fold 14 is synthetic development and the other earlier dates are training. Source motion suffixes 0 and 1 are train, 2 is development and 3 is test. Both driver responses, all tee heights and every frame from a source delivery stay in its split. Use the private source group for joins across versions. A clip number is local to its sorted inventory.

The frozen generation model saw historical dates in all three splits. **These groups support synthetic vision checks only.** Score a new activity date before any future fit, following the [architecture protocol](ARCHITECTURE-STUDY.md). A shared rig and site also limit claims about generalization to other people and courses.

## What is reconstructed

- [Club motion](../rust/lead/src/motion.rs) retimes an enrolled motion, aligns the face normal and places the requested local strike point one ball radius from the center. The velocity at that material point matches the requested speed, path and attack both at contact and over a symmetric 240 Hz step. The arm solve adjusts shoulder and elbow rotations toward the grip and checks wrist gaps at animation keys and midpoints. Slower swings retain a slower clock throughout the clip.
- [Impact](../rust/lead/src/impact.rs) evaluates the frozen [head responses](CONTACT-RESPONSE.md) for TSi3 and Stealth Plus proxy drivers and a Pro 241 seven-iron. Historical equipment identity remains unknown. Both drivers use the same visual head proxy. [Flight](../rust/lead/src/flight.rs) evaluates the frozen aerodynamic and ground response with the template wind, altitude, slope and surface. A teed ball can launch downward. Include the actual landing and rebound times in the USD keys. Downward predictions are diagnostic extrapolations.
- [Scene composition](../rust/lead/src/generate.rs) writes stronger OpenUSD layers for the articulated golfer, equipment, tee and ball. It checks the [asset package](../rust/lead/src/package.rs), shot and model receipts, template hashes and split identity. It uses the outdoor Fairway and Range templates from the [first pilot](LEAD-PHYSICS.md). Indoor wall and screen contact remain separate work.
- [Labels](../rust/lead/src/camera.rs) use metres forward, right and up. The ball diameter stays 42.67 mm. Each template retains its trigger phase, readout and exposure. Solve the row time separately for each landmark. Save a separate instantaneous clock for [Storm](../rust/lead/src/capture.rs). Its review lighting reduces clipping. A second pass tags only the moving ball and head. Require at least two matching class pixels within one pixel of the ball center or three pixels of the face landmark in each axis. Spare balls do not receive the tag. Skip mixed, impact, off-screen and unverified targets. Club targets precede impact and ball targets follow separation up to first ground contact.

The pose is an inference from one source golfer. The shaft is rigid. Roll, stance, wrist motion, clubhead shape, tee height and environment are assumptions. There is no direct recording of historical body motion here. The calibrated contact response drives the ball separately from the prescribed follow-through. A verified transform does not establish face compliance, physical contact duration, turf deformation or accurate real spin.

## Run the checks

Use stable Rust with Cargo and rustfmt. The local reference run used Rust 1.99.1. Portable tests use synthetic fixtures.

```sh
cd rust/lead
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -j 2
```

The remaining commands use the authorized private snapshot. Set `LEAD_EVIDENCE` to its research root and `LEAD_PACKAGE` to the reviewed NativeSweep package. Keep the original package and pilot paths together. Use native OpenUSD `usdcat` and `usdrecord` with Storm plus FFmpeg. The reference platform was macOS with the system OpenUSD utilities. None of these Rust commands calls Python. The original research snapshots, historical fitting and scoring scripts, RTX adapter and older regression suite remain separate legacy dependencies. Preserve them as references. Port additional functionality to Rust before extending it.

```sh
export LEAD_RUNS="$LEAD_EVIDENCE/runs"
export LEAD_SCENES="$LEAD_RUNS/lead-scenes-01/scenes"
export LEAD_VARIANTS="$LEAD_PACKAGE/Variants"
cargo test --release --locked -j 2 -- --include-ignored --nocapture
cargo build --release --locked -j 2
for mode in generate generate-raised
do
  target/release/lead "$mode" "$LEAD_EVIDENCE/evidence-v1/shots.jsonl" \
    "$LEAD_RUNS/dec29-04/folds.json" "$LEAD_RUNS/lead-fit-02" \
    "$LEAD_RUNS/lead-scenes-01" "$LEAD_PACKAGE" "$LEAD_RUNS/$mode"
  usdcat --loadOnly "$LEAD_RUNS/$mode"/scenes/*/scene.usda
done
target/release/lead capture "$LEAD_RUNS/generate" "$LEAD_RUNS/base-pixels" 3
target/release/lead capture "$LEAD_RUNS/generate-raised" "$LEAD_RUNS/raised-pixels" 1
cargo run --release --locked --example review -- \
  "$LEAD_RUNS/generate" "$LEAD_RUNS/generate-raised" \
  "$LEAD_RUNS/base-pixels" "$LEAD_RUNS/raised-pixels" "$LEAD_RUNS/gallery"
```

Use fresh destination names. Each generation writes `collection.json`, rejected case reasons and matched scene directories. Inspect `scene.json` for the geometry audit and rolling labels, `trajectory.json` for the full flight to rest, and `instant.json` for the alternative exposure times. The two profiles set the gap under the ball to 40 or 50 mm for drivers and 0 or 6 mm for irons. Higher tees change the launch origin, club pose and any visible tee together. They are a controlled sensitivity test.

The review gate flags a strike outside the visual proxy, more than 1 mm of penetration below flat ground, wrist separation above 0.4 mm, a sampled speed peak over 1.5 times contact speed or a nonpositive launch angle. These are engineering screens. A flag keeps the scene available for diagnosis and removes it from automatic capture. Never infer a physical clubface boundary from this filter.

The last capture argument caps clips per head and split. Selection spans the sorted toe offsets, with one clip taking the median. To render all candidates, use a cap at least as large as the largest group. Check `audit.json` and open `gallery/Review.html`. Supply only the unsigned 8-bit `frames` array in each `pixels.npz` to a tracker. Shape is 37 × 540 × 960. Each hashed `targets.json` belongs to the same clip. Review MP4s play at 12 fps. Keep `review_only` active pending rolling-shutter rendering, independent strike marks and matched real phone sequences.

## Historical reference checks at 0.5×

These results describe [the earlier revision](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/176896f90815bb9222203a8adfaeb4d6b4e931ce). Use [the Main comparison](LEAD-MAIN.md) for new captures.

- The Rust response reproduced 24 prior pilot impacts to within 0.000001 in each native unit. On 13 outdoor pilot flights the maximum center difference across 32,092 samples was below 0.000001 m.
- Both tee profiles generated all requested scenarios. The baseline run reproduced exactly. Group checks found zero shot or source motion overlaps across the three splits.
- The rendered pilot covers 36 clips, 1,332 frames, 382 ball targets and 164 clubhead targets. These counts measure visibility and supervision. No detector was trained or scored on this batch.
- Keep raw evidence, fitted coefficients, linked art, per-shot measurements, pixels and labels outside the public repository.
