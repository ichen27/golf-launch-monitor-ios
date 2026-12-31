# Foam impact and flight study

The camera sees the first few metres of a practice shot. **Foam carry** ends where that ball first reaches level ground. **Regulation carry** estimates where a different ball would land under the same club delivery. A short foam flight alone cannot determine that second distance.

## Club-based scoring

Version 5 estimates a regulation launch from the foam ball’s elevation and direction, the selected club’s effective head mass, and pre-impact club speed, path and attack. The original foam speed and spin stay in the recording. Neither is an input to [the impact solver](../iOS/Core/FoamFlight.swift). The camera fit still uses the configured foam dimensions and short-flight assumptions to reconstruct the launch.

The solver adjusts face orientation until the two simulated foam angles agree with the observed angles within 0.001° in at most 14 iterations. This numerical tolerance says nothing about measurement accuracy. The inverse calculation uses the study’s fixed 7 g, 42.6 mm EVA response for every profile. Using the recovered face and dynamic loft, [Physics Lab contact](../course/engine/mechanics.js) computes all five regulation launch values at the center of the face. The resulting elevation and direction can differ from the measured foam angles. Review keeps both sets of angles. Different foam products, glancing blows and off-center contact can produce substantial errors.

[Club estimation](../iOS/App/Experimental/ClubLab.swift) requires a 240 fps clip and the optional delivery model. The app checks the club label, 5–12 pre-impact positions, existing model bounds, estimated speed error at most 8 mph, numerical convergence and valid launch ranges. Missing or uncertain results preserve the recording without changing the lie or adding a stroke. Saved foam versions 1–3 retain their recorded results for historical review only. Version 4 denotes a separate regulation flight study. The [short game update](../vision/models/README.md#short-game-and-tee-height-study) retrained the club estimator. The estimated error must also stay within one quarter of predicted speed. Below 18 mph the app requires at least eight positions and at most 3 mph estimated error. These are screening rules and do not guarantee accurate carry.

The shared engine supports driver, 3 and 5 woods, 4–9 irons and PW, GW, SW and LW. Wedge labels with loft use their wedge family and the inferred dynamic loft. Shots outside the supported delivery range (including club speed below 5 mph) or with a club outside these profiles stay unscored. The inverse fit still assumes a fixed foam response. Validate each ball product and club with paired shots before interpreting this simulation as accurate carry.

For a reproducible check, run `GameTests.testFoamImpactUsesAnglesAndDeliveryOnly` and `GameTests.testFoamScoringRequiresReliableDelivery`. These test one paired simulator fixture, the score boundary and independence from measured foam speed and spin. Paired real strikes with reference readings are still needed.

## Portrait gameplay

Open a game and choose **Foam** with the portrait bundle and `SWINGSCOPE_EXPERIMENTS=YES` plus `CLUB_MODEL_DIR` pointing to the folder containing `Delivery.bin`. See [automatic sessions](WHOLE-SWING-IOS.md#automatic-portrait-sessions). Regulation remains the default for new rounds.

The portrait detector and path selector locate the ball. The app maps upright crop coordinates back to the native sensor, corrects times for the row sweep, and fits the short foam flight under three spin assumptions. At least five ball positions and a stable fit near the trigger are required. The separate club tracker uses the original pre-impact video and the calibrated viewing direction. The regulation portrait regressors and their launch-based fallback never supply foam delivery. The [local bridge](../course/engine/native.js) runs Physics Lab contact, then projects still-air carry with the packaged regulation flight profile. Gameplay receives this simulated launch and the same profile, adding the selected environment and ground conditions.

Each clip stores its own ball profile. In `trail-arm-foam-v1.json` the first three values are fitted foam speed, elevation and direction. The nested foam analysis keeps the delivery, any no-score reason and the simulated projection. A game shot freezes this analysis separately, so manual corrections cannot change a score. Regulation v2 and v3 sidecars remain separate.

Run `PortraitAnalysisTests.testFoamBurstUsesPortraitPixelsAndSensorTime` and `PortraitAnalysisTests.testPortraitFoamAutoSavesOnlyClubImpactAndKeepsOriginalScore` for synthetic geometry and scoring checks. These do not establish live capture coverage, delivery accuracy or the rebound of a particular foam product. Test a separate upright session with a known ball and selected clubs, counting every attempted swing, false trigger and no-read.

## Simulation inputs

The training and evaluation generator uses `bag-v3`. Club review also retains an independent short-flight refit for inspection.

## Try a foam flight

A 90 mph launch at 23° elevation, 5° right, 4,500 rpm and 15° tilt gives about 33.66 yd of still-air foam carry under the midpoint surface assumptions.

The [native flight examples](../rust/lead/src/launch/tests.rs) demonstrate the foam air model and the Swift comparison. Run the camera and landing regressions from the repository root.

```sh
cargo run --release --locked --manifest-path rust/lead/Cargo.toml -- flight 90 23 5 4500 15 --foam-grams 7 --diameter-mm 42.6 --hz 960 --trace foam.csv
cargo test --release --locked --manifest-path rust/lead/Cargo.toml --lib -- --include-ignored foam_response_and_swift_reference simulation::coverage:: simulation::curriculum::
```

Compare the [training examples](../examples/coverage/bag-v3/foam-train.csv) and [evaluation examples](../examples/coverage/bag-v3/foam-eval.csv). Each contains the first 435 matched deliveries of its split. The two still-air carry columns use the same tee height, no net and the illustrative regulation coefficients. These are labels for inspection. The retired transfer model took noisy launch features. It never received landing distance, simulated material response or the hidden wind.

## How the simulator works

- **Impact.** The [paired generator](../rust/lead/src/spin_evidence/simulation/curriculum/generate.rs) resolves the same delivery against two balls. For normal closing speed v and reduced mass μ, compression x absorbs loading work ½μv² = ½kx²(1 + 8(x/D)²). Here D is ball diameter and k is effective stiffness in N/m. The fraction of energy returned is recovery × exp(−damping × x/D). Its square root sets normal restitution for the impulse calculation. The remaining normal energy is recorded in joules. Friction and grip limit spin. This is a lumped contact model. There is no time-resolved deformation or separate cell structure.
- **Uncertainty.** Nominal stiffness is 12, 22, 28 or 45 kN/m across the four scenarios with a 0.65–1.45 multiplier. Damping varies from 0.5 to 2.1. The recovery prior uses the earlier material response plus scatter and a 0.075 allowance before strain losses. These assumptions need compression and impact measurements. A polymer label or a [published foam design](https://patents.google.com/patent/US20040166961A1/en) cannot establish a particular ball's response.
- **Air forces.** [Flight integration](../rust/lead/src/launch.rs) uses relative air velocity, mass, diameter, speed-dependent drag, spin-dependent lift and lateral force, and exponential spin decay. A dimensionless surface parameter varies the drag transition and lift slope. Decay ranges from 0.10 to 0.45 per second. Outdoor foam scenarios sample horizontal wind components within ±4 m/s. Indoor air is still. The [sphere drag](https://www1.grc.nasa.gov/beginners-guide-to-aeronautics/drag-of-a-sphere/) and [spinning ball lift](https://www1.grc.nasa.gov/beginners-guide-to-aeronautics/ideal-lift-of-a-spinning-ball/) principles motivate the force model. The coefficient curves are unmeasured engineering assumptions.
- **Camera.** The renderer and full flight share the same midpoint equations. The renderer samples at 960 Hz for up to 112.5 ms and stops footage at the net or wall. The separate flight calculation runs until first landing and excludes bounce and roll. Published benchmark clips retain their original constant drag and zero foam lift.

## Reconstructing a launch

The [Swift fit](../iOS/Core/Launch.swift) projects the evolving trajectory into the calibrated view at the actual observation times. It fits initial velocity and contact time against positions and apparent diameters. It assumes still air, surface 0.5 and decay 0.24 per second. A parity test checks the 100 ms position against the Rust integrator and the archived reference.

With valid optical spin the refit uses measured rpm and tilt. Otherwise it tries 0, 4,000 and 8,000 rpm backspin. It withholds the alternate reading if any fit fails or the spread exceeds 6 mph or 3° on either angle. These bounds are twice the benchmark tolerance. The middle scenario is an assumption. The three scenarios do not establish confidence intervals or cover all spin axes.

[Club replay](../iOS/App/Experimental/ClubLab.swift) retains the independent pre-impact delivery estimate. The foam speed refit requires an estimated club speed error of at most 8 mph and timing agreement within one frame. It never writes back to the shot. The [deprecated Fusion model](../vision/models/README.md#deprecated-foam-translation) no longer runs during replay.

## Development system comparison

Both systems use the same frozen [launch-v1](LAUNCH-BENCHMARK.md) development clips, bag-v2 DenseBall epoch 15 and PrecisionNet weights, camera settings, rolling readout times and Swift tracker. The comparison changes only the optional launch refit. It falls back to the original reading if the spin check or one-frame timing check fails. It excludes the downstream club model and carry conversion. The test key was unused.

| Panel | Original | With refit | No reads on each |
| --- | ---: | ---: | ---: |
| Core regulation | 200/240 | 200/240 | 8 |
| Stress regulation | 27/60 | 27/60 | 24 |
| Foam | 58/60 | 52/60 | 1 |
| Whiffs | 0/40 false | 0/40 false | — |

The refit changed 36 foam launches, gaining one pass and losing seven. The paired change was −10 percentage points with a 95% interval of −18.3 to −1.7. Other panels had zero gains and losses. This is a regression on the frozen simulator. The original fit shares that simulator's constant drag assumption. Keep the primary path unchanged.

The Mac mini CPU run used three inference threads. Median and 95th percentile decode, inference and fitting times were about 757 and 1,446 ms for both variants. Timings exclude archive access, the separate tracker pass, clip transfer and app overhead. Device latency, peak memory and sustained thermal behavior were not measured. The prediction files include weight hashes. Re-score both systems with the published answers.

```sh
D=examples/coverage/bag-v3
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- benchmark-score dev examples/benchmark/dev-answers.json "$D/dev-refit.json" --baseline "$D/dev-baseline.json"
```

A separate diagnostic projected the first field-test block's 435 foam strikes at 90 cm with viewing angles within ±15°, exact ball dimensions, 0.25 px centre noise and 0.30 px diameter noise. It bypassed image detection and used up to 24 flight frames. Original and alternate systems passed 219 and 258 strikes respectively with 36 no-reads each. This block informed the spin guard. Treat it as exploratory and reserve fresh data for confirmation. The simulator and refit share equations, so agreement cannot establish real accuracy.

## Physical validation before retraining

1. Measure several individual balls for mass and diameter. Record the exact product and separate construction variants.
2. Use a calibrated side view to independently time the first 0.5 m and a later interval before the net. Record spin when possible. This separates contact speed from subsequent deceleration.
3. Compare repeated foam and regulation strikes in matched bins of independently measured head speed, attack, dynamic loft and strike location. Record regulation launch and carry independently. A player's usual distance is insufficient as a shot label.
4. Estimate response and aerodynamic parameters on development sessions. Freeze settings before scoring new days and ball batches, including missed readings. Follow the [field protocol](FIELD-STUDY.md) and rerun the four launch panels before changing scoring or promoting weights.
