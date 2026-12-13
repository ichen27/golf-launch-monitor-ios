# SwingScope

SwingScope is an experiment in estimating golf launch conditions from one iPhone behind the ball. Indoor nets and outdoor ranges are equally important. This repository contains a flight simulator, a 3D club and ball renderer, and a ball detector trained on rendered images. The iPhone prototype records swings and pairs them with launch monitor readings. Real-world validation is pending.

Choose **Range**, **Play a Course** or **Closest to the Pin** in the [SwingScope app](iOS/README.md). Align the rear camera and wait for **Ready**. A tracked swing plays automatically. The virtual camera follows the ball in flight and through bounce and roll. Watch the earlier fixed-camera [range](examples/ios/swing-range.mp4) and [course](examples/ios/swing-first.mp4) examples. Both use synthetic video in the iPhone simulator with loading time shortened. Open **Sessions** to resume a round or review each shot, its readings and its video. [Session storage and integration guide](docs/GAME-SESSIONS.md).

The orange tracer follows the simulated path in 3D and on the overhead map. The white ball moves in sync in both views. A ring marks first contact. Club colors show where each ball stopped on the range or current hole. Closest to the Pin uses first contact for its dots and scoring. The key below the map shows the clubs used, with counts for repeated shots. Swipe the key to see additional clubs. Arrows flag shots beyond the map. Choose **Course replay** in a saved session to watch the shot again. These browser previews show a [driver in flight](examples/range/live-tracer.png) and the [three-club dispersion map](examples/range/club-dots.png) using simulated shots.

**[Download the trained BallNet detector and training data](https://github.com/ichen27/golf-launch-monitor-ios/releases/tag/ballnet-shots-v0.1.0)** · [Asset index and training instructions](docs/BALLNET.md)

Explore the [shot library and tracking results](docs/SHOTS.md) for 33 clubs, partial swings, shaped shots and mishits. Try **50% 6 iron** or **PW chip** from the Range example menu.

The [color and lighting study](docs/COLOR.md) compares the original and retrained detectors. Try **Orange foam** or **Yellow foam** from the example menu on Mac.

![Range, Play a Course and Closest to the Pin on iPhone](examples/ios/game-modes.png)

**[Browse the golf asset library](examples/kit/README.md)** · Search reusable scenery, materials and camera systems. Download the offline gallery, Unity package or editable project.

**[Try Tour Range for Mac](docs/TOUR-RANGE.md)** · Five coastal targets, simulated shots and a continuous 3D follow camera. Press Tab to scout the range.

**[Camera calibration, flight experiments and field validation](docs/FIELD-STUDY.md)**

**[Play SwingScope Golf in Unity](Unity/README.md)** · [Mac, editable project and iOS downloads](Unity/README.md#downloads)

Play all 18 Pebble Beach holes, Range and Closest to Pin with Tour Range terrain, lighting and water. Press **G** between shots to [inspect a green](Unity/README.md#inspect-a-green). Open **Tour Range** between shots and choose **Back to Golf** to resume your round.

![Four playable modes in SwingScope Golf](examples/range/unity/modes.jpg)

**[Open the driving range](examples/range/range.html)** · [Practice controls](docs/RANGE.md)

![Driving range with transverse yardage lines and a yellow centerline](examples/range/driving-range.png)

**[Play Pebble Beach](examples/pebble/index.html)** · [Controls, course data and validation](docs/PEBBLE.md)

The app starts on hole 1 and accepts recorded shots with complete launch data. The standalone HTML opens on the seventh in Chrome and accepts presets, manual readings and local CSV files. Putting is automatic on both platforms.

**[Browse all experiments, graphs, data and tests](docs/RESULTS.md)**

![Camera heights and angles in matched simulated swings](examples/analytics/placement.svg)

[Inspect clubhead speed and spin](examples/motion/index.html) · [Read the simulation results and reproduce training](docs/MOTION.md)

Download the self-contained impact report and open it locally to step through actual rendered frames. The app checks for visible rotation and labels spin as optical, estimated or unavailable. Clubhead speed remains a Python experiment.

[Foam at Home](docs/FOAM.md) simulates a regulation shot from a tracked foam strike. The app keeps the original foam reading and a separate projected flight. The transfer model has only seen simulated pairs. Real carry error is unknown.

![Simulated regulation flight from a synthetic foam strike](examples/ios/foam-flight.png)

[Run the iPhone recorder or Mac replay](iOS/README.md) · [Inspect a tracked shot](examples/ios/track.png) · [See the estimate](examples/ios/estimate.png)

![SwingScope alignment on a synthetic outdoor iron shot](examples/ios/setup.png)

The source checkout runs in collection mode until you export a local detector. All illustrated readings come from synthetic footage.

[Model design and benchmark](docs/MODELS.md) · [Compare 36 placements](docs/PLACEMENT.md) · [Open the interactive report](examples/placement.html) · [Watch four views](examples/placement.mp4)

[Watch the camera replay](examples/tracking.mp4) · [Train and evaluate the vision pipeline](docs/VISION.md)

Open [the offline flight chart](examples/flight.html) locally in a browser. Its built-in coefficients are illustrative. The chart plots the side and top views of a shot through first landing. Use the steps below to calibrate it from your own authorized data.

## Run a shot

Use Python 3.13. From the repository root on macOS or Linux, run:

```sh
python3.13 -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements.txt
mkdir -p private
python flight.py 125 15 0 3200 8 --trace private/trajectory.csv
```

Inputs in order are ball speed in mph, elevation in degrees, heading in degrees, spin in rpm and axis tilt in degrees. Positive heading and tilt point right. The trace contains seconds and forward, right and up positions in meters at 240 Hz plus first landing. The command prints horizontal carry, lateral displacement, peak height, hang time and landing angle. Use a fresh trace path each time. [Sample output](examples/shot.json) uses those inputs with the default coefficients.

## Fit and compare

For the optional research workflow supply a compatible, locally authorized export. No sign-in, network service or GPU is needed after dependency installation.

```sh
mkdir -p private
python evaluate.py private/shots.csv private/model.json
python flight.py 125 15 0 3200 8 --model private/model.json
python preview.py private/model.json private/flight.html
python camera.py private/shots.csv private/base
python camera.py private/shots.csv private/wide --broaden
```

The [experiment guide](docs/RESEARCH.md) explains the schema, confidence limits, methods and evaluation. Keep exports, reports and trained weights under the ignored private directory. No personal records or fitted parameters are bundled here. The [planning document](docs/PLAN.md) covers longer-term aims.

## Validation and changes

Run `bash ci/run.sh` in the active virtual environment. This installs the test dependencies, runs Ruff and executes the tests. Node.js 22 or newer is required for the course tests and enables the browser-math parity test. Use a focused branch and pull request. Include test results and a synthetic reproducer when reporting a problem. Never attach private shot files to an issue.

## Rights and third-party materials

The original SwingScope code and artifacts are available for inspection. No redistribution license has been granted. Third-party data and packages retain their own terms. See the [course data and software notices](docs/PEBBLE.md) for OpenStreetMap, USGS and Three.js, and the [Unity project notes](Unity/README.md) for the player builds.
