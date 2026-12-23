# Full shots in the four Omniverse scenes

Use the private **coupled-7i-1** export for full-scene work. It pairs the shared golfer and seven-iron motion with the impact solve, three cameras, four venue layers and two flight solutions described in [the fairway study](FAIRWAY-DIVOT.md). There is one swing. Twelve views of it do not give twelve independent shots.

**Deprecated for all model use.** The [earlier four venues](OMNIVERSE-VENUES.md), the impact-zone training corpus and the procedural full-scene pilot are separate historical studies. The same golfer or folder names can appear in multiple exports with different physics. Never substitute a procedural actor, a generic club or an older flight when something is missing.

See the [current model sources and approved motion packages](ENVIRONMENTS.md).

## Check the source locally first

Use Python 3.13 and the [repository setup](../README.md). The asset check needs only the standard library. Set SCENES to the extracted coupled release containing Rig, Motion.usda, venues.json, physics.json, level.json and the four venue folders. Keep all original notices. Private player assets, reference frames, recordings and calibrated profiles are outside this repository.

```sh
python -m vision.omni_eval "$SCENES"
```

This checks the rig and SHA-256 fingerprints of the motion, physics, per-venue swing overrides, sets, cameras and textures. Stop on failure. An intentional new release needs its own reviewed fingerprints, frame checks and visual comparison. Changing a checksum just to pass the check defeats its purpose.

For a new camera capture, follow [Dimple camera capture](DIMPLE-CAPTURE.md). Check each position locally with its own clock before reserving a renderer. Run a short probe first and inspect the decoded setup, contact, outgoing ball and orientation at the intended exposure before scaling up. Keep camera profiles, source media and answer keys private. Separate any authorized synthetic render inputs from detector inputs and scoring data.

## Rebuild the review

This local path also needs OpenUSD (pxr), NumPy, Pillow, OpenCV and FFmpeg. Set FRAMES to the original directory containing divot, mats and flight. Choose a new destination. The review checks the render manifests, sample times and PNG contents against the reference passes.

```sh
python -m vision.physics_review "$SCENES" "$FRAMES" "$FRESH" --full-shot
```

Open index.html. Choose Behind, Trail or Lead in each row. **Original clip** plays the archived camera view. **Full shot** retains its framing, then continues the ball with the 3D path projected into the same camera. The player finishes 1.1 seconds after impact and the background then holds. The ball is 42.67 mm in diameter. The line and marker help locate it when its projection is tiny. Never use review movies, guides or held frames for detection, training or accuracy measurements. The separate Flight.mp4 follows the fairway shot.

| Scene | Physical model in the review | Limit |
| --- | --- | --- |
| Practice room | A padded partition intercepts the ball 1.96 m downrange, about 54 ms after launch. It rebounds, falls to the wood floor, bounces and rolls. | The added pad sits ahead of the pool table. The original path hits the rail before reaching the room wall. |
| Simulator bay | The ball strikes the bowed screen at about 90 ms. The local screen normal directs the return onto the carpet. | Both indoor responses use assumed material losses and friction. |
| Driving range | The shot meets the raised turf at about 3.61 s. | The remaining level-ground bounce and roll follow local surface height without calculating new slope forces. |
| Fairway | The coupled shot carries 103.61 yd in 3.48 s, then bounces and rolls to 127.74 yd at 7.07 s. | Ground can hide the ball before rest. |

The 30 fps replay samples a 240 Hz simulation. A camera can lose sight of a ball that still exists in the scene. The fixed views respect framing and test the path against the held scene geometry after the original clip. A centre ray can be occluded even when part of the ball is visible. The JSON files store the release receipt, paths, indoor contacts and visibility endpoints. These are simulated positions.

## Low-light 3D training

See [the unmarked ball study](LOW-LIGHT-3D.md) for training, development results and the separate outdoor contrast check. Only the verified Fairway source has the consecutive 240 Hz window needed for this check.

## New deliveries and phone replay

See [the RTX field study](RTX-FIELD.md) for the checked motion variations, synchronized light and camera conditions, and the paired iPhone and TrackMan development replay.

## Validation

```sh
python -m unittest discover -s tests -p 'test_venue*.py'
python -m unittest discover -s tests -p 'test_omni_eval.py'
COUPLED_SCENES="$SCENES" python -m unittest discover -s tests -p 'test_venue*.py'
COUPLED_SCENES="$SCENES" python -m unittest discover -s tests -p 'test_omni_eval.py'
```

Tests without the private release use small fixtures. The optional checks cover indoor contact, the 240 Hz camera handoff, outdoor landing, occlusion and rebound. The short native camera window is independent of the viewing replay. A position inferred from a recording's initial setup can be wrong at impact if the phone moved. A fresh render with checked poses and a separate set of measured shots would be needed to assess tracking accuracy.

## Review a different ball or material

Use the same verified source swing. For new material experiments the
[Arc Lab engine](https://github.com/ichen27/arc-lab/tree/4c757672fb434754c6c3fa8ac76582946b679b1c/packages/physics)
owns the club impulse, aerodynamic forces, barrier, ground contact, skid and roll.
The earlier indoor return calculation in `venue_contact.py` is deprecated for new
material experiments. It remains available to reproduce the approved release.
These experimental overlays are **review only**. Never substitute them into
the camera training, model evaluation or release directories.

Use the Python setup above with OpenUSD Python bindings, NumPy and Node 24.
Set ARC_LAB to a trusted local checkout of the linked revision. Use a new output
folder outside SCENES. No Arc Lab npm packages are needed by this bridge.

```sh
python -m vision.omni_eval "$SCENES"
python -m vision.material_review "$SCENES" "$ARC_LAB" "$OUT/golf"
python -m vision.material_review "$SCENES" "$ARC_LAB" "$OUT/foam" --ball foam
ARC_MATERIAL_CHECKOUT="$ARC_LAB" node --test tests/material_replay.test.mjs
COUPLED_SCENES="$SCENES" ARC_LAB="$ARC_LAB" python -m unittest discover -s tests -p test_material_review.py
```

Optionally supply `--golf-aero /path/to/coefficients.json` for a separate golf
review. Use a JSON object containing five required coefficients and the optional drag and low-spin lift terms described
in [the engine guide](https://github.com/ichen27/arc-lab/blob/4c757672fb434754c6c3fa8ac76582946b679b1c/docs/materials.md#optional-measured-properties-in-materials-v2).
Keep the coefficients and the resulting layers private. This changes golf
flight only. The foam profile rejects the override. The review records the
source file hash and the layer includes the actual settings. With this option, the bridge uses the standard effective head mass.

For a golf-only outdoor comparison, use a separate study file.

```sh
python -m vision.material_review "$SCENES" "$ARC_LAB" "$OUT/study" --golf-study "$PROFILE"
```

The study exports **Fairway and Range only**. Choose this option or the older
air-only flag. Each study supplies at least one of `impact`, `aero` and `tee`.
See [Arc Lab's golf study schema](https://github.com/ichen27/arc-lab/blob/4c757672fb434754c6c3fa8ac76582946b679b1c/docs/materials.md#golf-studies).
The pinned solver validates and applies each stage. Review the file hash and
compare `requested_stages` with `stages` in `study_source`. A wood-only fit
does not change the reference seven-iron strike. A tee profile substitutes
a golf ball and tee turf contact response on the outdoor geometry. It keeps
the fairway rolling resistance. This cannot establish fairway or rollout accuracy.

A club family may specify a ball and face normal response in place of face
stiffness. The seven-iron uses the iron family only. For low-spin flight,
supply both `liftLow` and `liftScale`. The optional tee shear term increases
damping with slip during compression. Use separate output folders to
isolate club, air and turf changes. Changing flight should preserve every
component of the initial launch. A range calibration needs independent
course checks before adoption. Keep trial layers out of the approved release.

The terrain sampler extends the incoming flight to find the first contact.
The second pass can refine the subsequent track only beyond the two samples
bracketing that contact. Compare two profiles that differ only in tee response.
First-contact position, time, velocity and spin must agree exactly.

The exporter reopens each saved layer and checks both frame rates, every key
time and the matching ball center to 1e-9 m per axis. The review records the
number of verified keys. This checks serialized replay at the recorded times.
Exposure, image cadence and between-key motion require separate camera tests.

Open Fairway.usda or Range.usda in the new directory. Standard exports also include Home.usda and Bay.usda.
Keep the relative link to the original release intact. Check review.json for the
inputs, impact speed and spin vectors, impulses, energy losses and end condition.
The shot starts at frame 324. Arc Lab advances at 480 Hz and records at 240 Hz
with extra keys at exact contact times. A 30 fps capture advances eight time
codes per frame for normal speed. Rendering time and exposure are separate.

Dimple supplies authored scene geometry and the reference delivery. The adapter
checks all seven engine modules before loading them. It has no alternate solver.
USD stores the positions and a descriptive `dimple:physics` attribute on
`/World/ShotBall`. PhysX does not advance this ball. Recalculate after an edit.
The original swing animation remains fixed even if the computed recoil changes.
There is no live collision handling, spinning surface animation or moving screen.

The indoor collision uses the local plane at the first hit and a simplified
floor and mat edge. Outdoor terrain follows a longitudinal section with uniform
fairway material and no cross slope. The regulation ball leaves the Range mesh
in this review. The last supported sample ends the replay, with null rest and
total fields. Treat all material coefficients and the 7 g foam profile as
illustrative until measured independently. Do not infer rebound safety or
accuracy from agreement between the engine and its exported positions.
