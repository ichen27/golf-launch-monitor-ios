# Cypress Cove · Grass at a distance

[Open the eight matched views](index.html) from a checkout, or [watch the two camera moves](Grass.mp4). The fescue pass starts at 0 seconds and the deep rough pass at 4 seconds. The left side is [the previous dense grass pass](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/245b74f/examples/range/cuts). The same regulation ball stays in place while each camera moves. Use **Background 2×** or **4×** in the viewer and drag either image to move both.

| View | Key | Previous | Extended grass |
| --- | --- | --- | --- |
| Fescue | 414 | [Image](before/fescue.jpg) | [Image](after/fescue.jpg) |
| Deep rough | 413 | [Image](before/deep.jpg) | [Image](after/deep.jpg) |
| Rough | 404 | [Image](before/rough.jpg) | [Image](after/rough.jpg) |
| Bank | 406 | [Image](before/bank.jpg) | [Image](after/bank.jpg) |
| Slope | 420 | [Image](before/slope.jpg) | [Image](after/slope.jpg) |
| Secondary cut | 402 | [Image](before/secondary.jpg) | [Image](after/secondary.jpg) |
| Fairway | 416 | [Image](before/fairway.jpg) | [Image](after/fairway.jpg) |
| Low angle | 423 | [Image](before/low.jpg) | [Image](after/low.jpg) |

## How the transition works

The previous version filled the foreground but left a conspicuous ring where the remaining clumps ended about 4.1 yards from the ball. [CloseGrass](../../../Unity/Assets/CloseGrass.cs) keeps the individual foreground blades. It adds three overlapping grids of clumps with spacings of 1/6, 1/3 and 2/3 yard. The grids stay fixed to the terrain when the patch moves. They share a single mesh and material. Shorter grass extends through the fairway edge. The mesh keeps a margin around greens, water and sand.

[The vegetation shader](../../../Unity/Assets/CoastalKit/Grove.shader) varies the endpoint of each clump using its position and seed. The next layer rises before the previous one disappears. Their maximum radii are 3.3, 6.6 and 13.2 yards. The whole mesh still fades as the camera pulls back. It disappears at 14 yards from the ball for shorter turf and 16 yards for taller grass, or when the ball rises 0.55 yard above the ground. This change is specific to the native practice range. The shot camera, lie rules and course contours are unchanged.

## Checking the background

For each pose a separate control render hides only the close grass. A pixel counts as covered if any RGB channel differs by more than 3 out of 255 from that control. The table gives the largest absolute difference in coverage between neighboring 27-pixel-high strips across the central 60% of the upper half of a 1920 × 1080 frame. A smaller jump indicates a more gradual transition. The test searches the entire region in both images so a sharp line shifted to a different row still counts.

| View | Previous jump | Revised jump |
| --- | ---: | ---: |
| Fescue | 25.3 pp | 2.5 pp |
| Deep rough | 26.7 pp | 11.2 pp |
| Rough | 21.0 pp | 19.9 pp |
| Bank | 21.1 pp | 3.3 pp |
| Slope | 26.4 pp | 13.3 pp |
| Median | 25.3 pp | 11.2 pp |

The unit is percentage points. The rough still has a distinct mowing boundary. These values describe five stills and can also reflect changing light or the shape of the hill. They do not measure physical grass coverage, motion quality or device performance.

Across the inspection views the close mesh peaked at 52,866 triangles, up from 47,460. During the 264-frame test drive the mesh was enabled for 83 frames on both versions. Its peak rose from 17,872 to 22,228 triangles. The two 192-frame inspection sequences had matching ball projections, fields of view and camera distances. A Unity Editor search indexing exception appeared on both revisions. The shader checks and frame exports completed.

The three grids use about 6.8 MiB of managed mesh buffers including the individual blades, up from about 5.8 MiB. The separate height and distance grid is unchanged. Test CPU rebuilds, uploads, shimmering, heat and sustained frame time with recording active on an iPhone before shipping.

## Reproduce

Use macOS Unity 6000.3.12f1, Metal, URP, Gamma and one sample per pixel. The [Editor fixture](../cuts/capture/CutProof.cs) reads the [same drive track](../turf/capture/frames.json) as the earlier comparisons. It uses dedicated inspection poses for the stills and the two camera moves. From a complete checkout with commit 245b74f available, set UNITY to the Editor executable and SCRATCH to an empty absolute directory.

```sh
set -eu
mkdir -p "$SCRATCH/track"
cp examples/range/turf/capture/frames.json "$SCRATCH/track/"
for side in before after
do
  ref=HEAD
  export COVE_VERIFY_DISTANCE=1
  if [ "$side" = before ]; then
    ref=245b74f
    export COVE_VERIFY_DISTANCE=0
  fi
  git archive "$ref" Unity/Assets Unity/Packages Unity/ProjectSettings | tar -x -C "$SCRATCH"
  cp examples/range/cuts/capture/CutProof.cs "$SCRATCH/Unity/Assets/"
  sed -i '' 's/int budget = Application.isMobilePlatform ? 14 : 32;/int budget = 14;/' "$SCRATCH/Unity/Assets/CoveGrove.cs"
  for pass in stills control motion
  do
    width=1920
    hide=0
    keys=400,401,402,403,404,405,406,407,408,409,410,411,412,413,414,415,416,417,418,419,420,421,422,423,424,425,426,427,0,94,180,210,240,300,302,311
    if [ "$pass" = control ]; then hide=1; fi
    if [ "$pass" = motion ]; then
      width=1280
      keys=$(seq 500 691 | paste -sd, -)
    fi
    out="$SCRATCH/$side-$pass"
    mkdir -p "$out"
    COVE_OUTPUT="$out" COVE_HIDE_PATCH="$hide" PIXELS="$width" KEYS="$keys" \
      "$UNITY" -batchmode -projectPath "$SCRATCH/Unity" -job-worker-count 2 \
      -buildTarget StandaloneOSX -executeMethod SwingScope.CoveRange.ProveCourse \
      -logFile "$out.log"
    grep 'TURF COMPLETE' "$out.log"
  done
done
cargo run --locked --manifest-path rust/course/Cargo.toml --bin profile-grass -- \
  "$SCRATCH/before-stills" "$SCRATCH/after-stills" "$SCRATCH/before-control" \
  --new-control "$SCRATCH/after-control" --check
```

The [profile check](../../../rust/course/src/bin/profile-grass.rs) runs in Rust with the original PNGs. It checks alignment of control regions, increased coverage at the top, preservation of detail near the ball and a reduction in the median jump. A single unchanging version should fail. The gallery uses quality 97 JPEGs for inspection. The H.264 video pairs frames 500–691 at 24 fps, with labels outside the rendered views.

See [asset notices](../../../Unity/Assets/CoastalKit/SOURCES.txt) and [third-party terms](../../../docs/TOUR-RANGE.md#third-party-assets).
