# Cypress Cove · Seven cuts

[Compare the first grass pass with the denser grass](density.html) from a checkout. Tap either side to zoom both views around the ball. The six comparison pairs include the original experimental captures in [sparse](sparse). The green uses filtered grain in both passes.

For the full comparison, open [index.html](index.html). Choose a grass sample, move the divider, then drag either close-up to pan both images. [Watch the drive](Drive.mp4) to see the same shot from address to rest. First contact is at 7.5 seconds.

The previous version is [the four-refinement study at cbcea09](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/cbcea09/examples/range/refinements). Each pair uses the same location, ball dimensions, lighting setup and camera pose. The seven close-ups use inspection cameras and a regulation ball placed on the actual range mesh. Camera distance varies between lies, from 0.87 to 1.36 yards. The drive uses the existing [simulated camera and ball track](../turf/capture/frames.json) with 235.5 yards of carry and an illustrative roll to 247.4 yards.

| View | Key | Previous | Revised | Look for |
| --- | --- | --- | --- | --- |
| Green | 400 | [Image](before/green.jpg) | [Image](after/green.jpg) | Fine crossed grain and contact shade below the ball |
| Surround | 401 | [Image](before/surround.jpg) | [Image](after/surround.jpg) | A close collar following the green |
| Secondary cut | 402 | [Image](before/secondary.jpg) | [Image](after/secondary.jpg) | A narrow, evenly trimmed pass just beyond the fairway |
| Fairway | 416 | [Image](before/fairway.jpg) | [Image](after/fairway.jpg) | Short blades at the landing spot, under the broad mowing pattern |
| Rough | 404 | [Image](before/rough.jpg) | [Image](after/rough.jpg) | Longer, uneven blades around the ball |
| Deep rough | 413 | [Image](before/deep.jpg) | [Image](after/deep.jpg) | The ball sits lower relative to the surrounding stems |
| Fescue | 414 | [Image](before/fescue.jpg) | [Image](after/fescue.jpg) | Tall, warm seed grass in irregular groups |
| Approach | 407 | [Image](before/approach.jpg) | [Image](after/approach.jpg) | The green, collar and sand together |
| Cut edge | 408 | [Image](before/edge.jpg) | [Image](after/edge.jpg) | The complete transition from fairway to fescue |
| Flight | 94 | [Image](before/flight.jpg) | [Image](after/flight.jpg) | Turf at distance |
| Landing | 180 | [Image](before/landing.jpg) | [Image](after/landing.jpg) | First bounce at the end of the tracer |
| Tee | 0 | [Image](before/tee.jpg) | [Image](after/tee.jpg) | Short grass between the markers |

The comparison above preserves the first dense version at [245b74f](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/245b74f/examples/range/cuts). The [background comparison](../distance/README.md) follows the grass farther away from the ball.

## How the grass works

[Mapped terrain](../../../Unity/Assets/Tour/LinksTerrain.cs) keeps its green, bunker, fairway and water or tee channels. They saturate just short of four scene units. Two sweeps over the horizontal grid extend the distance from maintained turf to 24 units in UV2.z. This field drives appearance only. It leaves the original contours, lie rules, camera, ball scale and shot physics in place.

The [ground shader](../../../Unity/Assets/Tour/Links.shader) follows those boundaries. On the range the green has a 1.3-yard collar, the secondary cut extends about 1.65 yards beyond the fairway, the change into deep rough centers around 6 yards and the transition to fescue runs roughly from 11 to 15 yards. Noise feathers the outer cuts. These are art choices for the practice range. The same material uses metres on the mapped course. [Planting](../../../Unity/Assets/GolfTurf.cs) varies static blades and scrub by cut. The [tuft generator](../../../Unity/Assets/Tour/LinksPlanting.cs) preserves its random sequence when rejecting a clump.

On the native driving range, [a reusable mesh](../../../Unity/Assets/CloseGrass.cs) follows the terrain triangles around the ball. Roots stay in world space. [The blade shader](../../../Unity/Assets/CoastalKit/Grove.shader) tapers the patch, adds wind and bends tips along the line of sight. Short grass fades out by 14 yards from the ball to the camera, taller grass by 16 yards. The mesh also fades when the ball leaves the ground. The green uses filtered grain to avoid single-pixel flashes. At first contact the camera is 22.3 yards away, so the surface material supplies the detail. Blades return as the camera closes to 10.2 yards during rollout.

## Checking the gaps

The first pass placed four blades around a randomly chosen spot in each cell. The new version distributes roots across the entire cell. Each long-grass cell has six upright blades and three shorter, spreading leaves. The fairway and surround keep four evenly distributed roots per cell. Tapered clumps continue the cover beyond the individual blades. The grass directly in front of the ball bends down to preserve the sightline.

The table shows the percentage of pixels matching a control render with the near-grass mesh hidden. Lower numbers mean more of the underlying surface is visibly covered. The last column measures the radius of the largest circle of matching pixels, in the original 1920 × 1080 frames.

| Lie | First pass | Denser grass | Largest radius, first → denser |
| --- | ---: | ---: | ---: |
| Rough, 404 | 68.98% | 15.12% | 24 → 7 px |
| Deep rough, 413 | 52.64% | 3.90% | 18 → 6 px |
| Fescue, 414 | 42.06% | 1.32% | 17 → 3 px |
| Second fescue location, 406 | 44.57% | 1.86% | 18 → 5 px |

For a control render set COVE_HIDE_PATCH=1 for the revised stills. The first-pass and revised control PNGs matched byte for byte at all four locations. Compare the uncompressed captures from x = 384 through 1535 and y = 594 through 971 from the top left, excluding a 128-pixel radius around the ball center. Count a pixel as unchanged if every RGB channel is within 3 levels of the control on a 0–255 scale. This measures visible differences in four views. A blade similar in color to the ground can still count as unchanged. The JPEGs in the viewer are for visual inspection.

## Checks and limits

- The [Editor fixture](capture/CutProof.cs) checked 289,121 range vertices for valid distances and preserved the original near-edge values through 3.5 yards. Two points at the same depth downrange measured 9.50 and 17.50 yards in the extended field. Both originally reported 3.97 yards.
- The static fescue and collar mesh went from 233,406 to 210,600 triangles. The close mesh peaked at 47,460 additional triangles across the inspection views. It was enabled in 83 of the 264 drive frames, with a peak of 17,872 triangles during the drive. It rebuilds when the ball enters another third-yard cell. The range also retains a 401 × 721 height and distance grid of about 2.2 MiB and up to 5.8 MiB of managed mesh buffers, plus Unity mesh storage. CPU rebuilds, mesh uploads and shading still cost time.
- The capture checked 31 inspection and gameplay views and the full drive on both versions. Ball screen coordinates, camera distances and fields of view matched throughout. Unity's background search index logged an exception on both versions. Shader checks, mesh checks and all frame exports completed.
- Captures use the Unity 6000.3.12f1 macOS Editor, Metal, URP, Gamma, one sample per pixel and the 14-tree mobile selection budget. No iPhone timing or heat data was collected. Check camera recording, motion shimmer, frame cost and memory on a device before integration. The extra blade mesh is limited to the native range. Verify the shared mapped material separately on the pin challenge, course and WebGL replay.

## Capture again

Use a complete checkout with the earlier commit available. Set UNITY to the Editor executable and SCRATCH to an empty absolute directory. Run from the repository root. The fixture stays outside the player.

```sh
set -eu
mkdir -p "$SCRATCH/track"
cp examples/range/turf/capture/frames.json "$SCRATCH/track/"
for side in before after
do
  ref=245b74f
  if [ "$side" = before ]; then ref=cbcea09; fi
  git archive "$ref" Unity/Assets Unity/Packages Unity/ProjectSettings | tar -x -C "$SCRATCH"
  cp examples/range/cuts/capture/CutProof.cs "$SCRATCH/Unity/Assets/"
  sed -i '' 's/int budget = Application.isMobilePlatform ? 14 : 32;/int budget = 14;/' "$SCRATCH/Unity/Assets/CoveGrove.cs"
  for pass in stills drive
  do
    width=1920
    keys=400,401,402,403,404,405,406,407,408,409,410,411,412,413,414,415,416,417,418,419,420,421,422,0,94,180,210,240,300,302,311
    if [ "$pass" = drive ]; then
      width=1280
      keys=$(seq 0 263 | paste -sd, -)
    fi
    out="$SCRATCH/$side-$pass"
    mkdir -p "$out"
    COVE_OUTPUT="$out" PIXELS="$width" KEYS="$keys" \
      "$UNITY" -batchmode -projectPath "$SCRATCH/Unity" -job-worker-count 2 \
      -buildTarget StandaloneOSX -executeMethod SwingScope.CoveRange.ProveCourse \
      -logFile "$out.log"
    grep 'TURF COMPLETE' "$out.log"
  done
done
```

The gallery uses JPEG quality 97 exports of the 1920 × 1080 stills. The video pairs corresponding 1280 × 720 frames at 24 fps, with the labels above the game frames. See [asset notices](../../../Unity/Assets/CoastalKit/SOURCES.txt) and [third-party terms](../../../docs/TOUR-RANGE.md#third-party-assets).
