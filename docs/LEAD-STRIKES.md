# Where did the ball hit the club?

The offline [1× Lead Main pipeline](LEAD-OBSERVATIONS.md) preserves three different answers to this question.

- **Position** uses millimeters from the face reference. Positive x goes toward the toe, negative x toward the heel. Positive y goes up. Keep coordinates beyond the outline. The full chart expands to fit all points. The separate detail chart spans ±60 mm.
- **Surface** identifies the physical part, such as the face, leading edge, crown, hosel or shaft. A mark up the shaft can have an axial distance without a face position. Keep it unknown when only the video projection is available.
- **Outcome** records a top, thin, sky ball, shank or another result. A shot can be topped by the leading edge touching the upper half of the ball. A mark high on a driver's face and a shaft strike are different events. Never infer the surface solely from an extreme offset or launch angle.

![Synthetic contacts on the driver and iron proxies](../examples/measurement/strike-controls.svg)

The solid line shows the shared wood proxy and the dashed line the iron. These outlines are for the generated examples. A real-shots sheet leaves the outline unspecified without verified equipment registration. The two driver identifiers use the same rendered shape. Neither is a production scan.

The [single-camera reconstruction study](LEAD-POSE.md) tests which contacts can be recovered from ideal pre-impact landmarks. Its results are specific to the simulated equipment and camera model.

## Review and annotate

Use the [Main build instructions](LEAD-MAIN.md#offline-reproduction) for the Rust binary. All output folders must be new. A private Main burst or replay can supply a strike sheet, even if the frozen model cannot return launch or club delivery. A separate scored report supplies paired monitor positions.

```sh
"$b" strike-controls controls.json
"$b" strike-review controls.json example
"$b" strike-review predictions.json review
"$b" strike-review report.json comparison
"$b" strike-frames "$FIELD" predictions.json frames
```

The first two commands run without private data. The [sample inputs](../examples/measurement/strike-controls.json) exercise 38 constructed approaches. The other commands use the archived replay or the score produced from it. The optional frame export checks the pinned film and metadata and matches the replay to the supplied event, ball, time base and camera. Open `frames/index.html` for five native grayscale crops per swing, from three frames before the marked departure to one after. Events can fall between exposures. Keep frame exports private.

To add evidence, copy `review/notes.csv`, preserve the shot IDs, file hashes and empty attempts, and fill the columns you know. The identical template from `frames` works with the same predictions file. Use a new template for a new input file.

| Column | How to fill it |
| --- | --- |
| `source` | Use `impact_mark`, `video_review`, `player_report`, `monitor` or `other` for a nonempty record. |
| `surface` | `face`, `leading_edge`, `top_edge`, `heel_edge`, `toe_edge`, `crown`, `sole`, `back`, `hosel`, `shaft` or `grip`. |
| `outcome` | `normal`, `top`, `thin`, `sky`, `shank`, `whiff` or `other`. For a whiff leave contact fields blank. |
| `toe_mm`, `high_mm` | Supply both coordinates or neither. Zero means measured center on that axis. |
| `along_shaft_mm` | Optional signed distance from the socket toward the grip for a hosel, shaft or grip mark. |

```sh
"$b" strike-review predictions.json reviewed edited-notes.csv
```

Inspect `reviewed/strikes.svg`, `reviewed/notes.csv` and `reviewed/review.json`. The notes remain separate from predictions. A player report can name a top without assigning a coordinate. A mark on the shaft can be entered as `surface=shaft` and `along_shaft_mm=250` with blank face coordinates. Unverified annotations do not become training labels.

## What is observable

The [wide search](../rust/lead/src/observations/club/wide.rs) uses native image rows from 45 ms before to 25 ms after the trigger. It spans six resting-ball diameters to either side, ten up and six down, clipped at the sensor. It looks for motion and narrow moving lines independently of the normal tracker and metric solver. A passing shadow or departing ball can also produce motion. Narrow lines can cross the projected disk at another depth.

The [projection check](../rust/lead/src/observations/intersection.rs) uses adjacent consistent head outlines or shaft samples and a credible departure. It can extrapolate forward up to one frame. It records timing, row support and uncertainty. The shot-type hints in this check refer only to image overlap. A single 2D overlap cannot identify the contact surface. The native evidence lives under `observations.strike` with schema `lead-wide-strike-v1`. The frozen model's location remains an estimate. `confirmed_surface` stays null in inference.

| December 20 marked replay | Result |
| --- | ---: |
| Motion near the resting ball | 32/32 |
| Swings with a learned location | 24/32 |
| Swings with a TrackMan location | 21/32 |
| Complete estimate and reference pairs | 17/32 |
| Mean 2D error on those pairs | 16.86 mm |
| Median and 90th percentile | 17.00 and 28.01 mm |
| Within 5 mm | 2/17 |
| Consistent projected contact | 0/32 |

`lead score` now reports `flight_features.strike`. It uses Euclidean distance on pairs of signed coordinates, not radial distance to the center. The older predictions and scores matched after removing the new diagnostic fields. These data are from one marked take with a mount warning, no confirmed equipment and no independent labels for the surface. They cannot establish real top, thin, sky or shaft detection accuracy. The production phone and trained weights are unchanged.

## Synthetic contact and failure cases

`lead label-geometry` now reports `mesh_contact` separately from the requested impact. It sweeps a ball of radius 21.335 mm against the [renderer geometry](../rust/lead/src/observations/surface.rs) through the prescribed event time. The path uses piecewise linear interpolation in club space at 960 Hz. Conservative advancement to within 0.005 mm avoids stepping through the shaft. It records the point, surface, normal, time, ball-relative contact height and difference from the intended material point. Visual groove detailing and grip winding are omitted. The rigid mesh cannot establish deformation or impart the correct flight for off-face contacts.

The synthetic top and thin hints use a review band of ±0.45 ball radii around the equator. Leading-edge contact in this band is thin-compatible. Leading-edge or sole contact above the band is top-compatible. A wood crown or upper edge touching below the band is sky-compatible. These are conventions for testing, without a validated real classification threshold.

Across each of two related 274-scene collections, 248 face contacts, two leading-edge contacts, two top-edge contacts and 22 cases with no contact by the prescribed time were retained. The last 26 per collection were already diagnostic and remain outside ordinary training. The earlier flight and its virtual face point are preserved for comparison. Never use a gap as a positive contact label or relabel it as a whiff. Across 18 model-selection renders, there were 17 projected overlaps, all extrapolated. These do not validate physical surface detection.

For the next study, photograph registered impact marks in the same session and record the actual club. Collect independent surface and outcome labels. Hold out entire sessions and camera remounts. Evaluate strike distance, missingness, per-surface recall and false positives separately before considering a new model.
