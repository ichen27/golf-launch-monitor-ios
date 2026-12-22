# Trail-arm portrait analysis in Dimple

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

For current capture, follow [Behind setup](../iOS/README.md#remember-camera-settings) and choose the club during play. [Record only](../iOS/README.md#continuous-recording-for-field-tests) saves a continuous take without waiting for a trigger. The following training and replay procedures describe the earlier detector. The [three-position camera pack](RTX-LIVE.md) adds another path when installed.

## Training setup

Use the rear lens in portrait beside the right-handed golfer’s trail arm, looking toward the target. The training setup was 2.5 m back, 48 cm toward the feet and 90 cm above the ground, parallel to the target line and about 3° down. See the [original mount protocol](WHOLE-SWING-IOS.md#automatic-portrait-sessions) for comparison runs.

1. Choose the ball type and the club used. For regulation balls use the measured clearance under the ball, from 0 to 102 mm. The learned club model supports driver, 3 or 5 wood, 4–9 iron, PW, GW, SW and LW. Use the faint outline to frame both shoes and the ball. Follow the tilt suggestion for the selected setup mode. The standard loft aliases are 46°, 50°, 56° and 60°. Other regulation clubs support [geometric launch only](ALL-CLUB-REGISTRATION.md).
2. Optionally run **Timing** before selecting the hitting area. A signed, camera-specific sweep is a timing estimate. Without it the result flags the 0 ms assumption. The model accepts a nonnegative readout up to one frame along native sensor rows. Independently check the sweep before using results for validation.
3. In **Hitting zone**, tap the mat or drag a box. No ball or target mark is required to start. The app searches for a stable ball in the box each time. Point the camera down the shot line. Choose **Mark aim** to set a direction by tapping two points on the ground toward the target, near to far. For fixed placement, select **Two marks** and tap the ball center and a point on the floor 1–2 m ahead. Check the lens and tee heights and repeat setup if the camera moves.
4. For [automatic capture](WHOLE-SWING-IOS.md#automatic-portrait-sessions), select a game or **Capture only**, tap **Start Auto** and wait for **Ready to swing**. For a manual take, record one swing near the middle of a ten-second video. The phone saves the full video, then inspects the resting ball patch for sustained motion. A short occlusion with the ball returning to its previous position should not trigger analysis.
5. Open **Review** under the camera or in **Clips**. Check the result, the timing assumption and any no-read reason. Use **Choose impact frame** to select the last frame at rest and retry. Manual results are labeled. An unsuccessful retry preserves any earlier valid result. Export a copy of the estimates and ball track separately from the movie and camera metadata.

The portrait model analyzes an impact crop from the full-body recording. It does not estimate whole-body forces. Portrait gameplay uses experimental regulation-ball estimates or a separate [foam impact simulation](FOAM-PHYSICS.md#portrait-gameplay). Manual takes, hand-selected impact frames and Capture only sessions stay unscored.

## What runs on the phone

[Regulation detection](../iOS/App/PortraitTrigger.swift) checks for a stable bright ball inside the selected box or near the marked spot, then looks for sustained departure with the surrounding surface visible again. A [rolling buffer](../iOS/App/PortraitBuffer.swift) saves native video around each trigger while the camera continues monitoring. In zone mode, the detected resting center anchors each calculation. The second point is projected 1.5 m forward along the marked floor line, or the camera heading if the line is absent. With two marks, a small displacement translates the original ground reference to preserve its direction. A scored launch requires a matching automatic event, a usable track near the trigger, and a game request already active when the ball departed. An interruption, missing frames around impact or a failed solve can leave a video without a score. Portrait Auto caps automatic exposure at 2 ms where supported and honors a shorter user setting.

- In [Foam capture](../iOS/App/FoamTrigger.swift), a stable circular outline supplies a [local ball and mat color sample](../iOS/App/FoamAppearance.swift). Within 65 ms, a compact matching patch moving away over multiple frames can start the save immediately. Otherwise the camera waits up to 1.08 seconds for the ball to reappear, within the normal 1.3 seconds of post-impact video. The timestamp stays at the initial loss. Long obstructions and objects with similar colors can still cause false saves. A pending loss interrupted by a pause, club change or a camera gap over 100 ms can be archived with `automatic.reviewOnly` and cannot score.
- For foam analysis, the reader also samples the two chroma channels. A color change can identify a launch at constant brightness. Three pre-impact frames provide an optional color-contrast view for the grayscale detector. A dark neutral ball can use inverted brightness. The original brightness view remains available. A single view must produce a coherent track and stable fit. The pre-impact club estimate uses the original recording.
- The [capture checks](../iOS/App/PortraitGeometry.swift) use lens height, tee, gravity, focal length and the ball center. Only two-mark mode enforces the original station. Both modes require native 1920 × 1080 video at 240 fps. Off-station estimates are experimental. The app checks the display rotation, timestamps near impact, nominal focal length and exposure. Measurements beyond the supported range are declined.
- The [reader](../iOS/App/PortraitMovie.swift) downsamples full-range luma, rotates into a 540 × 960 working frame and extracts sixteen 464 × 192 frames, six before the selected frame and nine after. The [setup, detection and precision models](PortraitDetector.md) refine a close tap and detect the moving ball. A declined setup refinement retains the user's mark.
- The [solver](PortraitSolver.md) uses the detected track and club silhouette. It estimates speed, elevation, direction, club speed, dynamic loft, path, face angle, attack angle and two strike coordinates. The estimated delivery feeds separate spin rate and circular spin axis models. [Marked-ball rotation](PortraitOptical.md) appears only as a secondary diagnostic. On 500 synthetic shots with projected ink, it returned 38 readings and 21 were within both 300 rpm and 5°. No optical reading was returned on 500 plain strikes or 50 whiffs.
- The flight display runs the shared [Physics Lab solver](../course/engine/flight.js) through a [bundled JavaScriptCore adapter](../course/engine/native.js), using private drag and lift multipliers from [measured launch calibration](WHOLE-FLIGHT.md). Still-air review ends at first landing. Range and course play receive the same launch and coefficients, then apply the game’s wind, obstacles, terrain and ground response. Camera estimates bypass simulated club impact for regulation shots. Foam uses the separate [delivery and contact path](FOAM-PHYSICS.md). New projections identify their engine. Saved traces keep their original coordinates even when the engine changes.
- The app writes `trail-arm-v7.json` on success and can still display v2 through v6 estimates. Geometric launch alone uses `trail-arm-ball-v3.json` with v1 and v2 read compatibility. See [continuous detection](CONTINUOUS-CAPTURE.md) for how the live lock is used. The optional [clubhead detector](PORTRAIT-CLUB.md) uses additional pre-impact rows without changing the launch crops. See the [framing and club comparison](PORTRAIT-ACCURACY.md) for the optional review model. When `clubFromLaunch` is true, the model inferred club delivery from fitted launch and the selected club because the silhouette was unreliable. Track rows contain the zero-based burst frame, crop x, crop y, apparent ball diameter and confidence. Flight points use metres, with forward, right and up coordinates. An eligible automatic game shot stores a separate launch snapshot linked by clip ID. Later corrections in Review leave that snapshot unchanged. Files stay on the device.

Rebuild the local engine with `node course/engine/build.js` after installing the [course dependencies](ENGINE.md#rebuild-and-verify). The script packages `iOS/Fixtures/NativePhysics.js` alongside Physics Lab. No network request or external code is involved. If the bridge cannot evaluate a shot, the projection is unavailable. To check impact and flight against the source across the supported clubs, run `node --test course/engine/native.test.js`.

## Optional foam appearance training

To try varied colors, use a separate destination in the [detector recipe](PortraitDetector.md#reproduce). Start with the same pilot and authorized starting weights.

```sh
D=private/portrait-foam-colors
python -m vision.dual_data "$P" "$D" portrait --foam-colors
python -m vision.dual_ball "$P" "$D" portrait "$WEIGHTS" --count 5000 --device mps
python -m vision.portrait_detector "$P" "$D/portrait" "$D/portrait/models/setup" --device mps
```

Each training burst keeps one smooth ball appearance across all 16 frames. The renderer samples across the hue range and includes dark and light neutral balls. It varies illumination, shade and surface textures while retaining the original camera, club motion, shutter blur, strike trajectories and whiff controls. The appearance settings are saved only with training answers. Development and test renders keep their original appearance and seeds.

The networks still see grayscale images, so the experiment trains for a wider range of brightness and contrast. The engine trajectories remain regulation examples. Compare candidate weights against the baseline on separate colored foam recordings and on regulation controls before changing a phone bundle. Report missed detections and false launches as well as valid tracks.

## Training and checks for the previous v2 baseline

See [v3 training and paired evaluations](PortraitSolver.md#v3-training-and-comparison) for the current estimator and bundle.

Camera training used 5,000 physics strikes and 500 stationary whiff windows. The two motion networks were fine-tuned from a broader detector pair. The setup model used 22,000 patches. Of the strikes, 4,938 yielded usable training tracks. Ten regressors fit launch, club and contact. Three-fold predictions on the training partition supplied the downstream spin inputs. Selection used 494 readable development strikes out of 500.

A separate deterministic engine stream generated 100,000 additional numerical strikes. Each is reconstructible by index. These are spin augmentation examples, not additional full videos. Nearest training strikes provided joint camera residuals from out-of-fold predictions. Reference delivery stays on the training side of that calculation. The augmented rate model reduced development MAE from 446.2 to 441.7 rpm. The camera-only axis model kept its place at 3.75° versus 3.78° for augmentation.

The evaluation below uses a separate seed namespace and checks for duplicate physical strikes across the pilot and new events. Native replay used independently generated, localized synthetic windows with simulated calibration. The earlier system used the pilot detector and Python solver on the same inputs. This is a **system comparison**. Both use the same calibrated projection in the scorer.

| Fresh synthetic panel | Earlier portrait | Native portrait |
| --- | ---: | ---: |
| Strike attempts | 1,000 | 1,000 |
| Readings | 973 | 982 |
| Within 3 mph and 1.5° on both angles | 643 | 661 |
| False launches on 100 whiffs | 0 | 0 |
| Speed MAE | 2.64 mph | 2.64 mph |
| Elevation MAE | 0.88° | 0.87° |
| Direction MAE | 0.34° | 0.32° |
| Club speed MAE | 2.39 mph | 2.40 mph |
| Spin rate MAE | 437 rpm | 444 rpm |
| Spin axis MAE | 3.63° | 3.65° |
| Calibrated carry MAE | 8.80 yd | 8.87 yd |

The paired launch pass difference was +1.8 percentage points, with 112 gains and 94 losses. The 95% paired bootstrap interval was −1.1 to +4.6 points. On the original 500-strike test, passes fell from 332 to 327 while reads rose from 487 to 494. These results do not demonstrate a reliable accuracy improvement. MAE uses returned readings only. Coverage counts every attempt. The [four-panel RGB transfer check](PortraitDetector.md) also found regressions, so the portrait assets are isolated from landscape scoring.

A zone replay with no marks saved all three consecutive swings in a 250 × 250 box. A separate driver replay produced one clip. Moving the box off the ball produced no triggers on the same three-swing sequence. These checks cover operation only.

A continuous synthetic replay through the original fixed-point portrait monitor produced three playable clips from three swings. A separate trigger diagnostic used 500 simulated strikes and 50 whiffs from the development split. It repeated the first and last images of each 16-frame burst to approximate address and follow-through. The detector locked onto 473 strikes, triggered on 455 and triggered on zero whiffs. These short padded sequences cannot measure sensitivity during full swings or actual phone frame loss.

Three full synthetic movies checked automatic and manually selected impact in the iOS simulator. These are integration fixtures drawn from training families. The larger burst study cannot measure missed triggers, inaccurate taps, phone latency, battery consumption or a physical golfer's accuracy. For field validation, reserve a new session with synchronized reference shots and surveyed placement. Keep no-reads in the denominator and separate automatic from hand-corrected takes.

## Reproduce v2 with authorized inputs

Follow [detector training and conversion](PortraitDetector.md) to produce `private/trail-arm/portrait` and the three Core ML assets. Use the same pilot for [optical training](PortraitOptical.md). Supply your own [flight calibration](WHOLE-FLIGHT.md) with drag and lift percentages. For an explicitly uncalibrated simulation use 100 for each. Keep checkpoints, clips and answer keys private.

```sh
set -eu
P=private/pilot
D=private/trail-arm
F=private/flight-study/candidate.json
node course/engine/portrait-training.js "$D/events"
for split in train dev; do
  python -m vision.dual_features "$D/portrait/inputs/$split" "$D/portrait/features/$split" "$D/portrait/models/ball" --device mps
done
python -m vision.dual_study "$D" fit portrait "$P" "$F"
python -m vision.portrait_training fit "$D/events" "$D/final" "$D/portrait"
python -m vision.portrait_export "$D/final" "$D/app/PortraitSolver.bin"
python -m vision.portrait_optical_train "$P" "$D/optical" --portrait "$D/portrait"
cp "$D/optical/Optical.json" "$D/app/Optical.json"
cp "$F" "$D/app/Flight.json"
python -m vision.portrait_training render "$D/events" "$D/fresh"
bash vision/portrait_native/build.sh
python -m vision.portrait_native.run "$D/fresh/inputs/test" "$D/app" "$D/native.jsonl"
python -m unittest discover -s tests -p 'test_portrait*.py'
node --test course/engine/spin-pilot.test.js
```

Use a new output directory for each run. To compare to the earlier system, first run its frozen models on the new input split. Place that system's models under `private/control/portrait/models`, with the same flight calibration. The [native replay](../vision/portrait_native/README.md) reads only input frames and camera metadata. Only scoring needs the answers.

```sh
C=private/control/portrait
python -m vision.dual_features "$D/fresh/inputs/test" "$C/features/test" "$C/models/ball" --device mps
python -c 'from pathlib import Path; from vision.dual_study import predict_folder; predict_folder(Path("private/control/portrait"), "test")'
python -m vision.portrait_score "$D/fresh" "$D/results.json" "$D/native.jsonl" "$C/test-predictions.json" "$D/app/Flight.json"
```

Pass `PORTRAIT_MODEL_DIR="$PWD/private/trail-arm/app"` as an absolute build setting to the regular [SwingScope build](../iOS/README.md). The build copies only the three detector files, solver, optical ranker and flight settings into `Portrait/`. A missing file in a specified bundle fails the build. Omitting the setting leaves recording and playback available without portrait analysis.
