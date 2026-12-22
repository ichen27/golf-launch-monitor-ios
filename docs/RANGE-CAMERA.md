# Inspect a seven-iron delivery from a phone camera

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

This development study holds one [neutral golfer and swing](SWING-AXIS.md) fixed in a synthetic practice bay. Five daylight presets and four shutter settings give 20 views of the same strike. Use the inspector to see when the face obscures the ball, when the club blurs and whether a projected position lines up with the image. The 20 variations share one motion and belong in the same dataset split.

## Make a private study

Use the repository's Python environment with NumPy, SciPy, Pillow, OpenCV, OpenUSD and FFmpeg with libx264 and ffprobe. For GPU capture use the Isaac Sim Python interpreter and a compatible NVIDIA RTX machine. The headless path targets Isaac Sim 6.0.1. Prepare the neutral Study directory and a reviewed landscape development clip as described in [swing setup](SWING-AXIS.md) and [camera reconstruction](OMNI-DEVICE.md). The paired review expects the original development camera framing and an orange ball. Set CASE to the authorized recording directory.

Run from the repository root with fresh output folders. Keep phone recordings, camera metadata, poses and study outputs private. Use a scratch directory outside the checkout for RUN.

```sh
umask 077
mkdir -p "$RUN/input/animated" "$RUN/input/assets"
cp Study/shot.json "$RUN/input/"
cp Study/animated/Iron.usdc "$RUN/input/animated/"
cp Study/assets/blue_R.usdc Study/assets/7i_R.usdc "$RUN/input/assets/"
python -m vision.omni_device "$CASE" > "$RUN/phone.json"
python -m vision.range_camera "$RUN/phone.json" "$RUN/input/plan.json"
python -c 'import sys; from vision.range_venue import prepare; prepare(sys.argv[1])' "$RUN/input"
cp vision/{range_capture,range_venue,swing_stage,omni_stage,video_club_render,video_detail_course}.py "$RUN/input/"
python -m vision.range_stage "$RUN/input" "$RUN/Scene"
```

The default maps come from the [asset inventory](../examples/omniverse/fidelity/maps/SOURCES.md). Pass a higher-resolution radiance file to `prepare` via its hdr argument if available. The sky uses a fixed panorama with bright peaks limited so the movable sun creates the main cast shadow. The mat, apron, ball rack, range markers and terrain are modeled at metre scale. Open Scene/Range.usdc with its sibling folders intact. Select Camera for the reconstructed view or Overview for the whole golfer. Change the daylight variant on /World. The saved stage references animated meshes. The capture script evaluates the same skin and rigid club at each fractional time.

Copy only the curated input folder to the render host. With the Isaac Sim interpreter in ISAAC_PYTHON, first check the framing and lighting, then capture to a fresh directory. Return the resulting burst directory to RUN. For a separate wide shot of the full swing, run the optional overview pass and put Swing.mp4 in RUN. It samples at 60 Hz and plays at half speed.

```sh
"$ISAAC_PYTHON" input/range_capture.py input proof --probe --scale 2 --spp 6 --steps 2
"$ISAAC_PYTHON" input/range_capture.py input burst --scale 2 --spp 4 --steps 2
"$ISAAC_PYTHON" input/range_capture.py input wide --overview --lights sun --scale 2 --spp 4 --steps 1
ffmpeg -framerate 30 -i wide/sun/%03d.png -an -c:v libx264 -pix_fmt yuv420p -crf 14 -movflags +faststart Swing.mp4
```

On the original host, keep the evidence separate from estimator inputs. Check that burst/complete.json matches the original shot and plan. Use byte-identical animation and equipment files for the capture and label exports. The inspector reads plan.json from the study root.

```sh
cp "$RUN/input/plan.json" "$RUN/plan.json"
python -m vision.range_camera "$RUN/input/plan.json" "$RUN/conditions" --frames "$RUN/burst"
python -m vision.range_labels Study "$RUN/input/plan.json" "$RUN/answers" --clip "$RUN/conditions/sun-baseline/clip.mp4"
python -m vision.range_reference "$CASE" "$RUN/conditions" "$RUN/comparison" --hero sun-baseline
python -m vision.range_review "$RUN" "$RUN/Review"
python -m unittest discover -s tests -p 'test_range*.py'
```

Keep the review private. The paired video includes a crop of the original recording. Place an overview named Range.jpg and a separately checked synthetic download named Study.zip in Review for those two links. Open Review/index.html and select a time before comparing settings. The preview uses JPEG strips decoded from each movie. Use the original clips for measurements. Grid.jpg compares the 20 decoded strike frames and gives the visible orange area as a percentage of each resting area.

## How to read the outputs

- Each condition contains 25 frames at 240 Hz covering 50 ms on either side of contact. At scale 2, the renderer reduces each 1920 × 1080 sharp image to the 960 × 540 analysis raster with a 2 × 2 box average. The manifest records the requested camera, light, shot, sample time and image statistics.
- At each sample, advance the renderer twice with animation time frozen. A single update can show the current body while the rigid club and ball remain at the previous pose. Inspect the glove alignment in the probe. Before integrating a light, the camera pass also checks the orange centre at setup and five frames after impact across all eight sharp times. More than two pixels of disagreement or a missing checkpoint stops the export. This catches stale transforms without assuming a visible orange centre during occlusion.
- Eight sharp times per frame span twice the recorded exposure. Short, baseline and long average the middle two, middle four and all eight bins. Rolling uses the baseline duration and moves each row's exposure centre from top to bottom over one exposure period. Weights sum to one. This isolates blur at fixed gain-normalized brightness. Actual sensor readout, tone response, residual distortion and noise remain uncertain. This experiment assumes zero lens distortion, gamma 2.2 and the same seeded noise field across shutter modes for each light. H.264 encoding adds a second source of variation.
- answers/labels.csv gives nominal frame-centre geometry. answers/samples.csv includes every shared exposure sample. The world origin is on the mat below the resting ball. Read metadata.json for signs, units, pixel convention and club landmarks. Projected centres may be hidden, blurred or outside the image. For rolling readout use the exposure weights for each row. A centre marker alone does not describe a streak.
- The ball has a 42.67 mm diameter. Launch velocity is supplied to the animation and the short flight uses gravity. Spin, compression, turf impact, lift and drag are unmodeled. A launch specified at contact does not measure the player's strike.
- comparison/metrics.csv measures the visible orange region with a shared rule. Blanks mean insufficient evidence. Diameter is the diameter of a circle with that area. Thresholds, shading, occlusion and compression change it. Report setup and flight counts alongside the measurements. The phone clock uses the app's estimated impact and the nearest presentation time. Different swings, surfaces and lighting limit interpretation to camera and appearance checks.
- Keep the clean clips separate from labels, overlays and the real reference. Any test of training benefit needs new independent phone recordings and matched evaluation with and without the synthetic data.

See the [portrait range study](MATCHED-RANGE.md) to compare four fitted outdoor views against phone recordings.
