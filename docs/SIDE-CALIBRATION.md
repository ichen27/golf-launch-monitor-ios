# Ball height and mat direction

## Setup

Mount the phone first. Place one white regulation ball directly on the hitting surface, without a tee. Tap the center if needed. The known ball diameter and the outline in the Main camera give the distance to its center. Gravity gives the vertical drop to the bottom of the ball. A ball raised 40 mm on a tee will understate lens height by 40 mm. Six steady readings cannot resolve that ambiguity.

Mark two widely spaced points along the same straight mat edge, in the direction of play. If the hitting strip is darker than its surroundings, check both edges and confirm the preview only if the strip actually points downrange. The app checks the two sides independently and requires agreement on a fresh image. Realign after moving the stand. A long, precisely tapped line can still point the wrong way.

### Lens and motion records

All three positions read the Main camera’s horizontal focal length from the
frame attachment when available. Otherwise they use the active format’s
corrected field of view if correction is enabled and valid, then nominal
field of view. The six readings must agree on the source. Each new ball
report stores `ballSetup.focalSource` and the focal length at 1920 px width.
Earlier recordings may lack the source field. The ball fit assumes a
centered principal point and square pixels, so a frame focal length alone
never sets the full stereo intrinsics flag.

Trail associates motion samples with the impact timestamp. It takes the
nearest valid reading within 50 ms, falling back to placement gravity if
none is available. A camera stall clears the short history. The stationary
ball calibration supplies the ground plane. Capture gravity checks for
movement. A swing cannot replace the original setup elevation.

## Offline field replay

This section records an earlier detector revision. See [the build 122141 comparison](NATIVE-SWEEP.md) for the selected model on the same attempted shots.

The December 20 recordings contained 74 paired attempts. One Behind window had a timestamp gap, leaving 73 usable windows. The numbers below measure the image algorithms on saved frames. The recordings contain mount changes and the original Lead setup was outside the live angle limits. The replay did not exercise the live angle check, stream handoff or automatic acquisition.

Each reviewed address had nine 1080p frames spaced about 50 ms apart. A lock required six consecutive measurements. The maximum spread was 15 mm or 1.5% of drop, whichever was larger, in landscape and 10 mm in portrait. The prior side prototype searched fixed circles. The revision starts from a bright component and fits the perspective outline of a sphere. Behind retained its existing contour method.

| View | Saved lens height | Median revised drop on locks | Centered locks, prior → revised | Tap 5 px low, prior → revised | Departed ball, revised false fits |
| --- | ---: | ---: | ---: | ---: | ---: |
| Lead | 0.91 m | 0.795 m | 30 → 30 / 32 | 0 → 29 / 32 | 0 / 96 |
| Trail | 0.91 m | 0.899 m | 28 → 28 / 28 | 0 → 28 / 28 | 0 / 84 |
| Behind | 1.07 m | 0.904 m | 11 → 11 / 13 | 0 → 0 / 13 | 0 / 39 |

Pixels refer to the 960 × 540 analysis image. Each window supplied three empty-address frames after departure. No independent tape measurement exists for these windows. A visible tee in a locked Lead shot illustrates why a drop alone cannot verify lens height. Treat saved heights as user settings.

The edge test used the saved hitting-zone center and two 960 × 540 frames about 100 ms apart. A lock requires both edges in each image, agreement within 5 px and 1° across images, and agreement between the two inferred ground headings within 2°. A positive correction rotates the saved target line to the right.

| View | Prior locks | Revised locks | Median change from saved aim |
| --- | ---: | ---: | ---: |
| Lead | Unsupported | 30 / 32 | +2.50° |
| Trail | 28 / 28 | 28 / 28 | +6.25° |
| Behind | 6 / 13 | 13 / 13 | −4.00° |

Lead now handles either direction across the sensor, including parallel projected edges. Behind samples farther into the near part of the mat. The two missed Lead windows show shoes close to a seam. All historical lines passed the one-pixel placement sensitivity test, which cannot determine whether the user chose a physically correct reference.

## Launch sensitivity against TrackMan

The Swift detector checkpoint `c43dabc1506f` and 3D solver replayed the same reviewed impact windows three ways. All runs included the independent pre-impact center check. The first used the recorded height and aim. The second substituted the native mat direction when the two frames agreed. The third also substituted measured drop plus recorded tee height when six contours agreed. Unavailable measurements kept their recorded values. Predictions used only video and setup data. Scoring matched all 74 monitor references, counting the missing Behind window as a miss.

| View | Resolved with recorded setup → edges → edges and drop | Within all three tolerances in the same order |
| --- | ---: | ---: |
| Lead | 20 → 20 → 18 / 32 | 1 → 1 → 9 / 32 |
| Trail | 15 → 15 → 15 / 28 | 0 → 5 → 4 / 28 |
| Behind | 2 → 2 → 2 / 14 | 0 → 0 → 0 / 14 |
| All | 37 → 37 → 35 / 74 | 1 → 6 → 13 / 74 |

A pass requires a resolved track within 3 mph for speed and 1.5° each for elevation and direction. The revised replay had 17 tentative tracks, 21 missing fits and one timing gap. To avoid comparing different sets of resolved shots, the mean absolute errors below use only the 34 shots resolved with both recorded and revised geometry.

| View | Matched shots | Speed (mph) | Elevation (°) | Direction (°) |
| --- | ---: | ---: | ---: | ---: |
| Lead | 17 | 5.39 → 1.93 | 0.52 → 0.55 | 3.21 → 1.87 |
| Trail | 15 | 4.42 → 5.07 | 0.52 → 0.52 | 5.21 → 1.81 |
| Behind | 2 | 8.00 → 2.45 | 2.24 → 2.48 | 5.97 → 1.91 |
| All | 34 | 5.11 → 3.35 | 0.62 → 0.65 | 4.26 → 1.85 |

Direction improved in all three views. Trail speed worsened and Behind had only two shared reads. The comparison uses a fresh calculation for each clip and assumes acceptance of agreeing edge proposals. Live setup locks once on an unteed ball and requires user confirmation. Test on fresh, fixed mounts with an independently measured height and target line before drawing conclusions about live accuracy.

## Synthetic stress test

An independent tangent-cone renderer produced 1,305 clean 1920 × 1080 sphere silhouettes at seven tilts from 18° to 75°, optical depths from 0.55 to 3.3 m, three brightness levels and multiple off-axis placements. A tap displaced by (+3.5, −2.5) analysis pixels resolved 1,203 / 1,305 in the intermediate circle search and 1,305 / 1,305 with the revised tangent search. Revised absolute drop error was 0.8 mm median, 7.9 mm at the 95th percentile and 19.1 mm worst. A tap 9 px away gave 0 / 1,305 locks. These are single-image geometry tests with known intrinsics and gravity. They exclude texture, motion, lens errors and exposure noise.

Regression cases live in [BallSilhouetteTests](../iOS/Tests/BallSilhouetteTests.swift), [FlightTests](../iOS/Tests/FlightTests.swift) and [PortraitAnalysisTests](../iOS/Tests/PortraitAnalysisTests.swift). Recorded frames and individual shot data stay private.
