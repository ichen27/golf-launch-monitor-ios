# From tee to landing

[Open the review](index.html) in a local checkout. Each of the 38 simulated shots has a strip of frames. Choose a map and target, then move from the tee through first contact and rest. Pebble also shows the next address when the hole continues. Select **2×** or **4×** to inspect the ball.

These are 1748 × 804 Unity Editor renders at the iPhone 17 aspect ratio with in-game cameras and no host controls. They test framing and course rendering. They do not measure on-device frame rate, thermals, camera tracking or real shot accuracy.

| Map | Shots | Frames | Coverage |
| --- | ---: | ---: | --- |
| Pebble Beach | 20 | 79 | All 18 holes, two extra lines on the fourth, 19 next addresses. Hole 7 auto-putts. |
| Closest to the Pin | 10 | 30 | 50 to 300 yards |
| Driving Range | 1 | 3 | Stock seven iron |
| Tour Range | 7 | 19 | All five targets plus two bunker finishes |

## What to look for

- On the [first hole](pebble-01-next.jpg) a bunker rim can block the ball from a low seat. The address camera now checks the line of sight. Inspect the [fourth-hole rough](pebble-04-rough-next.jpg) and [bunker](pebble-04-bunker-next.jpg) as well.
- Check the individual blue markers on [12](pebble-12-address.jpg) and [13](pebble-13-address.jpg). Their bases, the short tufts and the ball should follow the sloping triangles. Scoring and lie calculations still use the course model.
- Compare [first contact](tour-275-impact.jpg) and [rollout](tour-275-rest.jpg) at 275 yards. Tour converts both positions to yards and limits how far the camera looks back. The ball should stay in the middle of the view as it rolls past the target.
- Pebble's long-shot camera stays wide to show the tracer. Ground textures carry distant detail. The individual grass mesh returns near the ball on the next address. Greens use filtered grain and sand excludes grass. Inspect blade density at the [next lie](pebble-04-next.jpg) and compare [all seven cuts](../../cuts/README.md).

## Reproduce the phone rendering pass

The existing app uses [the course selection host at 4528d6a](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/4528d6a). For this install its audio, detection assets, shot presets, shared flight solver and interface were retained. The renderer is from this branch. Keep signing, personal models and device artifacts outside the repository.

The [saved inputs](../capture/poses.json) contain 112 synthetic display messages from the bundled course and practice pages at that host revision. The harness intercepted the display messages at address, first contact, end of roll and next shot, using the preset club in calm daylight at sea level. Hole 4 adds driver shots aimed 4° and 5° left. Tour runs its own solver in Unity. The [session fixture](../capture/SessionProof.cs) adds 19 frames, including two shots aimed 3° left at 88% and 103% power.

Use Unity 6000.3.12f1 on macOS with Metal. Set UNITY to the executable and SCRATCH to an empty absolute directory. Fetch both source revisions first. From the repository root, run the following with Bash.

```sh
set -eo pipefail
git archive HEAD Unity/Assets Unity/Packages Unity/ProjectSettings | tar -x -C "$SCRATCH"
git archive 4528d6a Unity/Assets/{GolfFlight.cs,DimplePhysics.cs,DimplePhysics.cs.meta,Editor/DimplePhysicsBuild.cs,Editor/DimplePhysicsBuild.cs.meta,Resources/DimplePhysics.txt,Resources/DimplePhysics.txt.meta,Resources/Cove.json,Resources/Pebble.json} | tar -x -C "$SCRATCH"
project="$SCRATCH/Unity"
cp examples/range/layouts/capture/{SessionProof,LayoutProof}.cs "$project/Assets/"
sed -i '' 's/int budget = Application.isMobilePlatform ? 14 : 32;/int budget = 14;/' "$project/Assets/CoveGrove.cs"
COVE_OUTPUT="$SCRATCH/frames" COVE_SESSION_INPUT="$PWD/examples/range/layouts/capture/poses.json" \
  "$UNITY" -batchmode -projectPath "$project" -job-worker-count 2 -buildTarget StandaloneOSX \
  -executeMethod SwingScope.CoveRange.ProveLayouts -logFile "$SCRATCH/review.log"
grep 'LAYOUT COMPLETE' "$SCRATCH/review.log"
test "$(grep -c '^SESSION ' "$SCRATCH/review.log")" -eq 131
```

The checks compare ball and marker contact with the terrain sampler. A separate build check tests the sampler against mesh triangle centroids. They also test the Tour ball's position in the frame and sample the terrain between the camera and the ball at the next address. Examine the images for occlusion by scenery and the appearance of distant turf. The Editor can log a search indexing exception during import. Confirm the completion marker and both frame counts before accepting an export.
