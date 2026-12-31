# One swing in four Omniverse environments

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

This page documents the historical gravity-only export. For new comparisons use [the coupled four-scene reference](OMNI-FULL-SCENE.md) and its [impact and terrain study](FAIRWAY-DIVOT.md).

The range, practice room, simulator bay and fairway use a shared OpenUSD layer for the right-handed golfer, hands, seven-iron, launch and three camera positions. All four use the same NVIDIA RTX path-tracing pass in Isaac Sim. Blender supplies the two indoor sets' geometry and UV coordinates. No Cycles frames or recorded iPhone pixels are used in the comparison.

| Location | Surface | Ball | Scene layer |
| --- | --- | --- | --- |
| Fairway | Scanned grass material and individual blades, no tee | White | Fairway/Views.usda |
| Driving range | Practice mat with lane divider | White | Range/Views.usda |
| Practice room | Green mat and level stance pad | Orange | Home/Views.usda |
| Simulator | Hitting carpet in front of a projected course | Yellow | Bay/Views.usda |

The fairway is a fictional 103 m approach. It combines the existing daylight panorama, sand maps, Grass 001 surface scan, near-field grass geometry, a striped landing area, rough, bunkers and a regulation-scale flagstick. The grass has no divot physics. The indoor lighting and room geometry are approximations. The ball is 42.67 mm across. Indoor flight ends after 50 ms, before reaching nearby obstacles.

## Open a scene

Extract the private scenes archive intact. Open any of the four Views.usda layers in an OpenUSD viewer. Each references Motion.usda and Rig/Actor.usda. Choose Behind at 540 × 960 or Trail and Lead at 960 × 540. The animation spans ticks 0 through 592 at 240 Hz. Set the playhead to 4 for setup, 251 for the top or 324 for impact. The Behind camera preserves the app framing and can crop the clubhead during the swing.

## Build and capture

Start with the [shared golfer study](SHARED-GOLFER.md), including its private source folder with Range, Rig and Indoor.blend. Use the project's Python environment with OpenUSD, NumPy, OpenCV and Pillow, Blender 5.2 for geometry export and FFmpeg with libx264 for encoding. Set SHARED to the source folder and SCENES to a fresh destination.

```sh
python -m vision.omni_interiors "$SHARED/Indoor.blend" "$SCENES" --blender blender
python -m vision.omni_fairway "$SHARED/Range/venue" "$SCENES/Fairway"
python -m vision.omni_venues "$SHARED" "$SCENES"
```

Copy the resulting tree and only the three modules omni_swing_capture.py, shared_rig.py and video_club_render.py to a private NVIDIA RTX host. In an Isaac Sim 6.0.1 environment, set SCENES to the copied folder and run from the directory containing the three modules. Use fresh output directories. Check the first four poses from each camera before the full run.

```sh
/isaac-sim/python.sh omni_swing_capture.py "$SCENES" pilot --probe --spp 12
/isaac-sim/python.sh omni_swing_capture.py "$SCENES" frames --spp 12
```

In the RTX preview, the original indoor panel levels obscured the shaft. The exporter defaults use gains of 3.5 in the room and 5 in the bay with a projector multiplier of 1.2. These are visual choices for this review. The lamps have not been measured on location.

The capture evaluates the shared skeleton and rigid equipment at each selected tick before reading all three camera buffers. It samples every eighth tick from 4 to 588 inclusive, with no optical flow or synthetic intermediate frames. The 74 frames per view play at 30 fps. The 41st frame is impact. Return the frames directory, including complete.json, to the local project.

```sh
python -m vision.omni_swing_movies frames "$SCENES" review
python -m unittest discover -s tests -p 'test_omni_*.py'
```

The encoder rejects incomplete or mismatched runs. The twelve individual MP4s keep the camera aspect and resolution. The three All movies place the corresponding views side by side with a mark at impact. Each JPG uses the first frame of the corresponding movie. Open review/index.html to switch cameras at a fixed time, jump to the strike or step through individual frames. All-videos.zip contains the portable gallery. Scenes.zip holds all four USD stages with their dependencies and checksums.

These are synthetic visual checks. Ball finish, surroundings and light vary. This comparison cannot isolate a surface effect or establish real-device detection accuracy. The fixed grip and original swing are unchanged. The scene tree, private rig and footage stay out of Git.
