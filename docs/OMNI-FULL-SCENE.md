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
