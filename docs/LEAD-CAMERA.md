# Lead horizontal camera and temporal labels

> **Historical 0.5× Ultra Wide control.** This reproduces the December 30 pilot on its original 960 × 540 measurement grid. The current Lead target is the physical 1× Main camera at 1920 × 1080 and 240 fps. Keep Main capture, training, weights and accuracy reports separate.

This is a **review-only** capture and measurement path. It keeps the existing Dimple model inputs and detector exports unchanged. A review capture cannot satisfy the [approved environment checks](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/2bbea15b6fae226dffc55dca1636b33603eebcb5/docs/ENVIRONMENTS.md). The regulation spin model still takes only real TrackMan records. Synthetic spin and club delivery stay outside the image observations.

## What the camera sees

The target is the rear 0.5× Ultra Wide in landscape, 1920 × 1080 at a requested 240 fps. Render directly onto the 960 × 540 full-range luma analysis grid, following [Lead optics](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/2bbea15b6fae226dffc55dca1636b33603eebcb5/iOS/Core/LeadOptics.swift) and [the pinned Lead renderer](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/2bbea15b6fae226dffc55dca1636b33603eebcb5/vision/lead_rtx.py). The format reports a horizontal field of view of 106.2007°. A centered rectilinear approximation gives a focal length of 360.39 px and principal point (479.5, 269.5). Full-resolution processing, distortion correction, exposure and rolling-shutter timing still need device calibration.

World coordinates are metres forward along the target line, right and up. The ground directly under the ball is the origin. Camera matrix rows are right, up and optical forward. Sensor coordinates start at the upper-left pixel center. The ball is 42.67 mm in diameter. Pixel diameter is its nominal pinhole size at the landmark depth.

| Mount | Downrange, m | Side, m | Height, m | Resting x and y, px | Diameter, px |
| --- | --- | --- | --- | --- | --- |
| Standard | 0.05–0.43 | 0.80–1.50 | 0.72–1.43 | 240–420, 200–365 | 7–16 |
| Close | 0.05–0.40 | 0.60–1.00 | 0.52–0.97 | 215–405, 320–380 | 14–17.5 |

Both sample 33–66° downward pitch and ±5° roll. The close mount probes sensitivity to larger apparent ball sizes. Its synthetic pose is an assumption. A bright halo or a biased address detector can also enlarge the measured outline. Use known-distance images and independently measured centers and diameters to distinguish these explanations.

## Clock and visibility

Each burst has 37 frames spanning tick −12 through +24. Each trigger interval is 1/240 s. The physical strike may fall between frame centers. For strikes, `impact_tick` gives its fractional frame offset and `time_s` measures seconds relative to that contact. A practice swing records a null impact and uses the corresponding swing phase for its relative times. Real video replay must use recorded presentation timestamps, including dropped frames.

For a projected row y the exposure midpoint is `time_s + readout_s * ((y + 0.5) / 540 - 0.5)` within the image. The labeler iterates the row and pose together, separately for ball and club. For exact poses pass continuous functions into `camera.labels`. Passing 37 xyz vectors instead linearly interpolates between samples, inserts a ball-at-rest knot at contact, and uses the nearest segment to extrapolate endpoint shutter offsets. Those interpolation approximations are unsuitable for subframe collision analysis.

Each frame stores the independent row times, 3D positions and 2D projections for the ball center and nominal rigid clubface landmark. The face landmark differs from a measured strike location. A single observed point does not determine orientation. The scene descriptor also holds the simulated rigid transforms and velocities, separately from the detector input.

- An off-screen point is invisible. A point behind the camera has a finite −10000 sentinel. An in-frame point with no occlusion evidence has unknown visibility.
- The local renderer tests whether the corresponding object contributes pixels near the landmark during exposure. This is a visibility proxy. A visible part of the club near the marker need not expose the precise face point.
- Target masks exclude the zero tick and unknown or occluded points. The club mask covers the approach, excluding the first reference image and mixed exposures. The ball mask requires a strike, at least 2 px nominal diameter, and an exposure wholly between strike and the next surface contact. Stationary controls keep all ball-flight targets off.
- The standalone RTX reader has RGB alone. It deliberately resets all in-frame visibility to unknown. Add depth or verified instance masks before using these images for positive landmark supervision.

## Review data interface

Use a dedicated root for clips and another for Home obstruction diagnostics. Every lighting, ball color, head, tee, venue, camera and practice variant of a source motion must retain its split. The checked motion suffixes 0 and 1 train, 2 selects, and 3 stays held out. Here these are prospective data partitions only. They share a rig and source swing, so they cannot establish generalization to new golfers.

Each clip directory has a manifest with integrity digests, a `pixels.npz` containing only the unmarked luma array named `frames`, and a separate `targets.json`. The observation function returns only the contiguous sequence of images. The diagnostic target adapter follows the [Lead temporal target order](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/2bbea15b6fae226dffc55dca1636b33603eebcb5/vision/lead_temporal.py). Projected coordinates outside the masks must be ignored.

```sh
lead dataset audit "$CLIPS"
lead dataset review-targets "$CLIPS" tsi3-s00_0-Fairway-2930
lead dataset review-score "$CLIPS" tsi3-s00_0-Fairway-2930 "$TRACKS_JSON"
```

Run the audit before use. It checks motion and split consistency, duplicate pixel sequences, capture settings, timing, projections, visibility masks and file hashes. It cannot establish the authenticity of an unknown producer. The [Rust reader](../rust/lead/src/dataset.rs) returns 37 × 540 × 960 bytes of luma via `dataset::pixels`. The target adapter blocks Home and test clips. For non-test geometry diagnostics, supply JSON arrays `ball_px` and `club_px`, each containing 37 pixel pairs or nulls. Scoring reports coverage, spatial error in pixels and velocity error in pixels per second on adjacent observed targets. A missing frame breaks the velocity sequence. These diagnostics do not measure ball speed, spin axis, carry or phone accuracy.

## Check and capture a layered scene

Keep the generated collection, referenced package and relative paths intact. Set `SCENE` to one generated `scenes/<clip_id>` directory. Use the [Rust CLI](RUST-IMPACT.md#build-and-check) and a native OpenUSD `usdcat` executable.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml camera::
cargo test --locked --manifest-path rust/lead/Cargo.toml rtx::
lead rtx "$SCENE" --check-only
```

The check verifies the collection record, scene and trajectory digests, composed stage clock and scale, camera mount, skinned actor, club, ball and row-time poses. Run the [local OpenGL pass](LEAD-PHYSICS.md#repeat-privately) for a complete clip and sensor audit on macOS.

For RTX review, use a compatible host with an existing local NVIDIA Kit [render service](https://docs.omniverse.nvidia.com/services/latest/services/services_render.html). Set `KIT_PORT` to its HTTP port and `CLIPS` to a dedicated clip root under an existing parent directory. Keep Home diagnostics separate. Configure Kit for RTX Interactive Path Tracing, two samples per pixel, denoising on, dome visibility on and native motion blur off. Use the documented [CaptureOptions](https://docs.omniverse.nvidia.com/kit/docs/omni.kit.capture.viewport/latest/omni.kit.capture.viewport/omni.kit.capture.viewport.CaptureOptions.html) default path tracing preset. The Rust client uses native curl on IPv4 loopback. It expects `/openapi.json` to advertise one synchronous POST route ending in `/render/run` with `usd_file` and `render_settings`. Kit supplies its own extensions and [third-party service runtime](https://docs.omniverse.nvidia.com/services/latest/core/index.html), including FastAPI. The command never starts Kit or submits a Farm job.

```sh
lead rtx "$SCENE" "$CLIPS" --kit-port "$KIT_PORT"
lead dataset audit "$CLIPS"
```

This retains the private batch beside the clip root as `<root>.<clip_id>.kit`. To separate preparation and ingestion, use a new `BATCH` directory on the same host instead. The generated files contain absolute paths. Keep them private and in place.

```sh
lead rtx "$SCENE" --prepare "$BATCH"
# Render each bin-*/request.json with Kit before importing the images.
lead rtx "$SCENE" "$CLIPS" --from "$BATCH"
```

Each request contains NVIDIA's [render.run arguments](https://docs.omniverse.nvidia.com/farm/latest/guides/jobdefs_and_tasks.html#sample-task-definitions). Each shutter bin has a distinct USD time offset. Rust checks the offset against the composed club and ball channels so Kit can use frames 312–348 at 240 Hz. Each bin must supply `lead.0312.png` through `lead.0348.png` as 960 × 540, eight-bit RGB or RGBA. The reader checks the source and batch files, integrates each sensor row, rejects a static burst before adding noise and leaves all targets off. Existing clips and batch directories are protected against overwrites.

The archive checks cover 32 scenes and 1,184 pairs of ball and club row times. The local service test uses a Rust mock and synthetic PNGs. These tests cannot authenticate imported pixels, verify a running Kit version's clock or render settings, or establish RTX image parity. The [original Isaac Sim capture](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/vision/lead_physics/rtx.py) remains the historical comparison on compatible hardware.
