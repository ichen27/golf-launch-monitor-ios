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

Use Python 3.13, the repository dependencies, OpenCV, OpenUSD, Node 24, FFmpeg and the [Arc Lab checkout](FAIRWAY-DIVOT.md) matching the three source hashes in level.json. Use a private working directory. Place an unmodified copy of the coupled release under PACKAGE/Release. Omit the monitor input reference.json. Retain original notices. Set PROFILES to the three original recording profiles on the Mac, built as in [camera capture](DIMPLE-CAPTURE.md). They validate the local app path and must stay off the renderer.

```sh
python -m vision.omni_eval "$PACKAGE/Release"
for venue in Fairway Range Home Bay; do
  for view in behind trail lead; do
    python -m vision.app_rtx "$PACKAGE/Release" "$PROFILES" probe --venue "$venue" --views "$view" --check-only
  done
done
python -m vision.expansion_plan "$PACKAGE/Release" "$ARC_LAB" "$PACKAGE/Variants"
EXPANSION_PACKAGE="$PACKAGE" python -m unittest discover -s tests -p 'test_expansion*.py'
```

Send only the private synthetic package and the render code to an authorized Isaac Sim 6.0.1 RTX host. For standalone execution copy expansion_rtx.py plus the eight modules named in [camera capture](DIMPLE-CAPTURE.md). Use the host's Isaac Sim Python. This path uses the verified release cameras and synthetic timing. The local recording checks do not supply its poses or timing.

```sh
./python.sh expansion_rtx.py "$PACKAGE" "$OUT/probe" --probe
```

Inspect the sparse colour probe for orientation, ball and club motion, shading, timing and barriers in each venue. Stop on an unexpected rig or viewpoint. Then run the following and preserve each DONE line's manifest hash separately from the returned directories.

```sh
./python.sh expansion_rtx.py "$PACKAGE" "$OUT/batch"
```

## Fit and replay locally

Copy the checked batch into STUDY/batch. Use the [Swift bridge and baseline](LOW-LIGHT-3D.md) built from the specified source. Set MARKERS to the unlabelled video roster and VISIT to its archived recording root. Set FAIRWAY, RANGE, HOME_SHA and BAY to the four independently recorded manifest digests. Only load model weights you trust. Use fresh output directories.

```sh
python -m vision.flight_field inventory "$MARKERS" 2026-12-20 "$STUDY/Field/inventory.jsonl"
python -m vision.expansion_fit "$PACKAGE/Release" "$BRIDGE" "$STUDY/Field/inventory.jsonl" "$STUDY/Model" \
  --plan "$PACKAGE/Variants/plan.json" --replay \
  --render "$STUDY/batch/Fairway" "$FAIRWAY" --render "$STUDY/batch/Range" "$RANGE" \
  --render "$STUDY/batch/Home" "$HOME_SHA" --render "$STUDY/batch/Bay" "$BAY"
for arm in v2-paired expanded; do
  weights="$BASELINE"
  if [ "$arm" = expanded ]; then weights="$STUDY/Model"; fi
  output="$STUDY/Field/$arm"
  python -m vision.flight_field predict "$VISIT" "$MARKERS" "$weights" "$BRIDGE" "$output"
  python -m vision.flight_field score "$VISIT/Shot-matches.csv" "$output" --centers "$VISIT/Analysis/centers.csv"
done
python -m vision.flight_bearings "$STUDY/Field/v2-paired" "$VISIT/Analysis/centers.csv" "$BRIDGE" "$VISIT/Shot-matches.csv" "$STUDY/Field/bearings"
python -m vision.expansion_report "$STUDY" "$BASELINE" "$STUDY/Report"
```

Open Report/index.html alongside its frames directory. The separate bearings diagnostic replaces camera detections with reviewed pixel centres, omits diameters and supplies uniform weight. It tests the geometry conditional on those inputs. It is excluded from both model results. Keep private images, reports, weights, per-shot references and identifiers outside source control.
