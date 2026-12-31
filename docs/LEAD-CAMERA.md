# Lead horizontal camera and temporal labels

> **Historical 0.5× study.** Use [Lead Main](LEAD-MAIN.md) for new captures, generation and fitting. Reproduce this study at [the archived revision](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/176896f90815bb9222203a8adfaeb4d6b4e931ce).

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

```python
from pathlib import Path
from vision.lead_physics import dataset

root = Path("private/review/clips")
print(dataset.audit(root))
name = "tsi3-s00_0-Fairway-2930"
images = dataset.pixels(root, name)
assert images.shape == (37, 540, 960)
ball, club, moving, approach = dataset.review_targets(root, name)
```

Run the audit before any use. It checks motion and split consistency, duplicate pixel sequences, capture settings, timing, projection, visibility masks and file hashes. It cannot establish the authenticity of an unknown producer. The target adapter blocks Home and test clips. For non-test geometry diagnostics, `dataset.review_score(root, name, ball_px=..., club_px=...)` accepts two 37 × 2 arrays with NaN pairs for missing observations. It reports coverage, spatial errors in pixels and velocity error in pixels per second on adjacent observed targets. Missing images break the velocity sequence. No velocity error is reported without a valid pair. These diagnostics do not measure ball speed, spin axis, carry, or phone accuracy.

## Check and capture a layered scene

Keep the generated collection, referenced package and their relative paths intact. Set `SCENE` to one generated `scenes/<clip_id>` directory, `SOURCE` to the clean scene checkout at `2bbea15b6fae226dffc55dca1636b33603eebcb5`, and `OUT` to the appropriate review root. The RTX reader needs the synthetic collection and checked source and assets. It does not need private TrackMan files or fitted models.

```sh
python -m unittest tests.test_lead_camera tests.test_lead_camera_rtx
python -m vision.lead_physics.rtx "$SCENE" "$OUT" --source "$SOURCE" --check-only
"$ISAAC_SIM/python.sh" -m vision.lead_physics.rtx "$SCENE" "$OUT" --source "$SOURCE"
```

The second command uses OpenUSD without Isaac Sim. It checks the collection record, scene and trajectory digests, composed stage clock and scale, camera mount, skinned actor, club, ball and row-time poses. The last command needs an RTX host with the standalone Isaac Sim environment. It advances a paused Kit timeline to each shutter sample at `324 + 240 × (time_s + offset_s)`, checks the observed clock, integrates row weights and applies sensor noise once. The stage already includes the lighting scale. This command never enrolls a new source in the approved trainer. Passing OpenUSD and CPU tests alone does not establish that RTX rendered the expected pixels.
