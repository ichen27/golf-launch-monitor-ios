# Horizontal capture in Dimple

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The setup diagram has three positions. Trail has two different mounts. **Standard Trail** uses a landscape movie. **Close Trail** and **Lead** use short 960 × 540 impact recordings. A new game remembers the position. Select the closer mount explicitly for its own club and placement instructions. Resuming a round restores the specific capture pipeline and its saved game options.

Range, Course and Closest to the Pin accept regulation shots from each of these cameras. Shot Lab records attempts without starting a game. In the two impact cameras, foam is for detection and replay only. Behind and standard Trail keep their existing foam workflows.

## What a reading means

| Position | Camera evidence | What Dimple can estimate | Main limits |
| --- | --- | --- | --- |
| Standard Trail | Ball trajectory, pre-impact club track and a short sequence on both sides of impact | Ball launch, clubhead speed, path, attack, face angle, dynamic loft, heel/toe and height offsets | The delivery model needs 240 fps and a supported calibration. Contact needs a clear, compact moving head. Blur, an edge-on view or weak agreement between frames can leave one or both offsets unknown. |
| [Lead](STRIKE.md) | Ball trajectory, moving leading edge, optional ball markings and image refinements | Ball launch, clubhead speed, path, projected face angle and distance from the visible edge center. The physical solver skips this uncalibrated edge. | The center of a visible edge can differ from the sweet spot. A single view can leave attack, dynamic loft and vertical contact ambiguous. |
| [Close Trail](TRAIL-IMPACT.md) | Ball trajectory and motion from the high Trail mount | Ball launch, speed, path, face, dynamic loft, contact on both axes and sometimes attack | The calibrated fit supports a right-handed Driver or 7 iron setup. The selected club, alignment and quality of the track matter. |

Launch includes ball speed, elevation and start direction. The impact view derives smash factor from ball speed divided by clubhead speed and face-to-path from face angle minus path. Spin loft is the angle between the clubhead velocity and face normal. Dimple reports a derived metric only when its inputs are available.

The [delivery fit](../iOS/Core/HorizontalDelivery.swift) uses the dry, stationary-ball impact equations from the game. It tests plausible missing values and discards solutions inconsistent with launch. If the remaining values are too spread out, the field stays empty. The solver keeps the original supported club observations even when an equipment profile or a consistent solution is missing. It records which fields it inferred and whether observed ball rotation helped. These checks cannot establish the error of a real phone measurement.

## How spin reaches flight

* **Standard Trail** keeps an accepted optical measurement. For a launch-based estimate with reliable club speed, path, attack and both contact offsets, the solver compares two spin vectors at the same launch and club motion. It adds the modeled difference between the observed strike and a hypothetical centered strike to the original vector. This preserves the camera calibration. It saves the proposed value in diagnosticSpin. Gameplay and flight retain the original estimate. A missing estimate, a previous adjustment or an optical-only request blocks the correction.
* **Lead** uses the supported neural delivery or approach model and the most detailed applicable regression. The regression can use speed, path, projected face and edge offset. Launch alone is a fallback. A reliable optical result wins for flight. The independent calculation stays available for comparison, without feeding observed rotation into that prediction.
* **Close Trail** uses the selected club's calibration. Its separate output models can use ball launch or include tracked club motion according to the exported calibration. Missing support leaves that reading unavailable. The [synthetic comparisons](HORIZONTAL-CHECKS.md) explain why the general collision model does not replace the camera-specific spin models.

The accepted launch, spin rate and axis feed the existing flight engine. A stored still-air projection can differ from the game result because the latter uses the round's aim, wind, terrain and rules. A missed read or a partial launch stays available in history. It cannot advance the turn. The saved camera, club, session and exact launch must agree with the game event. Saving the same capture twice reuses its identifier. A renderer timeout offers recovery without manufacturing a landing.

## Review and export

Use the shot's **Impact** and **Data** views to inspect the saved estimates. **Sessions → Saved impacts** opens the two burst archives. Each linked shot uses the same capture UUID as its original frames and records its session UUID. Old standalone archives remain reviewable. The raw frames and camera detections are stored separately from the analysis. Preserve both the shot and the matching archive when copying a session. New games save linked bursts automatically, so check free storage before lengthy sessions.

## Horizontal capture exports

The [three-position camera pack](RTX-LIVE.md) has its own settings. Keep the following exports available for the camera-specific paths.

Set absolute paths as Xcode build settings. A checkout without private exports still builds. The build log lists the selected files. Rebuilding with the settings removed clears the corresponding bundled models.

| Setting | Assets and behavior |
| --- | --- |
| `DIMPLE_HORIZONTAL_DIR` | Standard Trail pack. Requires `BallNet.bin`, `DenseBall.bin`, `PrecisionNet.bin`, `SpinModels.json` v1 and `Delivery.bin`. `CLUB_MODEL_DIR` can supply the last file separately. The first four replace the corresponding local fixture exports in the build only. |
| `CLUB_MODEL_DIR` | Directory containing `Delivery.bin`. Works on its own with the existing detector setup. The on-device path remains `Experimental/Delivery.bin` so club review and foam scoring can share it. |
| `TRAIL_FIT` | Close Trail calibration JSON file, version 2. Separate from ordinary Trail. |
| `STRIKE_FIT` | Lead calibration JSON file, version 1. Can be used without neural refinements. |
| `STRIKE_NETWORK_DIR` | Lead refinements. Requires `STRIKE_FIT` and v1 `ball.json`, `club.json` and `optical.json`. Optional `approach.json` requires both `launch.json` and `spin.json`. |

Without a pack, the existing `iOS/Fixtures` detector and spin exports remain available. BallNet can stand alone. DenseBall and PrecisionNet must be supplied together with BallNet. The legacy `SWINGSCOPE_EXPERIMENTS=YES` still selects `private/club-lab/Delivery.bin` when no directory is supplied. Explicit `NO` disables standalone `CLUB_MODEL_DIR` with a warning. The full pack is independent of this flag. Study assets still require both `DIMPLE_STUDY=YES` and `SWINGSCOPE_EXPERIMENTS=YES`.

The build checks the repository exporters’ Core ML header signatures and JSON versions, dimensions and weights using the [Rust model verifier](../ci/camera/src/models.rs). It copies only known files from the selected locations. Verify exported models on Apple hardware for compilation, numerical parity and camera accuracy. Keep private exports and training data outside Git.

## Verification before release

1. Stage the [horizontal exports](#horizontal-capture-exports). Check that the intended private detector, club and camera fits are in the built app. Run an inference smoke test for each on an iPhone. A clean checkout can build with limited capture capabilities. When a burst camera has no spin model, Shot Lab still supports launch and replay. Lead can also attempt optical spin with **Asymmetric dots** enabled.
2. Run the repository checks and [portable Swift tests and replays](HORIZONTAL-CHECKS.md). Keep generated inputs, archived simulations and device results separate.
3. Build and test the regular SwingScope scheme with its matching Unity export following the [iOS guide](../iOS/README.md#unity-graphics-in-swingscope). Run the native unit and UI tests. Exercise both impact positions and standard Trail in every mode. Check rotation, club changes, permissions, interruptions, frame replay, no-reads, retries, mulligans, early exit and resume after relaunch. Include a low-storage failure.
4. Collect independent shots from held-out sessions for each supported position, club, ball marking, device and lighting condition. Record every intended swing and whiff, including missed triggers. Compare launch, club speed, path, attack, face, loft and spin against a synchronized reference. Verify both strike axes with face markings. Check the sign conventions with known heel, toe, high and low strikes.
5. Report coverage for each field, false triggers, error distributions on returns, spin tolerance passes per attempt and end-to-end delay. Compare scored flight and carry using the same game conditions. Review regressions separately for each mount before release. The current synthetic results alone cannot establish production accuracy.
