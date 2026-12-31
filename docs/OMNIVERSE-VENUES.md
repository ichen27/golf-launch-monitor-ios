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

Start with the [shared golfer study](SHARED-GOLFER.md). Set SHARED to its private folder containing Range and Rig, INTERIORS to the exported indoor meshes and maps, and SCENES to a fresh destination. Build the [Rust commands](RUST-IMPACT.md) and put `lead`, the native OpenUSD tools and FFmpeg with libx264 on PATH. Keep these private assets separate from camera recordings.

```sh
lead omni-interiors "$SHARED/Indoor.blend" "$SCENES" --evaluated "$INTERIORS"
lead omni-fairway "$SHARED/Range/venue" "$SCENES/Fairway"
lead omni-venues "$SHARED" "$SCENES"
```

This builds the original gravity-only scene for inspection. You can package the archived frames with the matching original scene folder using the movie command below. For a fresh capture, use the [approved coupled release](OMNI-FULL-SCENE.md) as RELEASE. Capture checks its rig and component hashes. A rebuilt visual study has no such receipt.

On the private RTX host, start the [Kit render service](DIMPLE-CAPTURE.md) and set KIT_PORT to its loopback port. Use fresh output directories. Inspect the four probe poses from each camera before the full run.

```sh
lead omni-swing-capture "$RELEASE" pilot --probe --spp 12 --check-only
lead omni-swing-capture "$RELEASE" pilot --probe --spp 12 --kit-port "$KIT_PORT"
lead omni-swing-capture "$RELEASE" frames --spp 12 --kit-port "$KIT_PORT"
```

In the RTX preview, the original indoor panel levels obscured the shaft. The exporter defaults use gains of 3.5 in the room and 5 in the bay with a projector multiplier of 1.2. These are visual choices for this review. The lamps have not been measured on location.

The capture evaluates the shared skeleton and rigid equipment at each selected tick before reading all three camera buffers. It samples every eighth tick from 4 to 588 inclusive, with no optical flow or synthetic intermediate frames. The 74 frames per view play at 30 fps. The 41st frame is impact. Return the frames directory, including complete.json, to the local project.

```sh
lead omni-swing-movies frames "$RELEASE" review
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- venue::variants::scenes venue::flight_study::movie::acquire::review
```

For the historical archive, replace `frames "$RELEASE"` with the original frame folder and its matching SCENES folder. The encoder rejects incomplete or mismatched runs. The twelve individual MP4s keep the camera aspect and resolution. The three All movies place the corresponding views side by side with a mark at impact. Each JPG uses the first frame of the corresponding movie. Open review/index.html to switch cameras at a fixed time, jump to the strike or step through individual frames. All-videos.zip contains the portable gallery. Scenes.zip holds all four USD stages with their dependencies and checksums.

These are synthetic visual checks. Ball finish, surroundings and light vary. This comparison cannot isolate a surface effect or establish real-device detection accuracy. The fixed grip and original swing are unchanged. The scene tree, private rig and footage stay out of Git.
