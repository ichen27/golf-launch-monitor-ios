# Dimple · Course comparisons

[Open the gallery](index.html) in a local checkout. Select a map, then a hole or target. **Ball 2×** and **4×** enlarge both sides together. Drag either image to pan, or use the arrow keys when an enlarged frame has focus. The left image uses [the original Unity courses](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/10fc881/Unity). The right uses [the shared course components at ff69e67](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/ff69e67/Unity). [Review the updated shot cameras](gameplay/README.md) for terrain contact, long rolls and bunker visibility in the phone build.

| Layout | Views | Highlights |
| --- | ---: | --- |
| Pebble Beach | 38 | Each of the 18 tees and 18 landing lies, plus [rough](after/pebble-rough.jpg) and [fescue](after/pebble-fescue.jpg) on the sixth |
| Closest to the Pin | 13 | The tee, all 10 approaches from 50 to 300 yards, [rough](after/pin-rough.jpg) and fescue |
| Tour Range | 9 | The tee, [follow camera at impact](after/tour-impact.jpg), all five approaches, rough and fescue |
| Range | 2 | [Cypress Cove tee](after/range-tee.jpg) and fescue, with [more close views](../distance/README.md) |

The gallery uses matched 1280 × 720 Unity Editor renders. Tee shots use the address cameras. Landing and approach views use fixed inspection positions on the course mesh. The Tour impact view calls the regular shot camera at first contact on a synthetic practice shot at 80% power. These are visual checks. They do not measure launch accuracy, ball physics or iPhone frame time.

## Reuse the work

The [Coastal Kit](../../kit/README.md) contains 15 prefabs and 22 project components. The [setup guide](../../kit/README.md#reuse-the-grass-on-another-layout) covers both mapped terrain and the procedural headland. Keep the project alongside the inventory when working with shared scripts and shaders. The historical 0.6.0 prefab release predates these changes.

- [TurfSurface](../../../Unity/Assets/TurfSurface.cs) samples triangle height and distance from the edge of maintained turf. Pebble’s positions use metres, so a yard spans 0.9144 world units there. Practice positions use yards. The headland supplies the same data from its own green, bunker, fairway and coastal contours.
- [CloseGrass](../../../Unity/Assets/CloseGrass.cs) reuses one mesh per active scene. When a hole changes it rebuilds against that hole’s mesh, including when the ball returns to the same coordinates. Three overlapping clump layers extend the foreground to 13.2 yards. The final camera fade ends at 14 yards for short grass, 16 for longer turf and 20 for Tour’s wide landing view. This last setting changes the camera distance at which grass fades, keeping the footprint around the ball the same size. In a high view or during flight the ground shader carries the detail.
- [LinksPlanting](../../../Unity/Assets/Tour/LinksPlanting.cs) shares rough height, tint and width across all four layouts. [Links.shader](../../../Unity/Assets/Tour/Links.shader) applies the seven cuts, landing detail, airborne filtering and green shade. Putting surfaces use filtered grain. On Pebble the fourth contour describes tees. On the practice fields it describes the shoreline. Only the enclosed practice pond uses sheltered water.
- Shot Lab uses the same practice renderer. The WebGL explorer keeps its ground shader and planted scenery. It skips the extra native mesh. Scoring, shot trajectories, scale and camera paths are unchanged.

## Reproduce the inspection

Use macOS, Unity 6000.3.12f1 with Metal and a checkout containing revision 10fc881. Set UNITY to the Editor executable and SCRATCH to an empty absolute directory. These commands build a dedicated inspection copy, select the mobile allowance of 14 detailed trees and use one sample per pixel. The fixture does not ship in the player.

```sh
set -eu
for side in before after
do
  ref=ff69e67
  verify=1
  if [ "$side" = before ]; then ref=10fc881; verify=0; fi
  mkdir -p "$SCRATCH/$side"
  git archive "$ref" Unity/Assets Unity/Packages Unity/ProjectSettings | tar -x -C "$SCRATCH/$side"
  project="$SCRATCH/$side/Unity"
  cp examples/range/layouts/capture/LayoutProof.cs "$project/Assets/"
  sed -i '' 's/int budget = Application.isMobilePlatform ? 14 : 32;/int budget = 14;/' "$project/Assets/CoveGrove.cs"
  COVE_OUTPUT="$SCRATCH/$side/images" PIXELS=1280 COVE_VERIFY_LAYOUTS="$verify" \
    "$UNITY" -batchmode -projectPath "$project" -job-worker-count 2 -buildTarget StandaloneOSX \
    -executeMethod SwingScope.CoveRange.ProveLayouts -logFile "$SCRATCH/$side.log"
  grep 'LAYOUT COMPLETE' "$SCRATCH/$side.log"
  grep '^LAYOUT frame ' "$SCRATCH/$side.log" > "$SCRATCH/$side.txt"
  test "$(wc -l < "$SCRATCH/$side.txt")" -eq 62
done
cmp "$SCRATCH/before.txt" "$SCRATCH/after.txt"
```

The [fixture](capture/LayoutProof.cs) compares logged camera and ball positions, field of view, direction and projected centers. It reapplies the original tee and flag inputs after shader warmup for both versions. The updated version also checks the initial tee direction, all surveyed tee boundaries near each hole, active mesh bounds, close and distant grass layers, visibility after a flyover, and returning from Tour to Pebble. Use LAYOUT_ONLY with a comma-separated list of file stems for a partial export. The player build also checks the terrain sampler, ball and map projections with **SwingScope → Validate golf scale**. The Editor logged a search indexing exception on both versions. Shader validation and frame exports completed.

See [iPhone and simulator setup](../../../iOS/README.md#unity-graphics-in-swingscope) and [asset notices](../../../Unity/Assets/CoastalKit/SOURCES.txt). Profile camera recording alongside Unity on a physical phone, particularly during rollout, before tuning the detail budget.
