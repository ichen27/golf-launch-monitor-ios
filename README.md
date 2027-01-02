# Dimple

Dimple is an experimental iPhone launch monitor and golf simulator. A single fixed camera watches the ball leave the mat. Dimple estimates launch speed and direction from those first frames, then simulates the flight, bounce and roll. You can play a round into a net, review the video alongside each shot, or build a shot without swinging a club.

**[See the iPhone app](examples/ios/README.md)** · [Build with Xcode and Unity](iOS/README.md#unity-graphics-in-swingscope) · [Omniverse training videos](#training-a-shot-detector-with-nvidia-omniverse) · [Try Physics Lab](iOS/Fixtures/PhysicsLab.html) · [Recent development](docs/DEVELOPMENT.md) · [Research and downloads](docs/RESULTS.md)

[What Play runs](docs/LEAD-MAIN.md#what-play-runs) explains how Lead 1× detection, the 3D ball solver, estimated spin and swing replays fit together. The [field build](iOS/README.md#enable-inference) requires private model exports. A [continuous recording test](docs/LEAD-MOVIE.md) measures missed swings and extra triggers before scoring against independent references.

[Set up Lead in a smaller space](docs/LEAD-MOUNTS.md). The 1× field build checks tilt, roll, ball size and visible flight together. The guide shows where to place the ball and when to move the stand.

The [physics-informed impact study](docs/IMPACT-EVIDENCE.md) describes how to compare collision models on shared raw observations, preserve partial measurements and check strikes against a measured clubface. [Train and compare hybrid models](docs/HYBRID-TRAINING.md) for impact, flight and rollout, then score a fresh session before refitting. The [equipment study](docs/EQUIPMENT-IMPACT.md) tests how head inertia, ball dimensions and contact response affect launch.

[Import TrackMan, fit the impact and flight models, and reproduce the comparisons in Rust](docs/RUST-IMPACT.md). Keep the fitted scene model separate from the evaluation split.

**[Lead horizontal uses the physical 1× Main camera](docs/LEAD-MAIN.md)** at 1080p and 240 fps. Launch measurements use original image detail. Set one white ball flat on the mat inside the box. Play starts automatically after a stable lock. Straight defaults to camera right. Use the gear to align with a real target. The [printed grid](docs/MAIN-GRID.md) is an optional engineering check. The 0.5× experiments remain available for comparison. See the [RTX replay study](docs/LEAD-RTX-REPLAY.md) for setup coverage and how to repeat the test.

[Generate Lead horizontal scenes in Rust](docs/LEAD-DELIVERIES.md) from a recorded delivery and strike. Inspect the synthetic camera labels and keep the fitted models and shot records private.

[Follow the clubhead through impact](docs/LEAD-IMPACT-REPLAY.md) with a slow-motion 1× replay. See the 32-swing coverage comparison, visual errors and limits of the two-dimensional tracks.

[Train and evaluate the four Main camera models](docs/LEAD-MAIN.md#offline-reproduction) in Rust. This offline comparison keeps the recorded reference labels separate from predictions. [See which flight features can be tracked](docs/LEAD-OBSERVATIONS.md) and how the estimates compare with TrackMan. [Review strike locations and off-face contacts](docs/LEAD-STRIKES.md) with a wide map and editable notes. The [single-camera pose experiment](docs/LEAD-POSE.md) measures 3D club tracking and strike error with perfect and perturbed synthetic landmarks.

[Review the historical 0.5× calibration](docs/LEAD-CALIBRATION.md) from the resting ball, mat edges and motion blur. Compare the optical result with a separate TrackMan-assisted test.

![Simulated shot in flight over the course in the iPhone simulator](examples/ios/unity/course-flight.jpg)

The [Dimple app](iOS/README.md#brand) comes from the SwingScope research project. The Xcode project, scheme and bundle identifier still use SwingScope for compatibility. Gameplay requires a matching Unity export. Camera analysis needs [local model files](vision/models/README.md). An unconfigured checkout supports collection and replay. Live capture reliability and accuracy across phones, golfers and locations remain open questions.

## Compare golf equipment

[Run an equipment replay](docs/EQUIPMENT-REPLAY.md) to assign individual heads, shafts and balls to known TrackMan rows. Compare club-only motion with reference paths in OpenUSD and inspect the simulated compression, recoil and energy on the same timeline. These reviews use the pinned Arc Lab material solver.

## Training a shot detector with NVIDIA Omniverse

**[Current model environment](docs/ENVIRONMENTS.md)** · Only verified `coupled-7i-1` footage and its approved motion variants can supply synthetic camera examples. See the [four-venue reference](docs/OMNI-FULL-SCENE.md), [Main detector](docs/NATIVE-DETECTOR.md) and [Main delivery and replay protocol](docs/LEAD-MAIN.md).

### Deprecated impact-only training experiment

**Did the golfer hit the ball, or did the club just hide it?** Watch the yellow ball in the middle panel. On the first pass it reappears on the tee. On the second it leaves the frame. The three synchronized views show the same two attempts from **Behind**, **Trail** and **Lead**, left to right.

[![Two slow-motion pitching-wedge passes from three synchronized Omniverse training cameras](examples/omniverse/training/address.gif)](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/training/address.mp4)

[Watch both attempts · 14 s](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/training/address.mp4) · [Watch with extra obstruction · 14 s](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/training/cover.mp4) · [Full gallery and results](examples/omniverse/README.md)

For this offline experiment, Omniverse RTX rendered **126,360 views of the impact zone** in Isaac Sim. Each of 1,560 attempts has 27 poses across three cameras. The study covers 39 club labels, ground shots, teed shots, practice passes and misses. Keeping all views of a swing together prevented the model from seeing another angle of a test swing during training.

A 48-tree classifier learned to recognize departure from changes in color, contrast and motion over 17 camera ticks. On the original held-out simulation, it detected **463 of 468 strike views** with no false alarms across 234 control views. Those are three views of 156 strikes and 78 controls. On previously recorded iPhone footage it detected only **4 of 62 strikes**. The [camera breakdown](examples/omniverse/README.md#what-transferred-to-phone-video) explains why this model remains offline. These numbers measure the experimental trigger, separate from the app’s launch estimates.

**[Live 3D tracking](docs/LIVE-3D.md)** is the default for regulation play in Behind, Trail and Lead. The phone measures a stationary ball on the mat at 240 fps, then uses the target line and timed [ball observations](docs/NATIVE-DETECTOR.md) to estimate launch. Missing evidence produces a no-read. The [historical field replay](docs/SIDE-CALIBRATION.md) shows why a clean track alone cannot establish accuracy. The earlier [camera launch regressors](docs/RTX-LIVE.md) are deprecated for live regulation play.

The [full-shot scene review](docs/OMNI-FULL-SCENE.md) follows one seven-iron swing from Behind, Trail and Lead in four venues. It includes indoor rebounds, outdoor landings and a local check for mismatched scene versions. The replay is for visual review only.

### From a full swing to a camera frame

**Deprecated for model input.** The following gallery documents earlier rendering work.

[![A rendered seven-iron swing on the fairway with the impact interval slowed down](examples/omniverse/rtx/swing.gif)](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx/swing.mp4)

[Full swing in 1080p](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx/swing.mp4) · [Four-part RTX review · 18 s](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx/review.mp4)

The full-body renders below test lighting, club geometry and contact. The detector above trained on much smaller **192 × 192** crops. The distinction matters when a distant golfer looks convincing but the ball occupies only a few pixels.

![Four RTX scenes showing a driver on a dusk range and in a simulator, a sand wedge in a bunker and an iron on the fairway](examples/omniverse/rtx/gallery.jpg)

| Did the ball move? | What did the shutter capture? |
| --- | --- |
| [![Seven-iron strike and practice swing on a recessed hitting strip](examples/omniverse/rtx/contact.jpg)](examples/omniverse/rtx/contact.jpg) | [![Sharp render and simulated phone exposure at the same point in the swing](examples/omniverse/rtx/exposure.jpg)](examples/omniverse/rtx/exposure.jpg) |
| The club brushes the surface in both trials. Only the left ball leaves the tee. | Eight sharp samples make one exposure. The moving ball becomes a streak. |

[See Dimple and RTX side by side with visibility masks](examples/omniverse/README.md#where-is-the-ball-during-impact) · [Download the 240 fps clips](examples/omniverse/README.md#how-the-shutter-changes-the-image) · [Study code and asset credits](examples/omniverse/README.md#sources-and-reproduction)

## Play and review a shot

- **Set up the camera.** Follow [Live 3D](docs/LIVE-3D.md) for Behind, Trail and Lead. Select the phone position, mark the target line and verify the ball lock. [Ultra Wide Lead](docs/LEAD-TEMPORAL.md) needs its own model. Record only remains available without weights.
- **Watch the flight.** Practice on the five greens at Cypress Cove, aim for first landing in **Closest to the Pin**, or play all 18 holes at Pebble Beach with automatic putting. In the landscape game, set a [shot delay](examples/ios/unity/shot-delay.jpg) to give yourself time to watch the flight. The tracer and overhead map show the same shot. [Range video](examples/ios/swing-range.mp4) · [Course video](examples/ios/swing-first.mp4). Both earlier demos use synthetic footage and shorten loading time.
- **Review a session.** Open [Sessions](docs/GAME-SESSIONS.md) to resume a round or replay a shot. Inspect the [tracked ball](examples/ios/track.png), [launch estimate](examples/ios/estimate.png) and [dispersion by club](examples/range/club-dots.png). **Clips** keeps full-swing video for review even when a saved swing has no usable launch. Manual takes and Capture only stay unscored.
- **Build a shot.** In [Shot Lab](docs/RANGE.md#shot-lab), move impact toward the heel or toe and change clubhead speed, path, face angle, dynamic loft or attack angle. Watch the result in 3D without adding a shot to your history.

## Replay a Dimple shot in Arc Lab

[Arc Lab](https://github.com/ichen27/arc-lab) is the companion browser app. Try this example without a phone or a server.

1. Download the [standalone Arc Lab HTML](https://github.com/ichen27/arc-lab/blob/main/examples/arc-lab.html) and the [synthetic range replay](examples/arc-lab/range-replay.json) using **Download raw file** on GitHub.
2. Open the HTML locally, choose **Tests → Import JSON** and select `range-replay.json`.
3. Compare **Side** and **Top**. The ball carries **100.4 yd** and stops at **103.7 yd**. The difference is ground travel on this straight shot.

[Reproduce the export](docs/ARC-LAB.md#try-a-synthetic-saved-shot) from the [original preset](examples/arc-lab/range-shot.json), or choose **Shot Lab → Physics Lab → Export test** to try your own. The optional [Unity web player](docs/ARC-LAB.md#unity-replay) replays shots on a level range. Explore the [practice maps](docs/ARC-LAB.md#explore-range-and-closest-to-the-pin) and [Pebble Beach](docs/ARC-LAB.md#explore-pebble-beach) separately, with [tee-to-flag distance and elevation](docs/ARC-LAB.md#read-the-selected-flag).

## What the camera can tell you

Learned detectors locate the ball. A tracker connects observations across frames and a [geometric solver](iOS/Core/Launch.swift) estimates initial speed, elevation and heading. Dimple reports optical spin when it can track rotation. Otherwise it labels spin as estimated or unavailable. Carry and rollout come from the simulator. A plausible trajectory alone cannot verify any of the inputs.

The earlier [foam scoring](docs/FOAM-PHYSICS.md) experiment depends on a deprecated club model. Current builds keep those shots unscored. It requires a supported club, a reliable pre-impact club estimate and two launch angles. Uncertain shots stay unscored. The [earlier translation models](docs/FOAM.md) are retired. [Historical example](examples/ios/foam-flight.png).

**Deprecated benchmark.** The [synthetic launch benchmark](docs/LAUNCH-BENCHMARK.md) uses 400 development clips and 2,000 held-out clips. In the [standard detector comparison](docs/IOS-STUDY.md#synthetic-launch-check), a strike passed only if speed was within 3 mph and both angles within 1.5°. Missed readings count against the strike totals.

| Held-out panel | Standard detector result |
| --- | --- |
| Regulation | 1,042 of 1,200 passed. Six clips returned no reading. |
| Difficult regulation shots | 131 of 300 passed |
| Foam | 288 of 300 passed for initial launch |
| Club passed a stationary ball | 0 false launches in 200 clips |

These clips start around impact and omit live triggering and driver recovery. [Field validation](docs/PHONE-ACCURACY.md) also needs a log of missed swings and independent references. [Paired TrackMan replays](docs/ARC-LAB.md#reproduce-a-paired-spin-comparison) isolate the effects of spin and flight calibration. Substituting reference inputs cannot establish phone-only accuracy.

## Recent development

The [December development guide](docs/DEVELOPMENT.md) separates the features above from work under review. Follow the [three camera positions](docs/DEVELOPMENT.md#capture-and-play), [seven-iron impact and spin studies](docs/DEVELOPMENT.md#impact-and-camera-research) and [course rendering comparisons](docs/DEVELOPMENT.md#course-and-swing-rendering). The linked studies include replay results, failure cases and side-by-side video.

## Explore the project

| Area | Examples and guides |
| --- | --- |
| Flight and impact | [Physics Lab](docs/ENGINE.md), [swing and contact mechanics](docs/MECHANICS.md), [collision models](docs/PHYSICS-BUILD-PLAN.md), [shaft flex](docs/GRIP-STUDY.md), [rendered camera clips](docs/ENGINE-VIDEO.md) |
| Calibration | [Screen alignment and sensor timing](docs/SCREEN-CHECK.md), [delivery and spin](docs/DELIVERY-CALIBRATION.md), [flight profiles](docs/FLIGHT-CALIBRATION.md), [field study](docs/FIELD-STUDY.md) |
| Spin and club motion | [Frame-by-frame impact report](examples/motion/index.html), [simulation and training](docs/MOTION.md), [strike location](docs/SPIN-EVIDENCE.md), [balanced pilot](docs/SPIN-PILOT.md), [unmarked balls](docs/IMPACT-VIEWS.md) |
| Camera placement | [36 placements](docs/PLACEMENT.md), [interactive report](examples/placement.html), [four-view video](examples/placement.mp4), [tracking replay](examples/tracking.mp4), [alignment example](examples/ios/setup.png) |
| Deprecated training | [BallNet weights and data](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/ballnet-shots-v0.1.0), [asset index](docs/BALLNET.md), [vision pipeline](docs/VISION.md), [coverage](docs/TRAINING-COVERAGE.md), [shot library](docs/SHOTS.md), [foam colors and lighting](docs/COLOR.md) |
| Deprecated model comparisons | [Model design](docs/MODELS.md), [two-stage estimator](docs/TRAJECTORY.md), [scaling study](docs/SCALING.md), [22 temporal checkpoints](docs/TEMPORAL.md), [weights and predictions](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/temporal-launch-v1) |
| Courses | [Unity project](Unity/README.md), [downloads](Unity/README.md#downloads), [inspect a green](Unity/README.md#inspect-a-green), [Tour Range for Mac](docs/TOUR-RANGE.md), [reusable golf assets](examples/kit/README.md) |
| Browser demos | [Driving range](examples/range/range.html) and [controls](docs/RANGE.md), [tracer](examples/range/live-tracer.png), [Pebble Beach](examples/pebble/index.html) and [course data](docs/PEBBLE.md), [offline flight chart](examples/flight.html) |

Download HTML examples and open them locally. The standalone Pebble Beach demo opens on the seventh hole and accepts presets, manual inputs or a local CSV. The iPhone round begins on the first tee.

[All experiments and results](docs/RESULTS.md) · [Research and third-party sources](#research-and-third-party-sources) · [Rights and third-party materials](#rights-and-third-party-materials)

## Run a shot

Build the offline calculator with stable Rust and Cargo. From the repository root on macOS or Linux, run

```sh
cargo build --release --locked --manifest-path rust/lead/Cargo.toml --bin lead
export PATH="${CARGO_TARGET_DIR:-$PWD/rust/lead/target}/release:$PATH"
mkdir -p private
lead flight 125 15 0 3200 8 --trace private/trajectory.csv
```

Inputs in order are ball speed in mph, elevation in degrees, heading in degrees, spin in rpm and axis tilt in degrees. Positive heading and tilt point right. The trace contains seconds and forward, right and up positions in meters at 240 Hz plus first landing. The command prints horizontal carry, lateral displacement, peak height, hang time and landing angle. Use a fresh trace path each time. [Sample output](examples/shot.json) uses those inputs with the default coefficients.

## Fit and compare

For the optional research workflow supply a compatible, locally authorized export. No sign-in, network service or GPU is needed after dependency installation.

```sh
mkdir -p private
lead evaluate private/shots.csv private/model.json
lead flight 125 15 0 3200 8 --model private/model.json
lead preview private/model.json private/flight.html
```

The [flight experiment](docs/RESEARCH.md) evaluates five aerodynamic coefficients on normalized virtual-range shots. Each output needs a fresh path. For club delivery through rollout, use the [hybrid study](docs/HYBRID-TRAINING.md) and [architecture comparison](docs/ARCHITECTURE-STUDY.md). Those studies require a private directory outside Git and share the [Rust evidence workflow](docs/RUST-IMPACT.md). No personal records or fitted parameters are bundled here. The [planning document](docs/PLAN.md) covers longer-term aims.

## Validation and changes

Run `cargo test --locked --manifest-path rust/lead/Cargo.toml` for the physics and replay suite. The full `bash ci/run.sh` checks the camera controller, iOS tools and [Rust vision models](rust/vision/README.md) with LibTorch 2.10.0. Use Node.js 22 or newer for the course and browser checks. The script runs Rust formatting, native tests and JavaScript regression checks. The [Rust migration guide](docs/RUST-STUDIES.md) maps the former commands to their replacements and links to the frozen baselines. Use a focused branch and pull request. Include test results and a synthetic reproducer when reporting a problem. Never attach private shot files to an issue.

The [camera CI guide](docs/CAMERA-CI.md) explains how to read the iPhone simulator checks, when a hosted Mac is used, and how the maintainer can queue local validation.

## Research and third-party sources

### Ball flight, impact and calibration

- **Lyu, Kensrud, Smith and Tosaya (2018).** The measured variation in drag and lift motivated SwingScope's original aerodynamic approximations in [the original flight solver](rust/lead/src/launch.rs). A separate benchmark reconstructed the paper's KK ball drag and lift fits from Figures 3b and 4b and reproduced 266.7 m of carry for the roughly 268 m case in Figure 5. The reconstructed curves are used in that benchmark. The app uses its own bounded five-term profile or built-in defaults. [Aerodynamics of Golf Balls in Still Air](https://doi.org/10.3390/proceedings2060238) · [Benchmark code](rust/lead/src/spin_evidence/simulation/physics.rs) · [Flight and impact study](docs/FIELD-STUDY.md#flight-and-impact)
- **McNally, Lambeth and Brekke (CVPR Workshops 2023).** Their fit to outdoor launch and flight data provided a precedent for calibrating aerodynamics after launch. SwingScope's historical study fits five scalar parameters against normalized virtual-range outputs. The paper fits a neural network that predicts aerodynamic coefficients during flight. [Combining Physics and Deep Learning Models to Simulate the Flight of a Golf Ball](https://openaccess.thecvf.com/content/CVPR2023W/CVSports/papers/McNally_Combining_Physics_and_Deep_Learning_Models_To_Simulate_the_Flight_CVPRW_2023_paper.pdf) · [SwingScope fitting method](docs/RESEARCH.md#flight-model)
- **Cross and Dewhurst (2018).** Their ball-dependent impact and spin findings informed the review of foam-to-regulation transfer, where the projection is sensitive to ball properties. SwingScope trained its transfer models on simulated impact pairs with assumed rebound parameters. [Launch Speed, Angle and Spin in Golf](https://digitalcommons.uri.edu/mcise_facpubs/166/) · [Foam transfer method](docs/FOAM.md#how-the-conversion-learns)
- **Historical Trackman shot export.** A private export of 1,569 shots supplied 274 complete normalized virtual-range rows for aerodynamic fitting and held-out-by-date evaluation. Club and player labels were excluded. With exported spin as input, mean absolute carry error against normalized Trackman carry fell from 6.88 to 1.65 yd. Earlier-date launch readings also seeded the separate synthetic rear-camera experiment. The raw export stays private. Trackman normalization reports modeled distances under standardized conditions, so these results measure model agreement. [Trackman normalization](https://www.trackman.com/blog/normalization-feature-explained) · [Fit and camera methods](docs/RESEARCH.md)

### Camera tracking and synthetic training

The deprecated BallNet detector was trained on project-rendered images. SwingScope uses calibrated geometry to estimate launch from timed ball positions and apparent diameters. Independent paired iPhone accuracy remains unknown. [Detector and training data](docs/BALLNET.md) · [Launch model](docs/MODELS.md) · [Field validation protocol](docs/FIELD-STUDY.md)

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
- **Pebble Beach Golf Links scorecard.** Dimple fits its mapped tee positions to the 2024 blue yardages (6,802 yd, par 72). Arc Lab displays the 2026 blue card (6,801 yd, par 72), which lists hole 15 one yard shorter. [Official scorecard](https://www.pebblebeach.com/content/uploads/PebbleBeach-Scorecard.pdf) · [Course preparation code](rust/course/src/bin/prepare.rs) · [Yardages and pars](course/physics.js)
- **Trackman Performance Studio fixed auto-putting.** The Pebble Beach game uses Trackman's 10 ft and 65 ft cutoffs for assigning one, two or three putts. SwingScope also counts a ball resting within 54 mm of the cup center as holed. [Trackman Auto Putting in TPS](https://support.trackmangolf.com/hc/en-us/articles/36934481228059-Virtual-Golf-Auto-Putting-In-TPS) · [Scoring code](course/physics.js)
- **Unity Tour Range visual references.** Trackman Virtual Golf 3 was reviewed for cast tree shadows and layered hills. Foresight FSX Play was reviewed for cliffs, bunker edges, mowing patterns and shoreline foam. Full Swing GOLF was reviewed for overlapping terrain, visible sand and a varied tree line. These references guided the visual review of the separate Unity player. [Trackman Virtual Golf 3](https://www.trackman.com/blog/virtual-golf-3-and-tps-10) · [Foresight FSX Play](https://www.foresightsports.com/pages/fsx-play) · [Full Swing GOLF](https://www.fullswinggolf.com/full-swing-golf-software/) · [Tour Range scene notes](docs/TOUR-RANGE.md)
- **Poly Haven assets for Unity.** The Kloofendal panorama supplies the sky, Knotted Pine Bark supplies tree bark, Seaside Rock supplies cliff textures, Grass Ground supplies fescue textures and Sand 01 supplies sand textures. The asset inventory lists artists and bundled files under CC0. [Kloofendal 48d Partly Cloudy Pure Sky](https://polyhaven.com/a/kloofendal_48d_partly_cloudy_puresky) · [Knotted Pine Bark](https://polyhaven.com/a/knotted_pine_bark) · [Seaside Rock](https://polyhaven.com/a/seaside_rock) · [Grass Ground](https://polyhaven.com/a/grass_ground) · [Sand 01](https://polyhaven.com/a/sand_01) · [Asset inventory and credits](docs/TOUR-RANGE.md#third-party-assets)
- **Fraunces and Bricolage Grotesque.** The app and its bundled course pages set headlines and large numbers in Fraunces, © 2018 The Fraunces Project Authors, under the SIL Open Font License 1.1. The bundled files are a subset fixed at the soft, upright 400 weight under the name Fraunces Soft, with equal-width digits added. The Dimple wordmark is drawn from Bricolage Grotesque ExtraBold outlines, © 2022 The Bricolage Grotesque Project Authors, also under the Open Font License. [Fraunces](https://github.com/undercasetype/Fraunces) · [Bricolage Grotesque](https://github.com/ateliertriay/bricolage) · [Bundled license](iOS/App/Fonts/OFL.txt) · [How the files are made](rust/ios-tools/src/brand.rs)
- **Three.js r180.** The browser course and range use the Three.js renderer. The current iPhone game uses the embedded Unity player. The MIT notice is included in the generated HTML. [Three.js r180 license](https://github.com/mrdoob/three.js/blob/r180/LICENSE) · [Course dependencies](course/package.json)

## Rights and third-party materials

The original SwingScope code and artifacts are available for inspection. No redistribution license has been granted. Third-party data and packages retain their own terms. See the [course data and software notices](docs/PEBBLE.md) for OpenStreetMap, USGS and Three.js, and the [Unity project notes](Unity/README.md) for the player builds.
