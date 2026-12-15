# Testing Dimple on shared engine shots

The input to Dimple is a video, a player-selected club and a calibrated setup. The ball and club move in the existing [3D impact scene](../vision/optics.frag). The ball follows the shared engine's forward and right positions and its clearance over graded terrain. The renderer adds back the forward and cross slope components to recover height above the level tee plane before interpolation at shutter sample times. The club uses the engine's delivered speed, loft, path, face, attack and impact offsets with Dimple's local swing arc. Spin rotates the surface. This covers the recording around impact. It does not reproduce the golfer's full body motion.

Try the included [driver shot](../examples/engine-video/capture/inputs/train/6548060fab5f5c61086f/swing.mp4) and [whiff](../examples/engine-video/capture/inputs/train/d94b847d2dd281d6bd65/swing.mp4) in a player with frame stepping. Each is half a second at 240 fps. Both use an illustrative synthetic camera. [One event](../examples/engine-video/event.jsonl) and [the evaluator's answers](../examples/engine-video/capture/answers/train.jsonl) accompany the videos. No phone recording is needed for this example.

## Render

Use the [vision environment](VISION.md) with Python 3.13, a working OpenGL 3.3 context, FFmpeg with libx264, and ffprobe. Run these commands from the repository root. Choose a fresh output directory each time.

```sh
python -m pip install -r requirements-vision.txt
python -m vision.engine_video examples/engine-video/event.jsonl private/sample-video --controls
python -m unittest discover -s tests -p test_engine_video.py
```

To use a real Dimple capture export, set PHONE_EXPORT to its directory. It needs phone-shots/*.json and the corresponding clips/SEQUENCE.mov files. Keep this export and all output derived from it private.

```sh
mkdir -p private
node course/engine/generate.js 13 > private/engine-events.jsonl
python -m vision.engine_video private/engine-events.jsonl private/engine-videos --phone-dir "$PHONE_EXPORT"
```

The argument to generate.js is the number of events **per split**. Thirteen covers one pass through the bag. Increase the count to vary each club's shot shapes, delivery and environment. Use a common event file for the whole experiment. An optional family field groups related shots under a shared ID. Duplicate IDs, repeated families or identical delivery and launch combinations across splits fail validation. Keep alternate views of a shot together. Different versions of a run may share events and seeds and must never be combined as independent data.

- Use `--sequences 3 14 16 82 13 20 120 121 122` to select particular recording numbers. The renderer assigns them round-robin to participating splits in train, dev, test order. Each split needs its own source. Without a phone directory the fixture camera is shared.
- Use `--views 6` for six treatments of each strike. Lighting cycles through daylight, warm, cool, dim, bright and shade. Scenes vary indoor or outdoor setting, hitting surface, clutter, ball color and mat. These treatments test vision independently of the engine's downrange atmosphere.
- Use `--controls` for a separate whiff per event. These clips have no true impact, delivery or launch label.
- Use `--full` to preserve every source frame timestamp instead of the final 120. Contact has a random sub-frame phase with 56 following frames. This reproduces the observed median from the recording export (54 to 57 in 44 usable launches) and places impact within the [native detector window](../iOS/App/TrajectoryDetector.swift). The club arc stops before it could loop through a second strike. Long preroll is static apart from noise.

## What matches a phone recording

The renderer accepts the landscape rear camera, regulation ball, straight aim, zero radial distortion profile used for the original recordings. It uses the recorded lens height, focal length, roll, pitch, target, tee, ball placement, exposure duration and configured readout. It verifies frame timestamps against the original movie and verifies every output packet against the requested clock. The MP4 stream uses H.264 High, 1920 × 1080, YUV 4:2:0, nominal 240 fps and a 60,000 Hz clock. Original frame intervals, including dropped frames, survive trimming. No B frames are used. MP4 is required by the native replay tool.

**These are synthetic observations.** The rolling shutter setting may be zero because the actual sensor scan is unknown. Recorded ISO scales a noise approximation. The optical blur, tone response, compression, scene geometry, lighting and textures are approximations. No real backgrounds, player footage, original inferred launch or TrackMan labels enter the observations. The setup bypasses camera placement, triggering and alignment mistakes. Real held-out phone shots are still required for field accuracy claims.

## Blind replay and scoring

Use the [private native model setup](IMPACT-VIEWS.md) on a Mac with Xcode. Only give the replay process the relevant inputs directory. Save predictions before opening any answers.

```sh
bash iOS/Tools/build-impact-views.sh
run=private/engine-videos
for split in train dev test
do
  python -m vision.view_replay "$run/inputs/$split" "$run/predictions/$split"
  python -m vision.engine_video_score "$run/answers/$split.jsonl" "$run/predictions/$split" > "$run/$split-summary.json"
done
```

Each video folder contains swing.mp4 and setup.json. Each evaluator row links the opaque video ID to the engine event ID, camera fingerprint, capture profile, appearance, impact time, delivered club and true launch. Frame entries hold clock ticks, center x/y, projected diameter in full resolution pixels and count of pixels touched by the visible ball during exposure. Coordinates may leave the image. No inference process needs that file.

The scorer rejects missing or extra prediction files. An explicit no-read contributes to the attempt count and cannot pass. The launch gate requires speed within 3 mph and both angles within 1.5°. Errors include sample counts, median and worst absolute differences among returned values. Optical and estimated spin stay separate. Whiffs measure false launches. Tune on development only and reserve the test results for the frozen model.
