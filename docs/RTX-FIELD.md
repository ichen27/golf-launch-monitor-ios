# Omniverse delivery variations and iPhone replay

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The question is whether adding new NVIDIA RTX exposures improves the airborne ball estimates on existing iPhone recordings. The baseline is the [paired optical study](LOW-LIGHT-3D.md). Use the same cameras, image dimensions, proposal rules, brightness selector, confidence gates and Swift build for both detectors. This is a development comparison. It changes neither the installed application nor its bundled weights.

## Scope and accounting

* The only source actor is the checked [coupled seven-iron rig](OMNI-FULL-SCENE.md). Four synthetic deliveries share that motion family. The iron and pitching wedge each have two tempo and aim variants. The wedge has its own head, shaft, contact normal and mass. Pose adjustment keeps the ankle locations and solves the knees for the shorter club. The trajectories use the actual delivered face geometry and Arc Lab impact profiles. Motion is kinematic. Shaft recoil and dynamic turf displacement are omitted.
* Fairway, Range, Home and Bay use their original environments. Shots rotate among the original, quarter and one-sixteenth light intensities, with a white ball throughout. These are relative settings. The design covers each delivery and venue at all three brightness levels across the grid. It cannot isolate light from venue for an individual swing.
* A new launch gets a complete level-ground flight solution, including landing and roll. The training window ends at 100 ms. Indoors, the ball meets the practice pad or curved simulator screen with an assumed return. Samples touching or following the barrier are withheld from supervision. An outdoor terrain-specific rollout is outside these labels.
* Every delivery is rendered in all three positions, synchronously, at 960 × 540. Behind is rotated only for display. Each of the 27 frames uses three sharp samples over 1 ms and a synthetic global shutter at 240 Hz. The resting ball is 42.67 mm across. No guide, path marker, review overlay or held frame enters the estimator.
* Keep the entire synthetic actor family in training. Retire the related, previously viewed Fairway clip from scoring this experiment. Reuse the paired study's 240 optical training deliveries, separate 240 velocity examples, and separate 48 optical development launches and 12 stationary controls. Automatic selection uses the pre-strike image. Only the selection of training examples changes. Treat previously viewed phone sessions as development data.
* Use a standalone field inventory and check it together with synthetic examples before fitting. Unverified camera pose is a limitation of the experiment. Do not fit corrections to the monitor answers. Require matching image hashes, timestamps, initial setup and a complete join on the video identifier, camera, event and time. Compare both overall coverage and errors on common resolved attempts.

## Build and check the assets

Use stable Rust, OpenUSD, Node 24, FFmpeg and the [Arc Lab checkout](FAIRWAY-DIVOT.md) matching the three source hashes in level.json. Use a private working directory. Place an unmodified copy of the coupled release under PACKAGE/Release. Omit the monitor input reference.json. Retain original notices. Set PROFILES to the three original recording profiles on the Mac, built as in [camera capture](DIMPLE-CAPTURE.md). They validate the local app path and must stay off the renderer.

```sh
lead omni-eval "$PACKAGE/Release"
for venue in Fairway Range Home Bay; do
  for view in behind trail lead; do
    lead app-rtx "$PACKAGE/Release" "$PROFILES" probe --venue "$venue" --views "$view" --check-only
  done
done
lead expansion-plan "$PACKAGE/Release" "$ARC_LAB" "$PACKAGE/Variants"
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::flight_study::expansion::
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::variants::tests::
```

Send only the private synthetic package and the Rust tool to an authorized RTX host. Follow [camera capture](DIMPLE-CAPTURE.md) to run the local Kit render service. The expansion uses the verified release cameras and synthetic timing. The local recording checks do not supply its poses or timing. The commands below reproduce the historical three-view study at 960 × 540. Use [Lead Main](LEAD-MAIN.md) for new 1× Lead recordings and renders.

```sh
lead expansion-rtx "$PACKAGE" "$OUT/probe" --check-only --probe
lead expansion-rtx "$PACKAGE" "$OUT/probe" --kit-port "$PORT" --probe
```

Inspect the sparse colour probe for orientation, ball and club motion, shading, timing and barriers in each venue. Stop on an unexpected rig or viewpoint. Then run the following and preserve each DONE line's manifest hash separately from the returned directories.

```sh
lead expansion-rtx "$PACKAGE" "$OUT/batch" --kit-port "$PORT"
```

Use `--prepare` in place of `--kit-port "$PORT"` to stage the composed layers and requests. After rendering every request, supply a new output directory and `--from BATCH` to validate and integrate those frames. Automated tests check the local protocol with a test server, OpenUSD composition against the four original venues, and the archived captures and metrics. The Rust acquisition path still needs a live Kit comparison on RTX hardware.

## Check the archived field panels locally

Build the [Rust CLI](RUST-IMPACT.md). Set MARKERS to the unlabelled video roster, VISIT to the archived recording root and STUDY to the experiment containing both frozen panels. Use a fresh WORK directory. The scorer checks the digest of each prediction file before opening the monitor reference. Detector fitting and prediction remain retired.

```sh
lead flight-field inventory "$MARKERS" 2026-12-20 "$WORK/inventory.jsonl"
for arm in v2-paired expanded; do
  lead flight-field score "$VISIT/Shot-matches.csv" "$STUDY/Field/$arm" \
    --centers "$VISIT/Analysis/centers.csv" --out "$WORK/$arm"
done
lead expansion-report "$STUDY" "$STUDY/Baseline" "$WORK/report"
```

Open the private `report/index.html` next to its `frames` directory. This export requires the original `Scene/Variants`, `Scene/Release`, `batch`, `Field` and `Model` directories. It checks the plan and every capture receipt against the archived experiment before writing 1,296 stills. The common panel contains only attempts resolved in both arms. Totals retain the failed and tentative reads. The 20 attempts without usable recordings remain separate.

The separate bearings diagnostic requires the **exact Swift executable** recorded in the original panel's freeze.json. A new build of the same source can have a different digest. Preserve the original receipt. If the binary is unavailable, inspect the saved diagnostic instead.

```sh
lead flight-bearings "$STUDY/Field/v2-paired" "$VISIT/Analysis/centers.csv" \
  "$BRIDGE" "$VISIT/Shot-matches.csv" "$WORK/bearings"
```

This diagnostic replaces detections with reviewed pixel centres, omits diameters and supplies uniform weight. It tests the geometry conditional on those inputs. It is excluded from both model results. Keep private images, reports, weights, per-shot references and identifiers outside source control.
