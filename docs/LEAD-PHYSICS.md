# From a measured club delivery to a Lead horizontal image sequence

> **Historical 0.5× Ultra Wide control.** This reproduces the December 30 pilot on its original 960 × 540 measurement grid. The current Lead target is the physical 1× Main camera at 1920 × 1080 and 240 fps. Keep Main capture, training, weights and accuracy reports separate.

[Generate Lead horizontal scenes from recorded TrackMan deliveries in Rust](LEAD-DELIVERIES.md). [Build a generation snapshot in Rust](RUST-IMPACT.md#fit-scenes). This page records the earlier synthetic pilot and its frozen inputs.

This experiment uses a separate camera dataset for **Lead, landscape, rear 0.5× Ultra Wide, 240 Hz**. It is designed to test a change in the physical response on the same source swing. Training and scoring use different snapshots. No camera weights, app defaults or approved detector inputs are replaced.

## What runs where

1. Read the [architecture comparison](ARCHITECTURE-STUDY.md) and [matched head controls](CLUBHEADS.md) before interpreting scores. [Compare head responses](CONTACT-RESPONSE.md) in date groups with the same frozen flight law. Record the selected branches before opening new dates. A second scenario explored after looking at historical results is explicitly experimental.
2. [Fit the generation snapshot](../rust/lead/src/impact/scene_fit.rs) from the supported historical labels. A head changes the contact law for a driver or 7-iron. The seven delivery values come from the incoming animated mesh. The remaining archive supports a shared correction across clubs. The new solver estimates effective face rebound versus location, yaw and pitch mobility and two-dimensional grip. A learned response cannot identify a shaft flex or a specific retail club from anonymous deliveries.
3. [Trace the ball](LEAD-TRAJECTORY.md) from launch using the fitted air and ground responses. Outdoors, vary air density, wind, landing surface and grade. Indoors, intersect the new flight with the original practice wall or bowed screen and calculate the return in the checked room. The fixed tee area stays level. Grade and surface describe the landing model only. Distant terrain, weather visuals and grass in the original camera meshes are unchanged.
4. Compose private OpenUSD layers on the **coupled-7i-1** reference with a new clock, optics, lighting, static props, the checked skinned golfer, actual club transform and updated ball path. Keep the release intact. Simulate the same 37 exposures at 960 × 540 as the 2:1 analysis path from the nominal 1920 × 1080 sensor. [Camera and labels](LEAD-CAMERA.md) describes the standard and close mounts, moving row times and visibility.
5. Render and audit in an isolated directory. An OpenGL inspection pass draws the venue, golfer and moving equipment using depth testing, diffuse preview colors and simplified lighting. It omits the RTX texture, path tracing and device processing. Its separate ID buffer checks for the ball or head within one pixel of each projected landmark during the row exposure. This can see a nearby part of the head even if the exact striking point is hidden. Keep RTX visibility unknown until independent render masks can verify it. Neither backend grants approval to train a production model.

## Check proposals on the saved pilot

With the [Rust CLI](RUST-IMPACT.md#build-and-check), point `CLIPS` at the saved pilot clips and `SWIFT_BRIDGE` at the original unweighted Swift detector executable. The scorer reads train and development samples, counts excluded test clips and requires a new private report path. The historical pilot reproduced all 17 eligible clips and excluded five test clips.

```sh
lead proposals "$CLIPS" "$SWIFT_BRIDGE" "$RUN/components.json"
```

## Repeat privately

Build the [Rust CLI](RUST-IMPACT.md#build-and-check) and install a native OpenUSD `usdcat` executable. The local renderer uses the macOS OpenGL framework. The [private Lead package](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/2bbea15b6fae226dffc55dca1636b33603eebcb5/docs/LEAD-RTX.md) must include the pinned Release and Variants. The reader checks the motion plan, rig, venue assets, derivatives and landmark table before use. The [original implementation](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/176896f90815bb9222203a8adfaeb4d6b4e931ce) remains available for historical comparisons.

Set `PACKAGE` to the checked bag, `RUN` to a fresh private directory outside Git, `PATHS` to the ordered list of raw TrackMan exports and `LAST` to the final recording date in ISO format. Set `SWIFT_BRIDGE` to the unweighted Swift proposal executable. Exclude held-out recordings from fit inputs during development. Score new sessions against frozen models before fitting again.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml pilot::
mkdir -m 700 "$RUN"
printf '%s\n' '{"tsi3":"combined","stealth_plus":"combined","pro241":"residual_load"}' > "$RUN/scenarios.json"
lead evidence "$PATHS" "$RUN/evidence"
lead fit-scenes "$RUN/evidence" "$PATHS" "$LAST" "$RUN/scenarios.json" "$RUN/fit"
lead pilot "$PACKAGE" "$RUN/fit" "$RUN/stages" --practice
lead pilot-check "$PACKAGE" "$RUN/fit" "$RUN/stages"
lead pilot-render "$PACKAGE" "$RUN/fit" "$RUN/stages" "$RUN/review"
lead proposals "$RUN/review/clips" "$SWIFT_BRIDGE" "$RUN/components.json"
```

The default seed is 2930. Two repeats yield 24 hits, plus eight paired misses with `--practice`. Use `--seed N` and `--repeats N` to vary the plan. A rejected launch normally stops generation. `--record-rejections` preserves the rejected IDs and reasons. The collection index is written only at completion. Reopening checks the schedule, model receipt, content hashes, physical tracks, camera and composed rig before drawing. Use `pilot-render ... --limit 1` for a single-clip smoke test. Keep the collection and package in the same relative positions.

The example deliberately freezes an exploratory combination. To reproduce the strict development selection, use choices.json from the response study instead. Keep the same seed and use separate output directories for the generator's `--mode control`, `--mode speed` and `--mode response` comparisons. The comparison baseline has a complete-label impact fit and a separate partially supervised fit for velocity. Only the complete-label fit is used for the head comparison. Unsupported hands and missing outputs remain visible in coverage.

The final command is a **proposal check** with the unweighted [Swift bridge](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/2bbea15b6fae226dffc55dca1636b33603eebcb5/docs/LEAD-TEMPORAL.md). It takes a path to the trusted built executable, withholds test targets and excludes Home. Supply the synthetic resting ball center and diameter, relative frame clock and assumed readout alongside unmarked pixels. Associate the returned 103-feature candidates with visible eligible positions. This measures availability of a nearby proposal. It does not train the detector, test a live address lock or establish launch accuracy.

## Review boundaries

- Each generated scene folder includes scene.usda, scene.json and trajectory.json. Keep relative paths to the checked package. The stage covers ticks 310–350. The camera captures ticks −12 through +24 around contact tick 324 with a variable trigger phase. Sidecars carry the 3D motion through rest, event knots and source delivery. Club matrices map local tool to stage space using USD row vectors. The signed forward/right/up world is mirrored into the stage along Y. The synthetic launch and spin are simulator diagnostics only. Never feed them into the image network or the real-only regulation spin model.
- The manifest separates primary clips from Home obstruction diagnostics. Every alteration of a motion inherits its original suffix split. Use a fresh camera seed range and audit the combined corpus when adding batches. Increase `--repeats` for more cameras and environments. Repeating a swing cannot create another golfer or an independent strike distribution. A failed scene stops the run unless `--record-rejections` is set, which preserves the rejection and reason in collection.json.
- The retail head scenarios still use the checked driver and 7-iron **visual proxies**. The incoming motion and original follow-through are prescribed. Shaft response affects the impulse but does not reskin the hands, deform the face or synthesize new shaft motion. Two head profiles applied to the same mesh supply different mechanical hypotheses, not visually identifiable equipment. Add verified mesh and launch coverage before broad training.
- Keep test labels out of model selection and retain negative and no-read sequences. See [RTX preflight and capture](LEAD-CAMERA.md#check-and-capture-a-layered-scene). Validate lighting, motion, visibility masks, exposure, physical ground alignment and real phone scale before any release change. A check on a local GPU does not execute Isaac Sim.

## New data

Use the original [prospective comparison](ARCHITECTURE-STUDY.md) first. Next, use the [Rust scorer](RUST-IMPACT.md#score-a-later-date), keep the head state frozen and supply a file listing only new exports from later dates.

```sh
lead evidence "$NEW_PATHS" "$RUN/new-recordings"
lead score-new "$RUN/fit" "$RUN/new-recordings" "$RUN/score-next.json"
```

The second comparison holds the flight law fixed, includes no-reads and reports landing only for paired launches. Read the two driver scenarios on the same set of observations. An unlogged club is never assumed to match the named head. Record club model, loft, movable weights, ball, camera calibration, strike marks and conditions independently. After scoring, append the newly verified evidence and refit into a new directory. Never overwrite an earlier evaluation snapshot.
