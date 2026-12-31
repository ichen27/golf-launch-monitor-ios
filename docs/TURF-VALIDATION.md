# First bounce, rollout and divot validation

The experimental rebound improved **vertical velocity** on both test surfaces. Horizontal velocity and spin still need work. A better first bounce did not carry through to better stopping distances in the indoor monitor comparison. Keep the turf model experimental. These runs did not fit any parameters.

## Measured first bounces

[Biber et al. (2023), Online Resource 2](https://link.springer.com/article/10.1007/s12283-023-00442-4) provides the incoming and outgoing horizontal speed, vertical speed and spin of each filmed impact. The benchmark passes only incoming measurements to the [same Arc Lab rebound used on the course](../rust/lead/src/venue/variants/turf/course.rs). It also evaluates the earlier signed first-bounce formula from Arc Lab before either solver suppresses small hops. Both use the Fairway preset as a proxy. Neither surface is a measured match for that preset.

| Campaign | Scored | Model | Mean 2D velocity error, m/s | Forward MAE, m/s | Up MAE, m/s | Outgoing spin MAE, rpm | Backward exits caught | False backward exits |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| A, artificial | 330/330 | Standard | 7.69 | 1.99 | 7.29 | unavailable | 0/62 | 0 |
| A, artificial | 330/330 | Rebound | 4.61 | 2.36 | 3.63 | 1,091 | 18/62 | 0 |
| B, natural tee | 693/693 | Standard | 4.74 | 2.58 | 3.64 | unavailable | 0/26 | 0 |
| B, natural tee | 693/693 | Rebound | 2.87 | 2.42 | 1.27 | 740 | 16/26 | 2 |

The velocity metric averages the Euclidean norm of each forward and vertical residual. The CSV uses ball radii per second and radians per second. The conversion assumes a 21.335 mm radius and maps positive backspin to negative angular velocity about Y. The spin column scores **spin leaving the ground**. This experiment cannot tell us whether the club generated accurate launch spin. Campaign B appeared in [Arc Lab's original comparison](https://github.com/ichen27/arc-lab/blob/9087c1dcbf640d5dae9004cbb33840ba2e3c87f7/docs/ground.md). Its rerun checks reproducibility. The JSON also includes both campaigns with Green as a sensitivity check.

## Distance after contact

- **Fairway launcher.** At 64 mph, 36° descent and 2,250 rpm, the level Fairway simulation continues **33.98 yd** after first contact. The [USGA review of Johnson et al., pp. 1–2](https://www.usga.org/content/dam/usga/pdf/Equipment/Proposed%20Bounce%20Model%20for%20Use%20in%20Evaluating%20Optimum%20Overall%20Distance.pdf#page=2) reports 5–30 yd across five venues using two ball types. The comparison uses their driver setting, ballistic hops to a 1 mm cutoff, and Dimple's skid and roll at 240 Hz. The simulation runs long relative to this range. Individual shots, surface conditions and directional slopes are unavailable for a paired error.
- **Green roll.** Starting at the [USGA reference rate of 13.7 rev/s](https://www.usga.org/content/usga/home-page/course-care/green-section-record/62/issue-08/the-impact-of-technique-and-tools-on-green-speed-measurements.html) with no slip, the level Green preset stops after **4.38 ft**. [Whitlark and Pringle, p. 3](https://gsrpdf.lib.msu.edu/?file=/article/whitlark-stop-11-30-12.pdf) measured 11.25 and 12.25 ft on two portions of one green on day one. That is a scale check for rolling resistance alone. Green speed does not determine the bounce of an iron shot.
- **Divots.** We found zero paired real 7-iron observations of divot geometry and matching club delivery in the evaluated data. A [pitching-wedge pendulum study](https://acsess.onlinelibrary.wiley.com/doi/full/10.1002/agg2.70238) uses different equipment. The [rendered club and ground checks](OMNI-CONTACT.md) measure geometric overlap. Neither provides a matched divot label.

## Indoor monitor comparison

This separate diagnostic used all 200 selected [MultiSenseGolf](https://doi.org/10.7910/DVN/LCCLLW) 7-iron attempts from 23 golfers in the development sample. It supplied measured ball speed, launch angle, backspin and sidespin to Arc Lab's Dimple flight model. The two ground models share the same flight. We assumed still air at 1.184 kg/m³, a level Fairway and zero heading for radial distances. Runout here means total minus carry. Signed bias is simulation minus monitor.

| Metric | Pairs | Standard MAE | Rebound MAE | Rebound bias |
| --- | ---: | ---: | ---: | ---: |
| Carry, yd | 200/200 | 5.45 | 5.45 | +0.35 |
| Total, yd | 200/200 | 6.67 | 14.40 | +12.76 |
| Runout, yd | 200/200 | 6.23 | 12.81 | +12.40 |

These are indoor monitor projections on a previously selected sample. No outdoor landing was observed in these attempts. The test bypasses the camera and spin estimator. Its disagreement warrants a field check before tuning any parameter.

## Reproduce the comparisons

Install stable Rust, Node and [Arc Lab at revision 9087c1d](https://github.com/ichen27/arc-lab/tree/9087c1dcbf640d5dae9004cbb33840ba2e3c87f7). Extract [Online Resource 2](https://static-content.springer.com/esm/art%3A10.1007%2Fs12283-023-00442-4/MediaObjects/12283_2023_442_MOESM2_ESM.zip) outside the repository. The benchmark verifies the original CSV checksums and records the hashes of the Arc Lab sources in its output.

```sh
export ARC_LAB_ROOT=/path/to/arc-lab
export BIBER_DATA=/path/to/ESM_2
lead turf-validation benchmark "$ARC_LAB_ROOT" "$BIBER_DATA"
DIMPLE_COURSE_ARC="$ARC_LAB_ROOT" cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- venue::variants::turf::validation:: --include-ignored
```

For the indoor diagnostic append `--monitor /path/to/manifest.csv` to the benchmark. It requires `shot,golfer,club,ball_mps,launch_deg,backspin_rpm,sidespin_rpm,carry_m,total_m` columns. Rows missing measurements stay in the attempt count. The selected manifest and third-party source files stay outside the repository.

## Collect a paired field set

```sh
lead turf-validation templates /path/to/new-session
# Fill the three CSVs independently before scoring.
lead turf-validation score /path/to/new-session
```

1. Register every attempt before reviewing results in `roster.csv` with a globally unique event ID and session ID. Keep golfers and sessions separate from calibration. Record club, ball, weather, slope, surface, moisture and firmness alongside each session. Score different conditions separately.
2. Freeze the solver outputs in `predicted.csv` before unblinding measurements. Record whether inputs start from camera, launch monitor or observed incoming landing state. Keep these evaluations separate.
3. Use synchronized calibrated cameras and a surveyed target line for `measured.csv`. Record first turf entry in ms relative to club–ball contact and divot start in mm relative to the ball, positive toward the target. Measure scar width, length and maximum depth in mm, displaced volume in cm³ and ejected mass in g. Mark zero only for confirmed absence. Leave unobserved fields blank.
4. Measure carry as horizontal distance to first touch. Record rightward offsets at first touch and rest from the target line. Measure signed forward and upward speed in m/s and signed backspin in rpm immediately after first contact. Measure first hop and runout as signed forward displacement from first contact to next contact and rest respectively. Use metres for all field distances outside the divot.
5. Review the number measured, returned and paired for each field alongside missing predictions, bias, mean absolute error, median and 90th percentile absolute error. A field with no pairs returns null errors. The scorer validates identities and coverage. The operator must ensure the independence and provenance of the field records.

### Divot scale in the seven-iron replay

At the supplied 10 mm rise, the computed scar spans 82.5 mm across and 145 mm forward including the 2.5 mm cell width. Its maximum depth is 10.0 mm. The [USGA practice-tee example](https://www.usga.org/course-care/2011/07/practice-like-a-pro-21474839975.html) assumes an average iron footprint of 76.2 by 165.1 mm. This rough groundskeeping estimate supplies scale only. There are no corresponding depth, moisture, delivery or ball-strike measurements.
