# SwingScope models

[Active definitions](active/) supply the standard Trail detectors and spin models. The [temporal club model](experimental/delivery.py) also supports regulation delivery, club-based foam scoring and review. Its source stays with the training experiments. [Deprecated models](deprecated/) are retained for historical comparisons. Real-world accuracy still needs validation.

[Training and evaluation coverage](../../docs/TRAINING-COVERAGE.md) documents the 29 clubs, 15 shot types, scene variations, split checks and sample datasets.

Follow the [measurement standard](../../docs/MEASUREMENT-STANDARD.md) and record each new training or comparison run in a [run card](../../examples/measurement/RUN.md).

## Active models

The [horizontal capture exports](../../docs/HORIZONTAL-DELIVERY.md#horizontal-capture-exports) guide covers production build settings and legacy fixtures. A checkout without private weights still supports capture and replay. [Lead](../../docs/STRIKE.md) and [close Trail](../../docs/TRAIL-IMPACT.md) use separate trackers and calibration files.

| Export | When it runs | Source |
| --- | --- | --- |
| BallNet.bin | Setup, manual analysis, 120 fps and fallback when the two-stage path fails | [BallNet](active/ball.py) |
| DenseBall.bin | Find candidates on automatic 240 fps recordings | [DenseBall](active/ball.py) |
| PrecisionNet.bin | Refine candidate centers and diameters | [PrecisionNet](active/ball.py) |
| SpinModels.json | Score optical rotation when available and supply a regulation-only spin estimate | [Optical ranker](active/optical.py) and [spin export](active/ios_spin.py) |
| Delivery.bin | Estimate pre-impact club speed, path and attack for standard Trail, foam simulation and club review | [Temporal delivery](experimental/delivery.py) and [Core ML export](experimental/export_club.py) |

The [native launch solver](../../iOS/Core/Launch.swift) and [flight integrator](../../iOS/Core/FoamFlight.swift) are numerical calculations. They do not add neural networks to the list.

## Deprecated foam translation

| Export | Status | Source |
| --- | --- | --- |
| FoamModel.json | Version 1 retired from scoring. | [Legacy training](deprecated/foam.py) |
| FoamExtended.json | Version 2 retired from scoring. | [Legacy training](deprecated/foam.py) |
| Fusion.json | Retired from club replay and excluded from app builds. | [Archived study](deprecated/fusion.py) |

All three networks are excluded from app bundles. Saved legacy flights remain viewable but cannot start a new game stroke. New projections use [club impact physics](../../docs/FOAM-PHYSICS.md#club-based-scoring).

Use the shared [contact equations](../paired_contact.py) and [paired simulator](../paired_impact.py) for new physics work. They run independently of the translation models. The historical training entry point `python -m vision.foam` remains available. To reproduce the archived fusion results after training the club model, run `python -m vision.models.deprecated.fusion private/club-lab`.

## Experimental models

| Family | Purpose | Deployment |
| --- | --- | --- |
| [ClubNet](experimental/clubnet.py) and [SpinNet](experimental/spinnet.py) | Original camera motion study | Offline. SpinNet training also produces the optical ranker exported for iOS. |
| [Launch correction](experimental/launch_model.py), [scaling study](experimental/scale_models.py) and [temporal ball heads](experimental/temporal_models.py) | Post-impact ball measurements | Offline. Use the [launch benchmark](../../docs/LAUNCH-BENCHMARK.md) for comparisons. |
| [Temporal club heads](experimental/delivery.py) | Estimate club speed, path, attack and expected absolute errors | The selected model supplies Delivery.bin for the active paths above. |

### Try club review

For ordinary 240 fps regulation capture, [horizontal delivery](../../docs/HORIZONTAL-DELIVERY.md) combines a supported pre-impact track with the selected club and measured launch. The model’s predicted error limits for this path include 5° for path and 3° for attack. Optical spin takes priority and the optical-only setting still withholds inferred spin. The separate replay tool below can inspect older footage.

Open **Sessions**, select a recording and use **Replay swing → Club** for a frame-by-frame view. **Experimental · Club delivery** runs automatically in shot details. The tracker can draw a trail without weights. Numerical estimates require the optional exports. Use a real 240 fps recording with a saved launch and at least 21 frames before impact. Both ball types share the tracker. Foam shots can also show a refitted foam speed. The view computes results locally on demand. It never modifies the saved analysis, live capture, carry history, score or game trajectory.

The [tracker](../../iOS/App/Experimental/ClubTrack.swift) uses the saved impact time, subtracts the background, finds moving regions and searches backward for a smooth path approaching the ball. In the final three frames, it also looks near the ball if other motion fills the list of peaks. The visible edge guide requires a moving bright ridge in two adjacent frames and measures tilt in the image only. It does not enter the model. For delivery inference, the last 5–12 **pre-impact** positions are projected onto the plane perpendicular to the camera's sight line through the ball. The nine features per time step are two coordinates, two differences, relative time, three sight-line components and a validity flag. Missing early frames use zero padding. This window covers at most about 50 ms of the downswing. The estimator uses no measured launch speed or angle to predict the club.

For replay, a separate pass uses the video luminance, motion and recorded timestamps to follow the visible takeaway, approach and follow-through. It uses the earlier club track as a starting point, excludes the tracked ball and looks for both bright and dark edges. Short gaps between observations can be shown with linear interpolation. Only consistent observed edges extend the end of the track. A long occlusion, missing footage or the head leaving the camera view limits coverage. The player clock drives the tracer. The additional samples and edge guides never enter delivery inference or scoring.

The [Swift inference code](../../iOS/App/Experimental/ClubLab.swift) checks frame timing, camera placement, track quality and output bounds. It withholds club estimates above 15 mph predicted mean absolute speed error and foam scoring or speed refits above 8 mph. Those are experimental cutoffs. Model error predictions are uncalibrated. Low light, reflections, camera placement and limited depth information can produce misleading results even for accepted tracks.

### Reproduce the study

Use the [Python 3.13 setup](../../README.md), then run from the repository root. Core ML export requires macOS. Use a fresh output folder for a new study.

```sh
python -m pip install -r requirements-vision.txt
D=private/club-lab
python -m vision.models.experimental.club_study "$D"
python -m pip install coremltools==9.0
python -m vision.models.experimental.export_club "$D"
bash ci/run.sh
```

Set `CLUB_MODEL_DIR` to the absolute export directory or include `Delivery.bin` in the standard Trail pack selected by `DIMPLE_HORIZONTAL_DIR`. Neither requires the study flag. The [build phase](../../iOS/Tools/stage-models.sh) retains the `Experimental/Delivery.bin` bundle path and removes stale exports on incremental builds. See [all settings and overrides](../../docs/HORIZONTAL-DELIVERY.md#horizontal-capture-exports). Keep raw weights, private records and calibration files outside Git.

### Synthetic results

The [club scorecard](../../examples/club-lab/club.json) uses 32,768 training, 4,096 development and 8,192 test deliveries. The two networks use identical simulated tracks and 30 epochs each. The track generator varies projection, timing, swing geometry, localization noise and track length. It bypasses image detection. A convolutional network with dilated temporal filters achieved 4.82 mph test mean absolute speed error versus 4.85 mph for one with self-attention. Selection used development speed error. Both were within 3 mph on about 41% of test swings. This small difference does not establish superiority. The fixed-direction control uses a linear fit over the last five positions and assumes a straight path with −3° attack.

The archived [fusion scorecard](../../examples/club-lab/fusion-report.json) uses a separate 49,152 synthetic training pairs and 8,192 evaluation pairs. Metrics are mean absolute errors in regulation speed (mph), elevation and direction (degrees), spin (rpm) and axis (degrees). Each input uses a noisy foam observation with optional spin. The learned and hybrid variants also receive predicted club delivery and predicted errors. The hybrid starts from a centered iron impulse approximation, then learns residual corrections. Speed errors were 3.87 mph for the new ball-only control, 3.51 mph for direct fusion and 3.50 mph for hybrid fusion. The impulse approximation alone gave 8.08 mph. These are conversion experiments before app rejection thresholds. They do not compare against the installed foam models or validate carry. Material response remains an assumption. Paired real strikes with independent reference measurements are needed.

### Short game and tee height study

The [new delivery run](../../examples/club-lab/short-game.json) trained both temporal models for 30 epochs on 65,536 synthetic coordinate tracks, including 4,372 chips at 3–40 mph club speed. Each split covers the 29 clubs and 15 shot types. Driver clearance spans 0–70 mm. Every wood from 3W through 9W has ground and teed shots up to 35 mm. Clearance changes the simulated camera geometry. This study does not retrain the image detectors or teach the club network to detect a tee.

Selection used the 4,096-track development split. The temporal convolution model averaged 4.56 mph absolute error against 4.57 for attention. Their 8,192-track test errors were 4.69 and 4.69 mph. Model rankings this close are inconclusive. For game scoring the estimated error must be at most 8 mph and at most a quarter of the estimate. Under 18 mph, at least eight observations are required and the error limit drops to at most 3 mph.

The [paired audit](../../examples/club-lab/delivery-audit.json) compares the selected model with the earlier temporal convolution weights and scoring rules on the same 43,500 tracks. Both receive identical synthetic pre-impact coordinates. The native impact solver gets the resulting club estimate and exact simulated foam launch angles. The audit bypasses the camera, trigger, ball-speed floor, and spin inference. Both carries use the public still-air flight defaults from level ground. Use this as an impact and delivery diagnostic only.

| Group | Attempts | Previous club speed MAE (mph) | New MAE (mph) | New unscored | Previous launch passes | New launch passes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| All | 43,500 | 5.16 | 4.63 | 6,656 | 7,425 | 7,730 |
| Driver | 1,500 | 6.70 | 6.12 | 269 | 249 | 299 |
| Woods from ground | 5,250 | 5.60 | 4.74 | 739 | 1,078 | 1,223 |
| Woods from tee | 5,250 | 5.46 | 4.75 | 763 | 1,125 | 1,225 |
| Chip | 2,900 | 8.02 | 4.81 | 1,219 | 413 | 451 |
| Chip near 5 yd | 610 | 8.86 | 5.07 | 341 | 43 | 70 |
| Chip near 10 yd | 460 | 5.16 | 4.59 | 132 | 94 | 95 |
| Chip near 15 yd | 351 | 4.13 | 4.64 | 86 | 84 | 76 |
| Chip near 20 yd | 297 | 4.28 | 4.71 | 44 | 64 | 57 |
| Chip near 30 yd | 147 | 4.33 | 5.29 | 12 | 40 | 30 |
| Chip near 40 yd | 37 | 2.93 | 3.65 | 2 | 14 | 13 |

Each chip band uses simulated reference carry within 2.5 yards of the listed distance. No yardage is a model input. Launch passes require regulation speed within 3 mph and both angles within 1.5° on one attempt. Unscored attempts count as failures. No group in the table reaches 90%. The 15–40 yard groups regressed. On all chips, the number within 3 yards changed from 809 to 811, while those within 10 yards fell from 2,101 to 1,464. The new rules reject many more uncertain estimates. Ground-level driver has one observation, so use the height bands for comparisons.

Run this on macOS after the study above. Optional arguments `--incumbent` and `--incumbent-solver` take the previous temporal convolution checkpoint and a second audit executable built with the previous FoamFlight.swift (31cbe33).

```sh
xcrun swiftc -O -parse-as-library iOS/Core/{Ball,Calibration,FoamFlight}.swift \
  iOS/Tools/DeliveryAudit.swift -o "$D/audit"
python -m vision.models.experimental.delivery_audit "$D" "$D/audit" > "$D/delivery-audit.json"
```

### Camera checks

In a separate development system comparison with cached two-stage image detections, the Swift launch fit now accepts 3–15 mph only with at least ten observations, 35 ms of motion, 22 pixels of displacement, upward travel and tighter residuals. The [benchmark](../../docs/LAUNCH-BENCHMARK.md) core rose from 200 to 204 passes in 240 attempts (two no-reads, four gains and zero losses, paired 95% interval +0.42 to +3.33 percentage points). Stress stayed at 27/60 with 19 no-reads, foam rose from 58 to 59/60 with zero no-reads (one gain, paired interval 0 to +5 points), and all 40 whiffs stayed quiet. This is a development replay of the solver with fixed candidate detections. It excludes live capture and is separate from the regulation projection audit.

An independent trigger check on the same short clips repeated the first frame to arm and extended the final observation to cover the recording window. The trigger completed 234/240 core, 57/60 stress and 58/60 foam attempts and 0/40 whiffs. Of the eleven missing strikes, five never armed and three never showed a departure. The obstruction check rejected a long drive, a tap-in and a partial wedge. These artificial timing checks cannot quantify physical walk-throughs, held-out accuracy or iPhone latency.
