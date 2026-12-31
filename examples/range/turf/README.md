# Cypress Cove turf at landing

Open [index.html](index.html) from a local checkout. Drag the divider over the end of the orange tracer. **Game camera** shows contact from the embedded player's camera position. **Replay landing** starts the [side-by-side video](Drive.mp4) at 11 seconds with a 2× crop of the bounce and roll.

| Phase | Original | Revised | Eye to ball |
| --- | --- | --- | ---: |
| First contact | [PNG](before/landing.png) | [PNG](after/landing.png) | 22.3 yd |
| First contact, game camera | [PNG](before/native.png) | [PNG](after/native.png) | 8.6 yd |
| Roll | [PNG](before/roll.png) | [PNG](after/roll.png) | 16.0 yd |
| At rest | [PNG](before/finish.png) | [PNG](after/finish.png) | 10.3 yd |
| Tee | [PNG](before/tee.png) | [PNG](after/tee.png) | 7.6 yd |
| Flight | [PNG](before/flight.png) | [PNG](after/flight.png) | 28.8 yd |

The original shader fades two fine grass terms out by 13 and 15 yards. At first contact in the wide view, both have disappeared. The old fairway sample also uses the rough texture's sampler, set to 1× anisotropy in this project.

[Links.shader](../../../Unity/Assets/Tour/Links.shader) uses the ryegrass texture's own 8× sampler. A second sample at a coarser, rotated scale keeps small groups of blades visible. The camera weight is full through 16 yards and fades to zero at 44 yards. A visible ball on a mapped layout can raise that weight within 18 yards of the ball outside the explorer. The texture stays fixed to the course. The new layer fades as each pixel covers more ground and skips the overhead view. The original fairway sample uses its new sampler in all views.

## What the comparison measures

Unity 6000.3.12f1 rendered each pair on Metal in the Editor, with Gamma color, URP, a single sample per pixel and the mobile selection of 14 detailed trees. Each pair uses the same scene, camera, ball, tracer and time step. Only the terrain material changes. The [baseline](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/Tour/Links.shader) has a different shader name so the two can run together.

The [camera track](capture/frames.json) follows a simulated drive with 235.5 yd of carry and an illustrative roll to 247.4 yd. The extra game camera view calls DrawSession with one contact sample at the same carry distance. It fills the frame without the iOS interface. All stills are 1920 × 1080. Video uses 1280 × 720 per side at 24 fps for 11 seconds, then repeats the last five seconds at 2× magnification. The frame rate controls playback.

In the wide contact image, a grass patch just left of the ball gained fine contrast from 1.23 to 3.23 levels while mean brightness shifted by +0.83 on a 0–255 scale. To check, take columns 672–940 and rows 670–863, zero-based. Compute luma with RGB weights 0.2126, 0.7152 and 0.0722, subtract a Gaussian blur with a two-pixel standard deviation and measure the standard deviation of the residual. This measures local contrast. Noise can also increase it, so use the moving replay to inspect stability.

The added sample, texture filtering and shading arithmetic need a device test. Check shimmer and sustained frame time on iPhone with recording active. These captures establish neither the phone's rendering cost nor its thermal behavior.

## Repeat the still capture

For the exact turf-only frames, use a full checkout at [e158c28](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/e158c28) with the baseline commit, a licensed Unity 6000.3.12f1 Mac Editor with graphics available, and an empty scratch directory. From the repository root, set UNITY to the Editor executable and SCRATCH to the scratch directory. Work in a disposable copy so the tree budget and editor hook stay out of the player.

```sh
set -eu
mkdir -p "$SCRATCH/track" "$SCRATCH/stills" "$SCRATCH/Unity"
cp -R Unity/Assets Unity/Packages Unity/ProjectSettings "$SCRATCH/Unity/"
cp examples/range/turf/capture/frames.json "$SCRATCH/track/"
cp examples/range/turf/capture/TurfProof.cs "$SCRATCH/Unity/Assets/"
git show 10fc881:Unity/Assets/Tour/Links.shader | sed '1s|SwingScope/TourLinks|TurfReview/Original|' > "$SCRATCH/Unity/Assets/Original.shader"
sed -i '' 's/int budget = Application.isMobilePlatform ? 14 : 32;/int budget = 14;/' "$SCRATCH/Unity/Assets/CoveGrove.cs"
TURF_OUTPUT="$SCRATCH/stills" PIXELS=1920 KEYS=180,300,0,210,240,94 \
  "$UNITY" -batchmode -projectPath "$SCRATCH/Unity" -job-worker-count 2 \
  -buildTarget StandaloneOSX -executeMethod SwingScope.CoveRange.ProveTurf \
  -logFile "$SCRATCH/capture.log"
grep 'TURF COMPLETE' "$SCRATCH/capture.log"
```

The [editor fixture](capture/TurfProof.cs) writes matching numbered PNGs into the before and after folders under stills. Keys 180, 300, 0, 210, 240 and 94 correspond to landing, native, tee, roll, finish and flight. For the movie use keys 0 through 263 in order, width 1280 and a separate output folder next to track. The zoom uses a 640 × 360 crop at (354, 282) on each side from frame 144.

See the [Coastal Kit sources](../../../Unity/Assets/CoastalKit/SOURCES.txt) and [third-party terms](../../../docs/TOUR-RANGE.md#third-party-assets).
