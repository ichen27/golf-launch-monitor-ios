# SwingScope models

[Active definitions](active/) feed the standard iPhone analysis. [Experimental definitions](experimental/) support offline studies and optional, read-only club review. [Deprecated models](deprecated/) are kept for legacy scoring and historical comparisons. This separation describes deployment status. Real-world accuracy still needs validation.

[Training and evaluation coverage](../../docs/TRAINING-COVERAGE.md) documents the 29 clubs, 15 shot types, scene variations, split checks and sample datasets.

## Active models

The [iOS setup guide](../../iOS/README.md) explains how to install the local exports in `iOS/Fixtures`. A checkout without BallNet supports collection and replay.

| Export | When it runs | Source |
| --- | --- | --- |
| BallNet.bin | Setup, manual analysis, 120 fps and fallback when the two-stage path fails | [BallNet](active/ball.py) |
| DenseBall.bin | Find candidates on automatic 240 fps recordings | [DenseBall](active/ball.py) |
| PrecisionNet.bin | Refine candidate centers and diameters | [PrecisionNet](active/ball.py) |
| SpinModels.json | Score optical rotation when available and supply a regulation-only spin estimate | [Optical ranker](active/optical.py) and [spin export](active/ios_spin.py) |

The [native launch solver](../../iOS/Core/Launch.swift) and [flight integrator](../../iOS/Core/FoamFlight.swift) are numerical calculations. They do not add neural networks to the list.

## Deprecated foam translation

| Export | Status | Source |
| --- | --- | --- |
| FoamModel.json | Version 1 still scores eligible foam shots when installed. | [Legacy training](deprecated/foam.py) |
| FoamExtended.json | Version 2 still handles out-of-range launches from version 1. | [Legacy training](deprecated/foam.py) |
| Fusion.json | Retired from club replay and excluded from app builds. | [Archived study](deprecated/fusion.py) |

The app marks legacy carry in shot details and replay. Missing translation weights leave foam launch readings available without projected scores. Existing shots keep their saved results. The proposed club-based replacement needs independent validation before adoption.

Use the shared [contact equations](../paired_contact.py) and [paired simulator](../paired_impact.py) for new physics work. They run independently of the translation models. The historical training entry point `python -m vision.foam` remains available. To reproduce the archived fusion results after training the club model, run `python -m vision.models.deprecated.fusion private/club-lab`.

## Experimental models

| Family | Purpose | Deployment |
| --- | --- | --- |
| [ClubNet](experimental/clubnet.py) and [SpinNet](experimental/spinnet.py) | Original camera motion study | Offline. SpinNet training also produces the optical ranker exported for iOS. |
| [Launch correction](experimental/launch_model.py), [scaling study](experimental/scale_models.py) and [temporal ball heads](experimental/temporal_models.py) | Post-impact ball measurements | Offline. Use the [launch benchmark](../../docs/LAUNCH-BENCHMARK.md) for comparisons. |
| [Temporal club heads](experimental/delivery.py) | Estimate club speed, path, attack and expected absolute errors | Only the selected head is available in optional review builds. |

### Try club review

Open **Sessions**, select a recording and use **Replay swing → Club** for a frame-by-frame view. **Experimental · Club delivery** runs automatically in shot details. The tracker can draw a trail without weights. Numerical estimates require the optional exports. Use a real 240 fps recording with a saved launch and at least 21 frames before impact. Both ball types share the tracker. Foam shots can also show a refitted foam speed. The view computes results locally on demand. It never modifies the saved analysis, live capture, carry history, score or game trajectory.

The [tracker](../../iOS/App/Experimental/ClubTrack.swift) uses the saved impact time, subtracts the background, finds moving regions and searches backward for a smooth path approaching the ball. In the final three frames, it also looks near the ball if other motion fills the list of peaks. The visible edge guide requires a moving bright ridge in two adjacent frames and measures tilt in the image only. It does not enter the model. For delivery inference, the last 5–12 **pre-impact** positions are projected onto the plane perpendicular to the camera's sight line through the ball. The nine features per time step are two coordinates, two differences, relative time, three sight-line components and a validity flag. Missing early frames use zero padding. This window covers at most about 50 ms of the downswing. The estimator uses no measured launch speed or angle to predict the club.

For replay, a separate pass uses the video luminance, motion and recorded timestamps to follow the visible takeaway, approach and follow-through. It uses the earlier club track as a starting point, excludes the tracked ball and looks for both bright and dark edges. Short gaps between observations can be shown with linear interpolation. Only consistent observed edges extend the end of the track. A long occlusion, missing footage or the head leaving the camera view limits coverage. The player clock drives the tracer. The additional samples and edge guides never enter delivery inference or scoring.

The [Swift inference code](../../iOS/App/Experimental/ClubLab.swift) checks frame timing, camera placement, track quality and output bounds. It withholds club estimates above 15 mph predicted mean absolute speed error and the foam speed refit above 8 mph. Those are experimental cutoffs. Model error predictions are not calibrated confidence intervals. Low light, reflections, calibration error and limited depth information can produce misleading results even for accepted tracks. A missing launch cannot be recovered here.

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

Build with `SWINGSCOPE_EXPERIMENTS=YES` and follow the [iOS build instructions](../../iOS/README.md). Set `CLUB_MODEL_DIR` to an absolute path if using another output directory. The [build phase](../../iOS/Tools/stage-models.sh) copies only `Delivery.bin` into the separate Experimental resource directory. Standard builds remove stale experimental exports. Keep raw weights, private records and calibration files outside Git.

### Synthetic results

The [club scorecard](../../examples/club-lab/club.json) uses 32,768 training, 4,096 development and 8,192 test deliveries. The two networks use identical simulated tracks and 30 epochs each. The track generator varies projection, timing, swing geometry, localization noise and track length. It bypasses image detection. A convolutional network with dilated temporal filters achieved 4.82 mph test mean absolute speed error versus 4.85 mph for one with self-attention. Selection used development speed error. Both were within 3 mph on about 41% of test swings. This small difference does not establish superiority. The fixed-direction control uses a linear fit over the last five positions and assumes a straight path with −3° attack.

The archived [fusion scorecard](../../examples/club-lab/fusion-report.json) uses a separate 49,152 synthetic training pairs and 8,192 evaluation pairs. Metrics are mean absolute errors in regulation speed (mph), elevation and direction (degrees), spin (rpm) and axis (degrees). Each input uses a noisy foam observation with optional spin. The learned and hybrid variants also receive predicted club delivery and predicted errors. The hybrid starts from a centered iron impulse approximation, then learns residual corrections. Speed errors were 3.87 mph for the new ball-only control, 3.51 mph for direct fusion and 3.50 mph for hybrid fusion. The impulse approximation alone gave 8.08 mph. These are conversion experiments before app rejection thresholds. They do not compare against the installed foam models or validate carry. Material response remains an assumption. Paired real strikes with independent reference measurements are needed.
