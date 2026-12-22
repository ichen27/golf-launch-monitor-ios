# Omniverse impact pilot

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[View the subsequent NVIDIA L40 renders](OMNI-RTX.md) for the corrected sole geometry, 1080p swing, exposure comparison and remaining limitations.

See the [swing and camera study](SCENE-FIDELITY.md) for the later OpenUSD scenes, video and phone sample workflow.

This experiment asks whether both renderers put the club and ball in the expected place during an exposure. It uses one [shared engine](ENGINE.md) delivery at a time. It changes no model weights, shot decisions or phone builds.

See the [animated golfer and scene study](SWING-SCENES.md) for the later driving range, course and simulator examples. That study uses Blender previews of new OpenUSD stages. The NVIDIA results below apply only to the original bay.

## NVIDIA RTX results

[Watch the 12-second RTX comparison](../examples/omniverse/rtx-review.mp4) · [View the driver frame](../examples/omniverse/rtx-driver.jpg) · [Read the per-frame report](../examples/omniverse/rtx-report.json)

![Driver just after impact, with enlarged views and yellow ball, blue head and purple shaft coverage](../examples/omniverse/rtx-driver.jpg)

The left panel uses Dimple. The right panel uses Omniverse Replicator in Isaac Sim 6.0.1 on an NVIDIA L40 with Linux driver 570.195.03. Each shot lasts about 67 ms at 240 fps. Playback stretches it to four seconds so you can see the ball leave the club or stay still. The bottom row magnifies the same region in both renderers and shows the RTX visibility masks.

All 48 frame pairs matched their plan hashes. Every frame contained ball, clubhead and shaft coverage. In the practice swing the ball stayed on its tee throughout. The two strikes had their largest offsets on frame 6, near impact.

| Synthetic capture | Frames with ball | Median offset | Largest offset |
| --- | ---: | ---: | ---: |
| [Driver, daylight](../examples/omniverse/rtx-driver.zip) | 16/16 | 0.030 px | 1.986 px |
| [7 iron, warm light](../examples/omniverse/rtx-7-iron.zip) | 16/16 | 0.047 px | 2.061 px |
| [Driver whiff, daylight](../examples/omniverse/rtx-whiff.zip) | 16/16 | 0.030 px | 0.030 px |

Offset measures the distance between the center of the rendered ball mask, weighted by coverage, and the projected 3D ball center in the same simulation. The two share the same camera and motion. This checks timing and geometry only. It cannot tell us how closely the image matches a phone or how well a tracker would perform on a real swing.

The first driver run logged an asset-loading timeout during shader startup. The archive and video use a repeat capture. Across both captures the 16 mask arrays were byte-for-byte identical. The mean absolute difference in RGB was 0.317 on the 0–255 scale. Kit reported DLSS input resizing during the pilot. Treat 960 × 540 as the output dimensions, with no guarantee of native pixel sampling. The bay uses procedural geometry and lacks a golfer, realistic clutter and a measured phone response.

Each ZIP contains `complete.json` and 16 NumPy packets. Use `np.load(path, allow_pickle=False)` and read `rgb` for observations. Reserve `coverage` for diagnostics. The report includes each archive’s SHA-256 digest and the exact image digest. Run `python -m unittest discover -s tests -p 'test_omni_examples.py'` to verify the downloads without Kit.

## Earlier geometry preview

[Watch the 12-second geometry preview](../examples/omniverse/scene-check.mp4) · [Inspect the driver frame](../examples/omniverse/scene-check.jpg)

![Simulated driver departure with a synchronized view of the exported stage](../examples/omniverse/scene-check.jpg)

This earlier preview is an independent **Blender 5.2.1 Cycles** check of the three exported stages. It shows Dimple on the left and Blender on the right. The right panel uses the USD camera and 10 samples per pixel. Blender imported some primitives without their bindings, so the preview reapplies their USD surface values and adjusts display exposure (−7.6 stops for day, −7.35 for warm). Its 0.24-frame shutter is global. Use it to check framing and motion only. It provides no evidence about RTX capture, segmentation or real sensor accuracy. Each of the 16 source frames per shot is held for 0.25 s.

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

Retrieve the completed `rtx` folder. You can also unzip a matching example from the table into that folder, with `complete.json` directly inside. Run the following locally with the corresponding pilot directory.

```sh
python -m vision.omni_review private/driver private/driver/rtx private/driver/review
```

The review requires matching plan digests, an RTX completion record and all 16 frame pairs. Each RTX file holds a byte RGB observation and a separate byte coverage array. Coverage channels in order are ball, clubhead and shaft. A value of 255 means visible for the full sampled exposure. Keep these masks and projected positions away from detector inputs. The review writes a 4 fps side-by-side movie, a departure image and per-frame visibility diagnostics. The displayed clock is relative to nominal contact at the middle sensor row. All pixel coordinates refer to pixel centers from the top left.

## How the camera works

The [RTX rolling shutter documentation](https://docs.omniverse.nvidia.com/materials-and-rendering/latest/cameras.html#rolling-shutter) describes instantaneous per-pixel samples. We instead generate sharp poses at the midpoints of 16 equal time intervals across the 3.5 ms window. Each row gets weights proportional to the overlap with its own 1 ms exposure. Both renderers use the same times and weights. At these defaults a row spans about 4.6 sample intervals. Increase `--samples` to check convergence. The RGB integration uses Dimple’s approximate square and square-root transfer. It cannot reproduce the phone’s raw sensor response, gain, sharpening or compression.

The shared engine provides ball motion over sloping ground. A local arc approximates club motion. Mirroring the lateral axis converts Dimple’s coordinates to right-handed USD with Z up. The moving face origin is a projected point. There is no independently measured contact location. The geometric ball center uses the middle of its sensor row’s exposure. Partial occlusion and streaks can shift the visible centroid. An absent ball mask has no centroid and stays in the frame count.

## Limits

These are short engineering fixtures. They cannot enter the standard 120-frame [training importer](ENGINE-VIDEO.md#experimental-training-video) or stand in for the [required panels](TRAINING-COVERAGE.md). Before fitting, follow the [measurement standard](MEASUREMENT-STANDARD.md) and check the combined split inventory. Compare matched training budgets with the same real-video fine-tuning. Hold out fresh golfers, sessions and venues before camera fitting. Count missed triggers, false scores and unusable traces alongside paired errors against independent measurements.
