# An indoor 7-iron swing beside an iPhone recording

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The comparison shows two golfers at the same camera angle, with the two clips aligned at estimated contact. Start by watching how the club sits behind the ball. On the quarter-speed pass, compare the backswing, elbow bend and the height of the hands. The final pass slows the 133 ms contact window to 1/16 speed and holds on impact. Dimple crops both panels to the same left two thirds of the sensor. The upper part of the backswing leaves that field of view.

This is a private visual evaluation. The same recording helped set up the scene, so it cannot establish accuracy on unseen golfers or rooms. Nothing from the comparison enters a training set. The [previous synthetic study](OMNI-RTX.md) has publicly viewable examples of the earlier rig.

## Sources and limits

- The [3DPEOPLE scanned model](https://3dpeople.com/en/) supplies skin weights, a clothed body, facial detail and a diffuse texture. The [30017 evaluation edition](https://3dpeople.com/en/product/30017-vivian/) is restricted to evaluation. Review the [terms](https://3dpeople.com/en/terms-and-conditions/) before obtaining it. The repository contains no human mesh, texture, derivative rig, video showing the scan or source recording. A new license review is required before using character assets for model training.
- One [MultiSenseGolf](https://doi.org/10.7910/DVN/LCCLLW) inertial recording drives the [body motion](OMNI-MOCAP.md). Its subject differs from the iPhone golfer. Shoulders, elbows, feet and grip need retargeting. The club and launch come from a separate simulated shot. The 7-iron keeps its simulated path within 80 ms of contact. Timing a body to a shot cannot verify measured club speed, spin or impact.
- A [two-handed grip](OMNI-HANDS.md) replaces the relaxed fingers of the scan. The left glove holds the upper handle, the right little finger overlaps the lead index and two articulated cuffs connect the wrists to the forearms. The grasp stays fixed in the club frame. Wrist placement, finger pressure and contact between soft tissues have no direct measurements.
- The [phone prescription](OMNI-DEVICE.md) uses the recording's rear camera, exposure, field of view, calibrated pose and presentation times. It assumes a centered principal point. The geometry of this room cannot identify lens distortion or rolling shutter time. Both corrections remain off. A physical lens check still needs a camera calibration target across the frame and a separate scan-time measurement at the same capture settings.
- Floor rays estimate the small mat's four corners. The remaining room, including furniture, is modeled from observation. The floor uses [Laminate Floor 02](https://polyhaven.com/a/laminate_floor_02), under [CC0](https://polyhaven.com/license). The practice turf reuses the [ambientCG maps](../examples/omniverse/fidelity/maps/) from the prior study. The ball is a 42.67 mm orange sphere. The recording shows a foam ball. The simulation does not reproduce foam compression, mat movement or a wall collision. The clip ends 67 ms after impact.

## Private reproduction

Use the [Rust Lead CLI](OMNI-FULL-SCENE.md) to extract a Z-up rest mesh in metres. The importer uses ufbx, with no external texture or animation loading. It validates the skeleton, normalized weights, face-corner UVs and cuff trim before creating a private NPZ. Keep the source and all derivatives in the licensed workspace. The standard tests use an independent two-triangle synthetic sample after trimming. Only the opt-in test below uses the private package.

The retired comparison generator is available for offline regression as [`render::comparison::archive`](../rust/lead/src/video_club/render/comparison.rs). Use the event file, Arc Lab path, screened manifest, device prescription and a fresh private folder to produce the six JSON plans before adding the room maps and rig. The optional timing input selects exactly one screened shot. The 205-key sequence preserves the archived camera and club clock. Install the Rust scorer and assembly commands with `cargo install --locked --path rust/lead`.

Use a private working directory outside the checkout. Install OpenUSD, FFmpeg with libx264 and an RTX host with Isaac Sim 6.0.1. Prepare the [motion manifest and Arc Lab](OMNI-MOCAP.md) and a verified [device case](OMNI-DEVICE.md). Set `CASE`, `IMC_MANIFEST`, `ARC_LAB_ROOT` and `ASSET` to their local paths. Set `ASSET` to the directory containing the unpacked FBX and diffuse map. The rig import expects the 30017 skeleton and one texture atlas.

```sh
umask 077
work=$(mktemp -d)
pack="$work/package"
mkdir -p "$pack/maps"
node vision/omni_events.mjs > "$work/events.jsonl"
lead omni-device "$CASE" > "$work/device.json"
lead omni-pair "$work/device.json" "$CASE/swing.mov" "$work/check" --crop-check
lead omni-scan-export "$ASSET/30017_w_Vivian.fbx" "$pack/rig.npz"
cp "$ASSET/30017_w_Vivian_D_8k.jpg" "$pack/maps/albedo.jpg"
cp examples/omniverse/fidelity/maps/{Grass005_1K-JPG_Color,Grass001_1K-JPG_NormalGL}.jpg "$pack/maps/"
curl -fLsS https://dl.polyhaven.org/file/ph-assets/Textures/jpg/2k/laminate_floor_02/laminate_floor_02_diff_2k.jpg -o "$pack/maps/wood.jpg"
lead omni-grasp "$pack/grasp.npz"
DIMPLE_PRIVATE_RIG="$pack" cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib -- venue::omni_render::scan:: --include-ignored
```

Inspect the crop sheet locally. Check that the fixed crop excludes bystanders in every selected frame. The chosen scene requires the pilot's indoor 7-iron setup. A different room, mat or camera needs its own geometry and crop review.

Mount only the private package at `/in` and an empty results directory at `/out` on a single-user RTX machine under your control. Retain the phone footage, prescription, motion source, case metadata and labels locally. Install `lead` on the renderer and start its [Kit render service](LEAD-CAMERA.md).

```sh
: "${KIT_PORT:?Set KIT_PORT to the local Kit render service port}"
lead omni-pathtrace /in/shot.json /out/first probe --spp 12 --kit-port "$KIT_PORT"
lead omni-pathtrace /in/shot.json /out/course motion --motion /in/swing.json --spp 16 --scale 2 --panels 6 --kit-port "$KIT_PORT"
lead omni-pathtrace /in/native.json /out/burst burst --spp 12 --panels 6 --kit-port "$KIT_PORT"
lead omni-pathtrace /in/shot.json /out/grip motion --motion /in/grip.json --spp 32 --scale 2 --panels 6 --kit-port "$KIT_PORT"
```

Return the output folders to `$work/results` on the local machine. Check the render reports and video stream. The comparison includes 205 time samples, starting at 120 fps and rising to 240 fps through impact. Sixteen of those frames use the recorded presentation offsets, each with eight shutter samples integrated at 1920 × 1080 before H.264 encoding. Frames outside that narrow burst use sharp renders. The presentation itself is a 30 fps MP4 with holds and replays.

```sh
cp "$pack/native.json" "$work/results/burst/plan.json"
cargo run --locked --manifest-path rust/lead/Cargo.toml -- omni-phone "$work/results/burst" "$work/phone"
lead omni-pair "$work/device.json" "$CASE/swing.mov" "$work/export" \
  --folder "$work/results/course" --burst "$work/phone/decoded.npy"
ffprobe -v error -show_streams "$work/export/comparison.mp4"
```

Open `comparison.mp4` for playback, `comparison.png` for the address and impact pair, and `timing.json` to inspect source frame selection. Keep those files and the two individual stills private. The scene's contact screen checks the simulated club against the hitting surface. It grants no permission to use the asset. The render-only flag blocks the labeled capture and answer-mapping paths.

## Measuring the visible difference

For a second video with matched edge softness, use a new destination and add `--match-edges` to the pairing command. The optional step uses the first address pair at full native resolution, after the identical horizontal crop. It searches for a single Gaussian blur in display RGB that brings the median 10–90% transition width of isolated rendered edges closest to the phone's. It holds the selected value fixed during the entire swing and measures the result again at contact. The title identifies this version. Neither the iPhone panel nor the original renders change.

This setting reflects the scene, lighting, codec, sharpening and focus in one recording. It cannot isolate the optical point spread function. Both videos use the same simulated exposure around impact. Their only intentional difference is the extra presentation blur and its disclosure in the header. The person, clothing, club delivery, room lighting and ball response still differ.

## Verification

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml omni_stage::
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib video_club::render::
bash ci/run.sh
```

The private tests use `DIMPLE_PRIVATE_RIG`, `IMC_MANIFEST`, `ARC_LAB_ROOT` and `DIMPLE_OMNI_EVENTS`. A standard checkout can test the camera math, phase constraints, mesh orientation, frame pairing and timing against generated fixtures. OpenUSD, scikit-image, OpenCV, Pillow and private inputs enable additional cases.
