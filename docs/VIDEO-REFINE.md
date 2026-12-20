# Review grip continuity and club motion

This pass updates the [paired club and golfer fit](VIDEO-CLUBS.md) for private visual review. Keep the original body tracks, footage, source groups, manual marks, generated files and rights records together outside Git. The source key, frame rate, handedness, club choice and indexed strike carry through from the input.

## Motion controls

Three optional numeric columns in the labels CSV default to zero when omitted. Zero for all three preserves the original solve.

| Column | Range | Effect |
| --- | --- | --- |
| `smooth` | 0 to 4 | Enables the span pass and controls temporal smoothing of axial rotation and the common wrist midpoint. |
| `elbow_smooth` | 0 to 4 | Smooths swivel about each shoulder-to-wrist line. |
| `address_backoff_mm` | 0 to 60 mm | Requests a retreat along the target line at address for a stationary synthetic ball. It tapers to zero by the top. |

When at least six manual head endpoints span both sides of the strike, the span pass uses the projected hand-to-head length. It assumes a 75 mm grip inset, uses a partial correction, keeps the existing depth sign and tapers near gaps. A single missing key between opposed projected rays can take the midpoint of the neighbouring shaft directions on the unit sphere. Blur, foreshortening and an uncertain head centre can bias these estimates. A single image cannot determine the sign of depth.

Rotation smoothing unwraps the twist remaining after the shortest turn of the shaft. The twist and midpoint filters penalise squared second differences and pin setup and strike. Each midpoint correction is capped at 135 mm before applying arm reach and ground constraints. Both wrists follow the same rigid grip. Elbow smoothing transports the bend plane between neighbouring axes. It preserves segment lengths and caps the change at 0.94 radians and 65 mm of elbow travel. These limits are design choices.

Start with `smooth=1` and the other values at zero. Check the rig against its posed garments again after each adjustment. Review changes in centreline intersections, abrupt reversals, large joint steps and deviations from the video together. The reference pass varied strengths per clip using these geometry and motion checks. The reference pass used the backoff for three staged ball placements. The course variant also adjusts 95 hypothetical setups. Recheck stationary ball clearance with the actual head mesh and scene coordinates if either placement or motion changes.

## Repeat the checks

Use the Python environment and body library from [the club export](VIDEO-CLUBS.md). The example assumes a previous private export in `Before`, the reviewed inputs and matching assets in `Revised`, and a pinhole view file for the outdoor renders. Choose a fresh output folder so that the previous take remains available for comparison.

```sh
python -m vision.video_club_export Motion/motions Revised/inputs/labels.csv Revised/inputs/cameras.json Revised/inputs/directions.json Revised
python -m vision.video_club_validate --folder Revised --base Motion --out Revised/checks
python -m vision.video_club_dynamics --folder Revised --out Revised/checks --name dynamics --compare Before/checks/dynamics.npz
python -m vision.video_club_projection Before Revised Course/views.json Revised/checks
python -m unittest discover -s tests -p 'test_video_club*.py'
```

To evaluate a separate render package, replace the second argument `Revised` with that package, change the output directory and pass `--fit Revised/inputs/directions.json`. The package must have its own `animated` directory and resolvable referenced assets. Use matching clip IDs, key indices and source crops in both versions.

The comparison reads `Before/checks/extra-directions.json` using the same observation schema as the fit. It rejects repeated keys and overlaps with either set of fit observations. It writes individual residuals in `projection.csv` and unweighted medians, 90th percentiles and maxima in `projection.txt`.

* **Weak perspective** uses the same scale, basis and origin from `Before/views.json` for both versions to isolate motion changes.
* **Pinhole** uses the original 48 m virtual camera and the new per-view `distance_m` with the outdoor renderer's lens calculation. Changes include the camera choice. The indoor phone view requires its own calibration.
* **Angles** are signed from the projected grip-to-tip direction toward the mark in image coordinates. Summaries use absolute degrees.
* **Positions** use Euclidean distances in original image pixels. Grip uses the equipment origin, head uses the centre of the projected head mesh bounds and groove uses the projected mean groove vertex. The proxies can differ from a hand-marked visible centre. Blank head fields mean no endpoint was marked.

The reference comparison has 30 direction and grip checks on three swings. Only 13 checks include a head position, nine from one driver swing and two from each iron swing. Development included inspecting residuals and adding nearby source observations. These checks provide limited evidence about alignment in those views. Generalisation needs new recordings from distinct golfers. A reversal flag marks a sharp change in adjacent samples and can reflect genuine motion. Neither the screen nor the projection comparison establishes precise 3D hand anatomy, shaft flex, impact physics or a training label.
