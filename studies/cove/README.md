# Cypress Cove driving range study

[Watch the 11-second drive](media/Drive.mp4) · [Download the editable UE5 project and OpenUSD scene](media/Cove.zip) · [View the review log](media/review.json)

![Dimple Unity gameplay scenery and the OpenGL course study at address](media/address.jpg)

The left view is the [Dimple Unity WebGL range](Unity/README.md) at revision [10fc881](https://github.com/ichen27/golf-launch-monitor-ios/tree/10fc881). The right view is an **OpenGL design preview** of new assets prepared for Unreal. Unreal Editor capture is pending. These views compare art direction. They cannot establish differences in engine quality, cost or iPhone performance. Dimple gameplay remains unchanged.

Open [the gallery](media/index.html) from a checkout to play the synchronized video, step between shot phases and inspect full-size images. The complete media directory also works offline.

| Shot | Matched stills |
| --- | --- |
| Driver | [Address](media/address.jpg) · [Climb](media/climb.jpg) · [Flight](media/flight.jpg) · [Landing](media/landing.jpg) · [Finish](media/finish.jpg) |
| Inspection | [Tee](media/tee.jpg) · [Green](media/green.jpg) · [Bunker](media/bunker.jpg) · [Pond](media/pond.jpg) |
| Component reviews | [Plants and equipment](media/specimens.jpg) · [Surfaces, environment and targets](media/surfaces.jpg) · [Sand](media/bunkers.jpg) |

## What matches

Both views start from the same 200 × 360 yd range, five pin positions, eleven bunker locations, half-yard terrain samples, driver preset, [camera poses](media/frames.json) and [inspection views](media/stills.json). The camera trails the ball and moves to the left during the flight. The Unity explorer hides its own shot graphics. Both sides receive the same 42.67 mm 3D ball and 0.038 yd orange tube in the OpenGL comparison pass. The Unity layer has no depth buffer for occlusion against its scenery. Wind and water use different clocks.

The 158 mph synthetic driver carries 235.5 yd. Its sampled 5.40 seconds of flight play over 6 seconds, followed by an illustrative bounce and roll to 247.4 yd. Output is 24 frames per second, 1280 × 720 per side with labels outside the frames. Playback rate is independent of rendering speed.

## Component review

[Course construction](course.py) and [the six plant models](vegetation.py) keep the artwork separate from the game. Review both angles of every piece before placing the scene. Check each tree's silhouette and branching, plant scale, sand lips, collars around the greens, shoreline, equipment dimensions and the distinction between short and long grass. Isolated models are framed individually. Connected terrain regions are reviewed in place without the rest of the scenery.

The first pass led to changes to the cup rim, shoreline rocks, sand edges and mowing patterns. The second composition opened the Pacific horizon, spread the distant trees and softened the water. The [OpenGL shader](look.frag) adds atmosphere, surface detail and water movement that the portable USD materials do not reproduce automatically. The [Unreal guide](unreal/README.md) explains the 19 editable terrain patches, camera setup, shader differences and capture checks. The archive contains a content-only project plus a referenced stage, with no cooked game or saved Unreal level.

## Reproduce

Use Python 3.13 with an OpenGL 3.3 context, Chrome with WebGL 2 and FFmpeg with libx264. From the repository root, follow the [Unity capture instructions](Unity/README.md) to download and extract the pinned player. Replace the two external paths below as needed.

```sh
python3.13 -m venv ../.venv-cove
. ../.venv-cove/bin/activate
python -m pip install -r studies/cove/requirements.txt
python studies/cove/Unity/capture_web.py ../arc-replay-v6 ../cove-views
python studies/cove/review.py ../cove-study
```

Inspect the three sheets in `../cove-study` and the individual views in `details`. In the new `review.json`, copy each passing name from `pieces` to `accepted`. The assembly checks the complete set and a fingerprint of the art code and textures. After changing materials, regenerate the finishes in a fresh review directory. The published review records design checks performed for this study. It does not represent approval by an external reviewer.

```sh
python studies/cove/assemble.py ../cove-study ../cove-views check
python studies/cove/assemble.py ../cove-study ../cove-views movie
python studies/cove/assemble.py ../cove-study ../cove-views export
python studies/cove/publish_media.py ../cove-study ../cove-gallery ../cove-views
cp studies/cove/media/index.html ../cove-gallery/
(cd ../cove-study && python -m zipfile -c ../cove-gallery/Cove.zip Cove)
python -m unittest discover -s studies/cove/Unity
python -m unittest studies.cove.unreal.test_export
python -m unittest discover -s tests -p test_cove_study.py
```

The capture uses [Coastal Kit](../../examples/kit/README.md) inputs, including ryegrass detail and a resized sky by Greg Zaal and Jarod Guest from [Poly Haven](https://polyhaven.com/a/kloofendal_48d_partly_cloudy_puresky). See [asset notices](../../Unity/Assets/CoastalKit/SOURCES.txt). No personal recordings, calibrated weights or engine binaries are included.
