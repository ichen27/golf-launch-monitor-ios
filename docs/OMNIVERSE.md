# Omniverse impact pilot

This experiment asks whether both renderers put the club and ball in the expected place during an exposure. It uses one [shared engine](ENGINE.md) delivery at a time. It changes no model weights, shot decisions or phone builds.

[Watch the 12-second geometry preview](../examples/omniverse/scene-check.mp4) · [Inspect the driver frame](../examples/omniverse/scene-check.jpg)

![Simulated driver departure with a synchronized view of the exported stage](../examples/omniverse/scene-check.jpg)

The preview is an independent **Blender 5.2.1 Cycles** check of the three exported stages. It shows Dimple on the left and Blender on the right. The right panel uses the USD camera and 10 samples per pixel. Blender imported some primitives without their bindings, so the preview reapplies their USD surface values and adjusts display exposure (−7.6 stops for day, −7.35 for warm). Its 0.24-frame shutter is global. Use it to check framing and motion only. It provides no evidence about RTX capture, segmentation or real sensor accuracy. Each of the 16 source frames per shot is held for 0.25 s.

## Open the sample scenes

| Animated OpenUSD | Camera and action |
| --- | --- |
| [Driver](../examples/omniverse/driver.usdc) | Day lighting, teed ball |
| [7 iron](../examples/omniverse/7-iron.usdc) | Warm lighting, ball on mat |
| [Whiff](../examples/omniverse/whiff.usdc) | Same driver and ball, offset club arc |

## What to look at

The ball leaves the tee on the driver shot and the mat on the 7 iron. A paired driver whiff leaves the ball on its tee. The new stage has a textured mat, a screen, a softbox, a marked ball and a moving club. There is no golfer in the RTX bay. The Dimple view uses its own environment and materials. Both are simulated. A difference in appearance cannot by itself establish a difference in tracking accuracy.

## Make a pair

Use Python 3.13 with the [vision dependencies](VISION.md), OpenGL 3.3 and FFmpeg with libx264. Only the optional animated scene export needs the separate OpenUSD wheel. Start from an empty output directory for each run.

```sh
python -m pip install -r requirements-vision.txt
python -m pip install usd-core==26.11
python -m vision.omni_pilot examples/engine-video/event.jsonl private/driver --baseline --usd
python -m vision.omni_pilot examples/engine-video/event.jsonl private/whiff --baseline --usd --miss
node course/engine/generate.js 13 > private/events.jsonl
python -m vision.omni_pilot private/events.jsonl private/iron --index 6 --light warm --baseline --usd
python -m unittest discover -s tests -p 'test_omni*.py'
```

Only generated **train** rows for Driver and 7 iron are accepted. Keep the whiff in the same family as its strike. The example uses a synthetic rear camera with 680 px focal length at 960 × 540, 35 mm tee for the driver and no tee for the iron. The timing assumptions are 240 fps, 1 ms exposure and 2.5 ms top-to-bottom readout. Change them with `--exposure-ms` and `--readout-ms`. Negative readout reverses the scan. No device timing was measured here.

Each directory has a render-only `plan.json`, local `answers.json`, optional local `baseline.npy` and optional `impact.usdc`. Open the latter in a USD viewer and select **/World/Camera**. Scrub frames 0–15. Contact or closest approach is near frame 6. A USD viewer can interpolate transforms differently from the exact temporal samples used by Replicator.

## Capture with NVIDIA Replicator

Use an [RTX host supported by Isaac Sim](https://docs.isaacsim.omniverse.nvidia.com/6.0.1/installation/requirements.html) and its bundled Python. Transfer only `vision/omni_render.py`, `vision/omni_exposure.py`, `vision/omni_stage.py` and the synthetic plan into a single working directory. The plan includes 3D poses, so keep it separate from model inputs. Do not transfer the repository, credentials, recorded videos or answer keys.

```sh
/isaac-sim/python.sh omni_render.py plan.json rtx
```

Retrieve the completed `rtx` folder. Run the following locally with the corresponding pilot directory.

```sh
python -m vision.omni_review private/driver private/driver/rtx private/driver/review
```

The review requires matching plan digests, an RTX completion record and all 16 frame pairs. Each RTX file holds a byte RGB observation and a separate byte coverage array. Coverage channels in order are ball, clubhead and shaft. A value of 255 means visible for the full sampled exposure. Keep these masks and projected positions away from detector inputs. The review writes a 4 fps side-by-side movie, a departure image and per-frame visibility diagnostics. The displayed clock is relative to nominal contact at the middle sensor row. All pixel coordinates refer to pixel centers from the top left.

## How the camera works

The [RTX rolling shutter documentation](https://docs.omniverse.nvidia.com/materials-and-rendering/latest/cameras.html#rolling-shutter) describes instantaneous per-pixel samples. We instead generate sharp poses at the midpoints of 16 equal time intervals across the 3.5 ms window. Each row gets weights proportional to the overlap with its own 1 ms exposure. Both renderers use the same times and weights. At these defaults a row spans about 4.6 sample intervals. Increase `--samples` to check convergence. The RGB integration uses Dimple’s approximate square and square-root transfer. It cannot reproduce the phone’s raw sensor response, gain, sharpening or compression.

The shared engine provides ball motion over sloping ground. A local arc approximates club motion. Mirroring the lateral axis converts Dimple’s coordinates to right-handed USD with Z up. The moving face origin is a projected point. There is no independently measured contact location. The geometric ball center uses the middle of its sensor row’s exposure. Partial occlusion and streaks can shift the visible centroid. An absent ball mask has no centroid and stays in the frame count.

## Limits

These are short engineering fixtures. They cannot enter the standard 120-frame [training importer](ENGINE-VIDEO.md#experimental-training-video) or stand in for the [required panels](TRAINING-COVERAGE.md). Before fitting, follow the [measurement standard](MEASUREMENT-STANDARD.md) and check the combined split inventory. Compare matched training budgets with the same real-video fine-tuning. Hold out fresh golfers, sessions and venues before camera fitting. Count missed triggers, false scores and unusable traces alongside paired errors against independent measurements.
