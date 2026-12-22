# Native ball observations for 3D flight

See [the training sweep](NATIVE-SWEEP.md) for model selection, limitations and the standard launch benchmark.

[FlightDetector.swift](../iOS/Core/FlightDetector.swift) runs on unmarked,
unrotated 960 × 540 luma from the main camera. Supply increasing timestamps
in seconds relative to the event, at least one clear reference 6–60 ms before
it and the available frames through 100 ms after it. Behind, Trail and Lead
use the same detector. The detector never receives the club, target direction,
simulated trajectory or launch monitor measurements.

The reference image and several signed brightness thresholds propose
moving regions, including dark disks against lit screens. Two forests of
28 trees each classify each region and refine the center and diameter.
The tracker compares the best candidates across time and links an outward
path with at least three real samples. It preserves dropped-frame intervals.
The camera's readout duration shifts each timestamp to its observed row.
When both edges are clear, the tracker measures width across the path to
reduce the effect of motion blur. A separate stationary silhouette fit
checks the ball at address. The 3D solver decides whether there is enough
evidence to report a launch. The classifier's score alone cannot establish
depth, launch accuracy or a strike.

## Reproduce locally

Use macOS with Xcode, Python 3.13 and the packages from
[requirements-vision.txt](../requirements-vision.txt). The public unit
tests use generated inputs. The commands below use Bash from the repository
root. Use new output paths for each run.

```bash
run=$(mktemp -d)
bash iOS/Tools/flight-detector.sh "$run/detector"
bash iOS/Tools/flight-observations.sh iOS/Core "$run/geometry"
FLIGHT_DETECTOR="$run/detector" python -m unittest discover -s tests -p test_native_detector.py
```

To train, set `base` to the approved four-venue expansion. It contains
`batch/<venue>/complete.json`, the corresponding 27-frame NPZ clips and
`manifest-digests.txt` with one `DONE <venue> <sha256>` line per venue.
A SHA-256 digest covers the exact manifest bytes. Each manifest binds
the pixel files to the pinned scene and the motion plan. The baseline also
uses optical patch families 24501000–24501239.

```bash
renders=()
while read -r status venue manifest_sha; do
  test "$status" = DONE || exit 1
  renders+=(--render "$base/batch/$venue" "$manifest_sha")
done < "$base/manifest-digests.txt"
python -m vision.native_detector "$run/detector" "$run/base" "${renders[@]}"
```

## Add an RTX sweep

For each complete [camera batch](../vision/sweep_rtx.py), run the portable
packer on the render host. It requires NumPy and OpenCV. The example uses
one group of contiguous scenarios starting at index zero. A transfer only
needs the resulting rows, the exact manifest bytes and both digests. Retain
selected raw bursts separately to check the rendered images. Packed features
cannot reproduce a raw-pixel evaluation.

```bash
group=Home-000000
python vision/native_detector_pack.py "$data/$group/complete.json" "$data/$group/rows.npz"
(cd "$data" && shasum -a 256 "$group/complete.json" "$group/rows.npz" >SHA256SUMS.next &&
  mv SHA256SUMS.next SHA256SUMS)
```

For an incremental transfer publish a cumulative `SHA256SUMS` by atomic
rename, including both files of every complete group. Each group name
consists of Home, Bay, Range or Fairway followed by a hyphen and a six-digit
start index. Duplicate receipts must agree. A checkpoint snapshots this list
once, checks the cameras and trajectories against the pinned package, and
rejects missing views, altered payloads or inconsistent metadata. Set
`package` to the parent of `Release/` and `Variants/plan.json`. The base
expansion's `Field/inventory.jsonl` supplies split metadata only.

```bash
python -m vision.native_detector_sweep train "$run/detector" "$base" "$package" "$data" "$run/expanded"
```

The packer attaches targets only after extracting pixel features. The target
calculation estimates row time for the projected moving ball. It excludes
uncertain departure intervals and exposures spanning contact with a barrier.
Pre-departure and stationary examples supply negatives. Each burst contributes
up to 36 components, with a 60,000-row overall sweep training cap. Every
`sXX_3` motion supplies a related-rig diagnostic only. All motions from that
rig share a family and cannot serve as independent test swings.

### Use all eligible proposals

The default sample keeps the fit small. To include every eligible component
from a larger sweep, use the same command with `--all-components` and a new
output directory. The fit gives each nonempty training burst equal total
weight. Together the new bursts carry half the total weight. The remaining
half belongs to the original optical examples and initial renders. Center
and size refinement use only the weights of matched disks. The model input,
architecture and evaluation procedure stay the same.

```bash
python -m vision.native_detector_sweep train "$run/detector" "$base" "$package" "$data" \
  "$run/balanced" --all-components
```

The full fit refuses over 1.5 million eligible components in one run. Check
`sampling` and `selected` in `sweep.json` before comparing the result. Omit
phase-three motions from fitting in both variants. Keep the stationary and
low-light checks in the development panel.

### Fast side-view candidates

Use the same verified receipt snapshot as the standard checkpoint. The
additional examples vary shutter duration and address distance for fast
Lead and Trail launches, including no-ball patches. They are procedural
training examples. No camera recordings or launch monitor labels enter the
fit. The fitted detector has the same native model format as the baseline.

```bash
python -m vision.native_fast "$run/detector" "$base" "$package" "$data" \
  "$run/expanded" "$run/fast"
python -m vision.native_detector_eval "$run/fast/FlightDetector.json" \
  "$run/detector" "$run/geometry" "$run/dev-fast" --sensor 60
```

To compare this variant, include its model and development directory as
another `--candidate` pair in the selection command below. Check all three
positions. A gain in side-view center detections can still cost resolved
launches elsewhere.

## Freeze a choice before field scoring

```bash
for tag in base expanded; do
  python -m vision.native_detector_eval "$run/$tag/FlightDetector.json" \
    "$run/detector" "$run/geometry" "$run/dev-$tag" --sensor 60
done
python -m vision.native_detector_sweep select "$run/selected" \
  --candidate "$run/base/FlightDetector.json" "$run/dev-base" \
  --candidate "$run/expanded/FlightDetector.json" "$run/dev-expanded"
python -m vision.native_detector_sweep test "$run/selected" \
  "$run/detector" "$run/geometry" "$run/test"
```

Selection compares all 576 synthetic launches plus 144 stationary controls
from the same optical development families and the same native executables.
A candidate must reject every control. Rank the remaining candidates by
launches within 3 mph and 1.5° on **each** launch angle, then their weakest
camera position, then centers within three pixels. Tentative readings and
misses stay in the denominator. The separate test uses optical families
24668000–24668049 after selection. These share the renderer and geometry
assumptions of the simulation. They cannot establish real-world accuracy.

With authorized phone footage, supply the corresponding recording directory
and confirmed event markers. The field command saves native predictions
and their digest before reading the matching launch monitor rows or reviewed
centers. Compare `score.json` by view and inspect `details.json` for each
attempt. Errors include resolved readings only. Keep clock gaps, no-reads
and unfilmed shots visible. The historical replay uses known event markers,
the recorded mount and no additional rolling-shutter correction. It does
not test the live trigger, automatic setup or complete capture workflow.

```bash
python -m vision.native_detector_eval "$run/selected/FlightDetector.json" \
  "$run/detector" "$run/geometry" "$run/field" --phone "$recordings" "$markers"
```

Set the Xcode build setting `DIMPLE_FLIGHT_DETECTOR` to the selected private
`FlightDetector.json` path. The app stamps the SHA-256 of those bytes into
the shot record. If weights are missing or invalid, regulation tracking
returns no reading. Keep model files, clips, camera metadata, training
receipts and individual shot predictions in authorized private storage.
