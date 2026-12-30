# Cypress Cove · Four practice range refinements

Open [index.html](index.html) from a checkout for the interactive comparison. Use the divider or drag either close-up to move both. The [11-second drive](Drive.mp4) shows the previous course on the left and the revision on the right. First contact is at 7.5 seconds.

**Previous** is the [near-turf study at e158c28](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/e158c28/examples/range/turf). Both versions include its sharper landing grass. These are Unity Editor captures of the same simulated drive. No iPhone performance was measured.

| View | Previous | Revised | What to look for |
| --- | --- | --- | --- |
| Fairway | [PNG](before/flight.png) | [PNG](after/flight.png) | The main mowing pattern loses up to a quarter of its contrast as the camera rises. |
| Pond | [PNG](before/pond.png) | [PNG](after/pond.png) | The sheltered pond has darker banks and crossing ripples. The ocean retains surf. |
| Green | [PNG](before/green.png) | [PNG](after/green.png) | More light reaches shaded turf beside the flag. The bunker lip, cup and pole shadow remain dark. |
| Driver | [PNG](before/tee.png) | [PNG](after/tee.png) | Short blades and divots remain between the markers. Tall grass sits farther out. |
| Wedge aim | [PNG](before/wedge.png) | [PNG](after/wedge.png) | The same address camera turns toward the 102-yard target. |
| Landing | [PNG](before/landing.png) | [PNG](after/landing.png) | Compare the patch of fairway just left of the tracer. |

## What changed

- [Ground shading](../../../Unity/Assets/Tour/Links.shader) eases the practice mowing contrast between 9 and 20 yards of camera height above the local surface. Fine grass fades as it falls below pixel size. The close grass lookup stops at its existing 13-unit cutoff. The separate ryegrass layer still follows the ball and camera. The green receives a small amount of fill in shadow, masked out at the cup, flag contact and sand edge.
- [Water mesh](../../../Unity/Assets/Tour/LinksTerrain.cs) carries the range pond mask in the second coordinate of UV0. [Water shading](../../../Unity/Assets/CoastalKit/Finish.shader) uses it to bypass ocean foam. Sky color varies with viewing angle and ripple slope. There is no reflection camera or reflection of nearby trees.
- [Practice planting](../../../Unity/Assets/GolfTurf.cs) follows the tee ellipse and widening apron. The mapped fairway alone would remove the whole rough border here. [Blade generation](../../../Unity/Assets/Tour/LinksPlanting.cs) consumes the same seeded draws even where growth is suppressed. The number of planting attempts, tree budget and shot physics are unchanged.

## Checks on the matched captures

The [capture fixture](capture/CourseProof.cs) reads the actual scene meshes. Inside a rectangle extending 3 yards to either side of the tee center and 1.75 yards forward and back, the count of fescue blades taller than 0.075 yards went from 1,342 to zero. The revised view retained 16,555 short blades there. Across the full range, the fescue and collar mesh fell from 257,490 to 233,406 blade triangles. The recorded distant grass vertices, rock and scrub vertices, and sampled scenery transforms matched byte for byte.

All 5,444 range terrain vertices at or below pond height had pond tags on the matching water mesh. The pin challenge had zero pond tags. On the green still, mean brightness rose from 60 to 71 on a 0–255 scale within the shaded rectangle spanning 30–45.4% of frame width and 59.6–73% of frame height. The sand sample at 44–48% and 40.6–49.2% was identical. Coordinates start at the top left. Brightness uses RGB weights 0.2126, 0.7152 and 0.0722.

These checks cover the selected scene and camera track. Verify shimmer, frame timing, heat and capture reliability on an iPhone with the recorder active before shipping. The embedded single-sample setting is unchanged.

## Capture again

Use the macOS Unity 6000.3.12f1 Editor with Metal and a complete checkout. Set UNITY to the executable and SCRATCH to an empty absolute directory. Run from the repository root. The two versions run in disposable copies of the same project, with URP, Gamma color, one sample per pixel and a 14-tree mobile budget. The fixture lives outside the player.

```sh
set -eu
mkdir -p "$SCRATCH/track" "$SCRATCH/Unity"
cp examples/range/turf/capture/frames.json "$SCRATCH/track/"
for side in before after
do
  ref=cbcea09
  verify=1
  if [ "$side" = before ]; then
    ref=e158c28
    verify=0
  fi
  git archive "$ref" Unity/Assets Unity/Packages Unity/ProjectSettings | tar -x -C "$SCRATCH"
  cp examples/range/refinements/capture/CourseProof.cs "$SCRATCH/Unity/Assets/"
  sed -i '' 's/int budget = Application.isMobilePlatform ? 14 : 32;/int budget = 14;/' "$SCRATCH/Unity/Assets/CoveGrove.cs"
  mkdir -p "$SCRATCH/$side"
  COVE_OUTPUT="$SCRATCH/$side" VERIFY_COVE="$verify" PIXELS=1920 \
  KEYS=94,301,302,0,303,180,304,305,306,307,308,309,310,311,312,300,210,240,54,120,150 \
    "$UNITY" -batchmode -projectPath "$SCRATCH/Unity" -job-worker-count 2 \
    -buildTarget StandaloneOSX -executeMethod SwingScope.CoveRange.ProveCourse \
    -logFile "$SCRATCH/$side.log"
  grep 'TURF COMPLETE' "$SCRATCH/$side.log"
done
cmp "$SCRATCH/before/scenery.bin" "$SCRATCH/after/scenery.bin"
```

The first six keys follow the table order. The rest cover the other greens, overhead view, native contact camera and additional flight and roll frames. To render the drive use keys 0 through 263 in order at width 1280. Each side is 1280 × 720 at 24 fps. The title strip is outside the game frames.

See the [Coastal Kit asset notices](../../../Unity/Assets/CoastalKit/SOURCES.txt) and [third-party terms](../../../docs/TOUR-RANGE.md#third-party-assets).
