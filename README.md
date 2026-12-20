# SwingScope

SwingScope is an experiment in estimating golf launch conditions from one iPhone behind the ball. Indoor nets and outdoor ranges are equally important. This repository contains a flight simulator, a 3D club and ball renderer, and a ball detector trained on rendered images. The iPhone prototype records swings and pairs them with launch monitor readings. Real-world validation is pending.

The iPhone app appears as **Dimple** on the home screen. Its [name, mark, colors and type](iOS/README.md#brand) are separate from this research project, which keeps the SwingScope name. So do the Xcode project, scheme and bundle identifier, which lets saved sessions carry over.

[Compare camera accuracy improvements](docs/CAMERA-ACCURACY.md) across Behind, Trail and Lead using separate training and confirmation swings.

**[Dimple measurement standard](docs/MEASUREMENT-STANDARD.md)** · Define ball, club and impact evidence, check training splits and [score model returns](docs/MEASUREMENT-SCORE.md) against every attempted shot.

[Four Omniverse environments](docs/OMNIVERSE-VENUES.md) share one golfer, grip and seven-iron across the range, practice room, simulator and fairway.
[Dimple phone capture](docs/DIMPLE-CAPTURE.md) renders the shared swing with recorded camera geometry, exposure timing and orientation, then writes native phone-style movies for replay.

[Trail replay and three-camera rendering](docs/TRAIL-ROOM.md) compares ball selection on 216 recorded clips and separates the effect of room training from changes to tracking.

Choose [Play → Shot Lab](iOS/README.md#shot-lab) for a live camera, shot numbers and impact diagrams. The same session keeps the footage and readings together. Use **More → Arc Lab → Build a shot** to explore hypothetical swings.

[Compare portrait and landscape recordings](docs/WHOLE-SWING.md) with independent calibration, per-view models and held-out shot scoring. Choose **More → Record only** for standalone capture. With the optional [trail-arm models](docs/PORTRAIT-TRAINING.md), choose **Range → Behind → Set up camera**, confirm your club, ball and hitting area, then choose **Start Range** for [hands-free capture and experimental gameplay](docs/WHOLE-SWING-IOS.md#automatic-portrait-sessions). Review recordings under **Sessions → Clips**. Comparative evaluation runs offline.

[Export Dimple flights to Arc Lab](docs/ARC-LAB.md) to replay saved range traces or isolate the effect of replacing estimated spin with reference spin. The optional [Unity replay](docs/ARC-LAB.md#unity-replay) draws both paths on a level version of the Dimple range.

[Check automatic screen alignment and sensor timing](docs/SCREEN-CHECK.md), [test spin rate and axis separately](docs/DELIVERY-CALIBRATION.md) and [compare flight calibrations](docs/FLIGHT-CALIBRATION.md) on matched replays. These studies run offline.

[Test spin from club delivery and strike location](docs/SPIN-EVIDENCE.md) on a [balanced physics pilot](docs/SPIN-PILOT.md) and paired phone replays.

[Shared physics](docs/ENGINE.md) · Dimple uses Arc Lab’s Physics Lab solver for new regulation trajectories, club-based foam projections, Shot Lab and gameplay. Test swing torque, shaft flex, club contact, air and ground in Physics Lab. [Generate camera clips](docs/ENGINE-VIDEO.md) for blind replay.

[Physics engine build plan](docs/PHYSICS-BUILD-PLAN.md) · Compare two collision models on 14 synthetic strikes, inspect energy and momentum, and replay both predictions in Arc Lab.

[Compare rigid and flexible shafts](docs/GRIP-STUDY.md) with the same prescribed grip motion in an offline experiment. Includes synthetic driver and seven-iron examples.

[Training and evaluation coverage](docs/TRAINING-COVERAGE.md) documents the 29 clubs, 15 shot types, scene variations, split checks and sample datasets.

[Active and experimental models](vision/models/README.md) · See which models ship, how to reproduce the club study and how to try experimental shot review.

[Research and third-party sources](#research-and-third-party-sources)

**[Build SwingScope with Unity on iPhone](iOS/README.md#unity-graphics-in-swingscope)** to use the Tour Range scenery in camera games, Shot Builder and saved course replays. Open **More → Arc Lab → Watch in 3D** for standalone practice in a build with Unity.

For a simulated ball flight, choose **Range**, **Play a Course** or **Closest to the Pin** in the [SwingScope app](iOS/README.md). Under [Position](examples/ios/README.md#choose-a-position), tap **Behind** for full-body replay or **Trail side** for a [close-up of the clubhead and ball](docs/HORIZONTAL-VIEWS.md). Each game keeps its saved position. For unscored experiments in Range, choose [Lead side](docs/STRIKE.md) or [Trail side → Impact review](docs/TRAIL-IMPACT.md). The latter uses a closer mount and estimates contact and spin on a plain white ball.

For regular play, check the game options, tap **Set up camera**, confirm equipment and mark the hitting zone. Wait for **Ready**. A tracked swing plays automatically. The virtual camera follows the ball in flight and through bounce and roll. Watch the earlier fixed-camera [range](examples/ios/swing-range.mp4) and [course](examples/ios/swing-first.mp4) examples. Both use synthetic video in the iPhone simulator with loading time shortened. Open **Sessions** to resume a round or review each shot, its readings and its video. [Session storage and integration guide](docs/GAME-SESSIONS.md).

Open **More → Arc Lab → [Build a shot](docs/RANGE.md#shot-lab)** to explore a simulated swing without the camera. Drag the contact point toward the heel or toe and change clubhead speed, face angle, club path, dynamic loft or attack angle. Play the resulting shot in 3D. Test flights stay out of your sessions.

The orange tracer follows the simulated path in 3D and on the overhead map. The white ball moves in sync in both views. A ring marks first contact. Club colors show where each ball stopped on the range or current hole. Closest to the Pin uses first contact for its dots and scoring. The key below the map shows the clubs used, with counts for repeated shots. Swipe the key to see additional clubs. Arrows flag shots beyond the map. Choose **Course replay** in a saved session to watch the shot again. These browser previews show a [driver in flight](examples/range/live-tracer.png) and the [three-club dispersion map](examples/range/club-dots.png) using simulated shots.

**[Download the trained BallNet detector and training data](https://github.com/ichen27/golf-launch-monitor-ios/releases/tag/ballnet-shots-v0.1.0)** · [Asset index and training instructions](docs/BALLNET.md)

Explore the [shot library and tracking results](docs/SHOTS.md) for 33 clubs, partial swings, shaped shots and mishits. Try **50% 6 iron** or **PW chip** from the Range example menu.

The [color and lighting study](docs/COLOR.md) compares the original and retrained detectors. Try **Orange foam** or **Yellow foam** from the example menu on Mac.

[Explore the iPhone interface and shot history](examples/ios/README.md)

**[Play](examples/ios/impact/play.png) · [Round setup](examples/ios/impact/round.png) · [7-iron impact](examples/ios/impact/7-iron.png) · [Driver impact](examples/ios/impact/driver.png)**

The first two screens are from the iPhone simulator. The impact examples use illustrative inputs in the native review component. Open a shot in Sessions to see **Impact** and **Data**. The diagrams distinguish the swing path, face orientation and ball launch. Strike location is an estimate where supported. A missing reading stays unavailable. The saved game result remains separate from later analysis of the clip.

**[Browse the golf asset library](examples/kit/README.md)** · Search reusable scenery, materials and camera systems. Download the offline gallery, Unity package or editable project.

**[Try Tour Range for Mac](docs/TOUR-RANGE.md)** · Five coastal targets, simulated shots and a continuous 3D follow camera. Press Tab to scout the range.

**[Camera calibration, flight experiments and field validation](docs/FIELD-STUDY.md)**

**[Launch benchmark v1](docs/LAUNCH-BENCHMARK.md)** · Compare models on the same 400 development and 2,000 held-out synthetic clips. Score regulation launches, difficult shots, foam and false launches separately.

**[Temporal launch models](docs/TEMPORAL.md)** · Compare 22 trained checkpoints across six architectures, two seeds and up to 96,000 synthetic training clips. [Download weights and predictions](https://github.com/ichen27/golf-launch-monitor-ios/releases/tag/temporal-launch-v1)

**[Try the two-stage launch estimator](docs/TRAJECTORY.md)** on a calibrated burst. Download the two models and replay the synthetic evaluation, including missed shots and calibration sensitivity. Real phone accuracy remains unverified.

[Compare eight trained models and an ensemble](docs/SCALING.md) on synthetic shots. Download the checkpoints and replay the same comparisons, including no-reads and large speed errors.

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

[Foam physics](docs/FOAM-PHYSICS.md) covers matched impact scenarios, practice-ball trajectories and the experimental club-based simulation. With the club estimator installed, new foam shots can score using the selected club, pre-impact motion and two tracked launch angles. Shots without reliable inputs stay unscored. [Earlier translation models](docs/FOAM.md) are retired. Real carry error remains unknown.

[Archived flight screenshot from the retired estimator](examples/ios/foam-flight.png)

[Omniverse camera models and rollback](docs/RTX-LIVE.md) · [Run the iPhone recorder or Mac replay](iOS/README.md) · [Inspect a tracked shot](examples/ios/track.png) · [See the estimate](examples/ios/estimate.png)

![SwingScope alignment on a synthetic outdoor iron shot](examples/ios/setup.png)

The source checkout runs in collection mode until you export a local detector. All illustrated readings come from synthetic footage.

[Model design and benchmark](docs/MODELS.md) · [Compare unmarked-ball impact views](docs/IMPACT-VIEWS.md) · [Compare 36 placements](docs/PLACEMENT.md) · [Open the interactive report](examples/placement.html) · [Watch four views](examples/placement.mp4)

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

The [seven-iron contact study](docs/IRON-SPIN.md) compares launch spin from club delivery and phone replay, checks whole-body loads, and evaluates bounce and rollout in the Omniverse scenes. The experimental models remain offline.

The [experiment guide](docs/RESEARCH.md) explains the schema, confidence limits, methods and evaluation. Keep exports, reports and trained weights under the ignored private directory. No personal records or fitted parameters are bundled here. The [planning document](docs/PLAN.md) covers longer-term aims.

## Validation and changes

Run `bash ci/run.sh` in the active virtual environment. This installs the test dependencies, runs Ruff and executes the tests. Node.js 22 or newer is required for the course tests and enables the browser-math parity test. Use a focused branch and pull request. Include test results and a synthetic reproducer when reporting a problem. Never attach private shot files to an issue.

## Research and third-party sources

### Ball flight, impact and calibration

- **Lyu, Kensrud, Smith and Tosaya (2018).** The measured variation in drag and lift motivated SwingScope's original aerodynamic approximations in `flight.py`. A separate benchmark reconstructed the paper's KK ball drag and lift fits from Figures 3b and 4b and reproduced 266.7 m of carry for the roughly 268 m case in Figure 5. The reconstructed curves are used in that benchmark. The app uses its own bounded five-term profile or built-in defaults. [Aerodynamics of Golf Balls in Still Air](https://doi.org/10.3390/proceedings2060238) · [Benchmark code](vision/field_physics.py) · [Flight and impact study](docs/FIELD-STUDY.md#flight-and-impact)
- **McNally, Lambeth and Brekke (CVPR Workshops 2023).** Their fit to outdoor launch and flight data provided a precedent for calibrating aerodynamics after launch. SwingScope's historical study fits five scalar parameters against normalized virtual-range outputs. The paper fits a neural network that predicts aerodynamic coefficients during flight. [Combining Physics and Deep Learning Models to Simulate the Flight of a Golf Ball](https://openaccess.thecvf.com/content/CVPR2023W/CVSports/papers/McNally_Combining_Physics_and_Deep_Learning_Models_To_Simulate_the_Flight_CVPRW_2023_paper.pdf) · [SwingScope fitting method](docs/RESEARCH.md#flight-model)
- **Cross and Dewhurst (2018).** Their ball-dependent impact and spin findings informed the review of foam-to-regulation transfer, where the projection is sensitive to ball properties. SwingScope trained its transfer models on simulated impact pairs with assumed rebound parameters. [Launch Speed, Angle and Spin in Golf](https://digitalcommons.uri.edu/mcise_facpubs/166/) · [Foam transfer method](docs/FOAM.md#how-the-conversion-learns)
- **Historical Trackman shot export.** A private export of 1,569 shots supplied 274 complete normalized virtual-range rows for aerodynamic fitting and held-out-by-date evaluation. Club and player labels were excluded. With exported spin as input, mean absolute carry error against normalized Trackman carry fell from 6.88 to 1.65 yd. Earlier-date launch readings also seeded the separate synthetic rear-camera experiment. The raw export stays private. Trackman normalization reports modeled distances under standardized conditions, so these results measure model agreement. [Trackman normalization](https://www.trackman.com/blog/normalization-feature-explained) · [Fit and camera methods](docs/RESEARCH.md)

### Camera tracking and synthetic training

The published BallNet detector was trained on project-rendered images. SwingScope uses calibrated geometry to estimate launch from timed ball positions and apparent diameters. Independent paired iPhone accuracy remains unknown. [Detector and training data](docs/BALLNET.md) · [Launch model](docs/MODELS.md) · [Field validation protocol](docs/FIELD-STUDY.md)

- **Torralba, Isola and Freeman, Foundations of Computer Vision.** The camera modeling chapter was consulted when reviewing perspective, calibration and the depth ambiguity of a single camera. [Camera Modeling and Calibration](https://visionbook.mit.edu/imaging_geometry.html)
- **Tremblay et al. (CVPR Workshops 2018).** Domain randomization was a precedent for varying pose, lighting and appearance in synthetic training, then testing real-footage fine-tuning. SwingScope's renderer varies those conditions. Real-footage fine-tuning remains a proposed experiment for the published detector. [Training Deep Networks with Synthetic Data: Bridging the Reality Gap by Domain Randomization](https://arxiv.org/abs/1804.06516) · [SwingScope placement study](docs/PLACEMENT.md)
- **Rozumnyi et al. (ICCV 2021).** FMODetect's blurred synthetic objects on real backgrounds provided a precedent for compositing rendered balls over empty range or practice-bay imagery. The field-study renderer supports local background plates as an optional experiment. [FMODetect: Robust Detection of Fast Moving Objects](https://openaccess.thecvf.com/content/ICCV2021/papers/Rozumnyi_FMODetect_Robust_Detection_of_Fast_Moving_Objects_ICCV_2021_paper.pdf) · [Field rendering recipe](docs/FIELD-STUDY.md#reproduce-the-synthetic-experiments)
- **Kienzle et al. (CVPR Workshops 2025 and WACV 2026).** The 2025 paper was a precedent for using simulated 2D tracks to infer trajectory and spin direction. The 2026 paper informed the proposed combination of real-image detection with synthetic trajectory training. Table-tennis spin classification offers a comparison for study design. Golf spin rate still needs its own reference measurements. [Towards Ball Spin and Trajectory Analysis in Table Tennis Broadcast Videos via Physically Grounded Synthetic-to-Real Transfer (2025)](https://arxiv.org/abs/2504.19863) · [Uplifting Table Tennis: A Robust, Real-World Application for 3D Trajectory and Spin Estimation (2026)](https://kiedani.github.io/WACV2026/index.html)
- **Ponglertnapakorn and Suwajanakorn (CVPR Workshops 2025).** Their monocular 3D trajectory method provided a comparison for learning from simulated tracks. SwingScope's short impact videos require a solution that works without seeing a landing point. [Where Is the Ball: 3D Ball Trajectory Estimation From 2D Monocular Tracking](https://openaccess.thecvf.com/content/CVPR2025W/CVSPORTS/papers/Ponglertnapakorn_Where_Is_The_Ball_3D_Ball_Trajectory_Estimation_From_2D_CVPRW_2025_paper.pdf)
- **Menke-Zumbrägel, Brinkmann and Hein (icSPORTS 2023).** Their audio and monocular-video method provided a comparison for estimating vertical launch angle from blur near impact. Their test used a camera facing the golfer and a Garmin R10 reference. SwingScope's rear view requires separate validation. [Vertical Launch Angle Measurement of a Golf Ball Using Audio and Monocular Video Data](https://www.scitepress.org/Link.aspx?doi=10.5220%2F0012163200003587)
- **Huang et al. (2019).** TrackNet's use of consecutive frames informed the proposal to test post-shot localization across multiple frames. The published BallNet uses RGB patches from individual frames. [TrackNet: A Deep Learning Network for Tracking High-speed and Tiny Objects in Sports Applications](https://arxiv.org/abs/1907.03698)
- **Apple iPhone 16 Pro technical specifications.** The 240 fps slow-motion mode provided a frame-rate reference for the camera simulations. Exposure, row timing and other optical parameters in those studies are modeled assumptions. [Apple technical specifications](https://support.apple.com/en-us/121031) · [Camera and lens assumptions](docs/PLACEMENT.md)
- **USGA equipment rules and Titleist Pro V1.** The regulation simulation uses the USGA limits of 45.93 g maximum mass and 42.67 mm minimum diameter. The Pro V1's published 388-dimple count informed the rendered ball's cosmetic shading. The shading leaves flight coefficients unchanged. [USGA ball rules](https://www.usga.org/etc/designs/usga/content/rule-book/rule-14324.html) · [Titleist Pro V1](https://www.titleist.com/product/pro-v1/T2029S-H67.html) · [Rendered equipment](docs/PLACEMENT.md)
- **PING G440 MAX and G440 HL.** Published driver specifications informed the modeled 203 g head and 58.5° shaft inclination. The iron specifications supplied the 7-iron’s 62° lie angle and a scale reference for shaft lengths. The rendered club shapes and impact behavior are project approximations. [G440 MAX driver](https://ping.com/en-us/golf-clubs/drivers/g440-max-driver) · [G440 HL iron](https://ping.com/en-us/golf-clubs/irons/g440-hl-iron) · [Rendered equipment](docs/PLACEMENT.md)
- **Launch-monitor and product references.** Trackman's TM4 RCT and OERT guidance and the iO specifications informed which spin readings to treat as measured in a field test. Its spin-axis examples informed the caution around shot-shape estimates, and its club-speed definition informed the separate clubhead experiment. Rapsodo's patterned-ball guidance was a reference for testing custom dot markings. xShot was reviewed as a product example of overhead iPhone capture and simulator play. [TM4 ball guidance](https://support.trackmangolf.com/hc/en-us/articles/38067361673627-TM4-Supported-Golf-Balls-for-TM4) · [TM4 OERT](https://support.trackmangolf.com/hc/en-us/articles/36772396790427-TM4-What-is-OERT) · [Trackman iO](https://www.trackman.com/golf/launch-monitors/trackman-io) · [Spin axis](https://www.trackman.com/blog/spin-axis) · [Club speed](https://www.trackman.com/blog/what-is-club-speed) · [Rapsodo golf FAQ](https://rapsodo.com/pages/frequently-asked-golf-questions-faq?s=mlm) · [xShot](https://xshotgolf.com/) · [Club and spin experiments](docs/MOTION.md)

### Course data, gameplay and graphics

- **© OpenStreetMap contributors.** Mapped hole routes and surfaces such as tees, fairways, greens and bunkers were converted into the simulator's local coordinate system. The modified vector database is available under ODbL 1.0. [OpenStreetMap attribution and license](https://www.openstreetmap.org/copyright) · [Course vectors](course/layout.json) · [Extraction bounds and method](docs/PEBBLE.md#rebuild-and-validate)
- **USGS 3D Elevation Program.** The public-domain 1 m `USGS_1M_10_x59y405_CA_AZ_FEMA_R9_Lidar_2017_D18` tile was cropped and quantized to produce the Pebble Beach elevation grid. [Original USGS tile](https://prd-tnm.s3.amazonaws.com/StagedProducts/Elevation/1m/Projects/CA_AZ_FEMA_R9_Lidar_2017_D18/TIFF/USGS_1M_10_x59y405_CA_AZ_FEMA_R9_Lidar_2017_D18.tif) · [Grid provenance](docs/PEBBLE.md#scope-and-evidence)
- **Pebble Beach Golf Links scorecard.** Published blue-tee yardages were used to fit the mapped course starts, totaling 6,802 yd. The scorecard supplies the hole pars, totaling 72. [Official scorecard](https://www.pebblebeach.com/content/uploads/PebbleBeach-Scorecard.pdf) · [Course preparation code](course/prepare.py) · [Yardages and pars](course/physics.js)
- **Trackman Performance Studio fixed auto-putting.** The Pebble Beach game uses Trackman's 10 ft and 65 ft cutoffs for assigning one, two or three putts. SwingScope also counts a ball resting within 54 mm of the cup center as holed. [Trackman Auto Putting in TPS](https://support.trackmangolf.com/hc/en-us/articles/36934481228059-Virtual-Golf-Auto-Putting-In-TPS) · [Scoring code](course/physics.js)
- **Unity Tour Range visual references.** Trackman Virtual Golf 3 was reviewed for cast tree shadows and layered hills. Foresight FSX Play was reviewed for cliffs, bunker edges, mowing patterns and shoreline foam. Full Swing GOLF was reviewed for overlapping terrain, visible sand and a varied tree line. These references guided the visual review of the separate Unity player. [Trackman Virtual Golf 3](https://www.trackman.com/blog/virtual-golf-3-and-tps-10) · [Foresight FSX Play](https://www.foresightsports.com/pages/fsx-play) · [Full Swing GOLF](https://www.fullswinggolf.com/full-swing-golf-software/) · [Tour Range scene notes](docs/TOUR-RANGE.md)
- **Poly Haven assets for Unity.** The Kloofendal panorama supplies the sky, Knotted Pine Bark supplies tree bark, Seaside Rock supplies cliff textures, Grass Ground supplies fescue textures and Sand 01 supplies sand textures. The asset inventory lists artists and bundled files under CC0. [Kloofendal 48d Partly Cloudy Pure Sky](https://polyhaven.com/a/kloofendal_48d_partly_cloudy_puresky) · [Knotted Pine Bark](https://polyhaven.com/a/knotted_pine_bark) · [Seaside Rock](https://polyhaven.com/a/seaside_rock) · [Grass Ground](https://polyhaven.com/a/grass_ground) · [Sand 01](https://polyhaven.com/a/sand_01) · [Asset inventory and credits](docs/TOUR-RANGE.md#third-party-assets)
- **Fraunces and Bricolage Grotesque.** The app and its bundled course pages set headlines and large numbers in Fraunces, © 2018 The Fraunces Project Authors, under the SIL Open Font License 1.1. The bundled files are a subset fixed at the soft, upright 400 weight under the name Fraunces Soft, with equal-width digits added. The Dimple wordmark is drawn from Bricolage Grotesque ExtraBold outlines, © 2022 The Bricolage Grotesque Project Authors, also under the Open Font License. [Fraunces](https://github.com/undercasetype/Fraunces) · [Bricolage Grotesque](https://github.com/ateliertriay/bricolage) · [Bundled license](iOS/App/Fonts/OFL.txt) · [How the files are made](iOS/Tools/brand.py)
- **Three.js r180.** The browser course and range use the Three.js renderer. The native iPhone game bundles these browser views for offline play. The MIT notice is included in the generated HTML. [Three.js r180 license](https://github.com/mrdoob/three.js/blob/r180/LICENSE) · [Course dependencies](course/package.json)

## Rights and third-party materials

The original SwingScope code and artifacts are available for inspection. No redistribution license has been granted. Third-party data and packages retain their own terms. See the [course data and software notices](docs/PEBBLE.md) for OpenStreetMap, USGS and Three.js, and the [Unity project notes](Unity/README.md) for the player builds.
