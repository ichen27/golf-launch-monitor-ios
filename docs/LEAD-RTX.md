# Ultra Wide Lead video generation

> **Historical 0.5× study.** Use [Lead Main](LEAD-MAIN.md) for new captures, generation and fitting. Reproduce this study at [the archived revision](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/176896f90815bb9222203a8adfaeb4d6b4e931ce).

[Training coverage and held-out results](LEAD-RESULTS.md) · [First session on iPhone](FIELD-LIVE-3D.md#first-session-with-the-ultra-wide-camera)

These are early-impact training bursts rendered from the [coupled seven-iron release](OMNI-FULL-SCENE.md). A clip covers the approaching club face, ball at rest and the first 100 ms of flight or a practice swing. There are 37 consecutive frames from tick −12 to +24 at 240 Hz. They do not measure a complete flight or rollout.

## Camera model

The target is the physical iPhone Ultra Wide in landscape at 1920 × 1080 and 240 fps. The 106.2007° horizontal field of view comes from its reported high-speed formats. Dimple analyzes a 960 × 540 luma raster. The renderer uses that resolution directly with a centered rectilinear camera and a 360.39 px focal length. This models the analysis grid without reproducing the full-resolution optical pipeline.

The camera is 0.72–1.43 m high, 0.8–1.5 m to the side and 0.05–0.43 m downrange, with 33–66° of downward pitch and up to 5° of roll. A historical Main Lead mount guided those ranges. The projected address must fall within x 240–420 and y 200–365, with a nominal diameter of 7–16 pixels. The position of the contact within a frame varies by ±0.45 tick. A 0.25–3.5 ms exposure and 0–3.5 ms row readout use at least three sharp RTX subframes with per-row overlap weights. Light-dependent luma noise is added after integration.

Fast balls in the original three-sample long exposures can appear as several separated images, especially on a moving row. The label gives the exposure midpoint for that row. Use `--dense-shutter` for new long exposures to limit subframe spacing to 0.25 ms. This increases render cost. Compare repeat renders in separate directories and keep each seed only once in a training corpus.

No real Ultra Wide shots were available for this design. Lens distortion, device processing, sensor response, low-light behavior, actual readout and the app's downsampling still need field validation. Synthetic read rates do not establish performance on the phone.

## Sources and splits

Each package holds 52 related right-handed motions. The same underlying golfer and original swing supply all variants. Driver, 3W, 5W, 4i through 9i, PW, GW, SW and LW use club-specific lengths and lofts with approximate head geometry. A modified pose maintains hand contact. Arc Lab computes launch from the delivered face and speed. A failed indoor collision check excludes that motion from the affected room. The outdoor trajectory is shifted to the appropriate tee height during this short window. The setup does not validate carry from a raised tee.

- Base gaps under the ball are 0, 9, 12, 14, 16 and 20 mm depending on club. The raised package solves four more gaps per club. Driver uses 12, 17, 23 and 27 mm, fairway woods use 5, 8, 10 and 12 mm, and irons and wedges use 3, 5, 7 and 8 mm. A third package puts 23 and 27 mm gaps on the two training driver motions and 17 and 19 mm on the two training wood motions. The fourth package covers the 35 mm Driver default and 40 mm on both training and unseen motions. It solves a 20 or 24 mm impact sole clearance by adjusting posture while keeping the feet planted. Each solve checks face contact, hand alignment and sole clearance throughout the swing.
- The four venues are Fairway, Range, Home and Bay. Lighting uses bright, day, dim, dark and twilight intensities. The sofa in Home can obscure a projected ball or club. This venue is held back as a separate diagnostic. White, yellow, lime, orange, pink and blue ball materials vary independently of the trajectory. All balls are regulation diameter, 42.67 mm. Clothing, spare balls and light noise vary.
- A practice swing moves the golfer and club laterally by 0.21 m and holds the ball still. The launch is absent. The delivery record describes the source motion. Its contact fields are inapplicable to a miss.
- Each motion ID stays in one split across cameras, lighting and tee heights. Suffixes 0 and 1 train the detector, 2 supplies development data, and 3 is reserved for testing. These splits separate tempo and aim variants on one rig. They do not represent independent golfers. Report the retrieved split inventory, including practice swings and missed launches.

## Prepare and verify privately

Use the [Python setup](../README.md) with OpenUSD, NumPy and SciPy, plus the matching Arc Lab checkout and Node. Start with four fresh package directories each containing its own exact copy of the checked Release. Use the same source throughout. Keep private recordings, camera profiles, TrackMan data and weights off the GPU host.

```sh
python -m vision.omni_eval "$BASE/Release"
python -m vision.omni_eval "$RAISED/Release"
python -m vision.omni_eval "$HIGH/Release"
python -m vision.omni_eval "$DRIVER/Release"
for venue in Fairway Range Home Bay; do
  python -m vision.app_rtx "$BASE/Release" "$PROFILES" probe \
    --venue "$venue" --views lead --check-only
done
python -m vision.sweep_plan "$BASE" "$ARC"
python -m vision.sweep_plan "$RAISED" "$ARC" --lead-tees
python -m vision.sweep_plan "$HIGH" "$ARC" --lead-high-tees
python -m vision.sweep_plan "$DRIVER" "$ARC" --lead-driver-tees
python -m vision.lead_rtx "$BASE" probe Bay --size 4 --check-only
LEAD_SCENE_PACKAGE="$BASE" python -m unittest tests.test_lead_rtx tests.test_lead_video tests.test_lead_rtx_audit
```

The camera-profile check uses the [historical Lead recording clock](DIMPLE-CAPTURE.md) locally. The training clock is synthetic. The renderer verifies the original scene, all variant file hashes, wrist gaps and sole heights. The committed face table holds nominal local sweet spots from `video_club_assets.sweet_spot(club, False)`. Rerun its consistency test after changes. The trainer and renderer pin the four variant manifests. A different digest requires an independent asset and trajectory review.

## Render and transfer

For standalone video packaging keep `omni_eval.py` and `shared_rig.py` beside `lead_video.py`. Copy the authorized synthetic Release and Variants to each remote package. Put these files together beside the package directories on the Isaac Sim 6.0.1 worker.

```sh
cp vision/{lead_rtx.py,lead_video.py,lead-faces.json,sweep_rtx.py,expansion_rtx.py,flight_optics.py,app_rtx.py,app_shutter.py,omni_eval.py,omni_exposure.py,omni_swing_capture.py,shared_rig.py,venue_contact.py,video_club_render.py} "$RUNNER/"
```

Use Isaac Sim's Python launcher. Point each process at one visible GPU and one venue. Inspect the sparse, unmarked PNGs for camera orientation, club approach, contact, ball motion, lighting and barriers before running a full batch. Probes are excluded from the training inventory.

```sh
"$ISAAC/python.sh" "$RUNNER/lead_rtx.py" "$BASE" "$OUT/probes" Bay --size 1 --probe
"$ISAAC/python.sh" "$RUNNER/lead_rtx.py" "$RAISED" "$OUT/probes" Bay --start 10000 --size 1 --probe
"$ISAAC/python.sh" "$RUNNER/lead_rtx.py" "$HIGH" "$OUT/probes" Bay --indices 20303 --probe
# After visual verification of each venue and package
"$ISAAC/python.sh" "$RUNNER/lead_rtx.py" "$BASE" "$OUT/data" Bay --size 2 --groups 4 --rgb
"$ISAAC/python.sh" "$RUNNER/lead_rtx.py" "$RAISED" "$OUT/data" Bay --start 10000 --size 2 --groups 4 --rgb
"$ISAAC/python.sh" "$RUNNER/lead_rtx.py" "$HIGH" "$OUT/data" Bay --indices 20303,20387,20609,20181,20780,20996 --rgb
```

The renderer enforces indices 0–9999 for base, 10000–19999 for raised, 20000–29999 for high tees and 30000–39999 for the 35 and 40 mm Driver package. Use `--indices` with a comma-separated list or a quoted JSON array to generate one take per batch in the supplied order, all in one process. For contiguous groups, use `--start`, `--size` and `--groups`. Plan disjoint indices across all workers at a venue, including the interior of each contiguous group. Check the selected motion IDs and split with `--check-only` first.

Each completion writes a digest and two identical files, manifest.json for inventory and complete.json as the final marker. NPZ holds lossless luma in `frames` and optional full-range BT.601 centered 4:2:0 CbCr in `chroma`. The sensor image contains no tracer, coordinate guide or reference mask.

Use Python, NumPy and FFmpeg with libx264 for transport. Run the packer on a completed collection or use `--watch` while rendering. Creating a file named STOP in the output directory ends the watcher after its current set of batches.

```sh
python vision/lead_video.py "$OUT/data" "$OUT/compressed" --qp 13 --workers 2
```

Each tar contains one batch of H.264 MP4 movies, their manifests, the original metadata and a receipt of movie and decoded Y hashes with compression error. At QP 13 the inputs are lossy. The packer uses full-range codes, measures every decoded movie and rejects excessive error. Keep the original tar digests separately. Transfer and verify them, extract into a fresh directory, and run the audit locally before training.

```sh
python -m vision.lead_rtx_audit "$UNPACKED" "$OUT/coverage.json" --verify-video
# After candidate selection, when Home batches are present
python -m vision.lead_rtx_audit "$UNPACKED" "$OUT/home.json" --home --verify-video
```

This checks source and video digests, frame dimensions, blank frames, disjoint motion families, camera transforms, frame and row times, projected ball and face positions, contact spacing, club speed and early-flight consistency. Each report counts only completed, retrieved captures. Default coverage includes Bay, Fairway and Range. The Home report contains only the held-back venue. Projected points passing the frame and time masks can still be occluded. Independent first-frame, contact and departure inspection remains important.

## Reading a manifest

Coordinates are in metres relative to the ground under the resting ball, with X downrange, Y right and Z up. Camera axes are right, up and forward. Pixel indices start at the upper left. Each row of `ball_px` contains the projected center and nominal diameter. Each row of `club_px` contains the projected rigid face sweet spot. Corresponding 3D positions are `centers_m` and `club_m`. Per-landmark row times are `ball_row_ticks` and `club_row_ticks`. Off-image points remain unclipped. A −10000 sentinel means the point is behind the camera.

The clock advances one tick per frame. `impact_tick` is the fractional strike time, or the intended closest approach for practice swings. `first_contact_tick` gives the indoor wall or screen contact in the same clock where applicable. Exclude exposures that straddle impact or a wall from airborne supervision. Calibration and timing inputs are separate from the label channels. Launch, delivery, per-frame positions and event times must stay out of the image model's input.
