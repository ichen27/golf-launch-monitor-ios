# SwingScope recorder

The app appears on the iPhone as **Dimple**. See [Brand](#brand) for the mark, colors and type.

For the older Behind, Trail and Main-lens Lead models, follow the [Omniverse setup and rollback instructions](../docs/RTX-LIVE.md). Set `DIMPLE_RTX_DIR` at build time to the sealed private pack and keep the original models available. The [0.5× Lead model](#lead-at-05-and-240-fps) is staged separately.

On **Play**, choose **Range**, **Play a Course**, **Closest to the Pin** or **Shot Lab**. For a course, preview holes and set the round options before tapping **Choose position**. Under **Position**, choose where the phone will be mounted. For the upright **Behind** view use the [guided camera setup](#remember-camera-settings). The [horizontal instructions](#play-a-swing) cover Trail and Lead.

Open **More** for [**Record only**](#continuous-recording-for-field-tests), [**Camera Lab**](#camera-lab), **Settings** and **Arc Lab**. Export a shot through the share sheet and import it into [Arc Lab](../docs/ENGINE.md).

Use a fixed iPhone to play **Range**, **Play a Course** or **Closest to the Pin**. The camera estimates the launch. The app simulates the rest of the flight, including carry, lateral movement and roll. Camera accuracy, trigger reliability and end-to-end latency still need real-device measurements.

[Active models and club tracking](../vision/models/README.md) · Set `SWINGSCOPE_EXPERIMENTS=YES` with a local Delivery.bin export to enable club-based foam scoring and club review. Without it foam launches are saved unscored.

[Browse the simulator screenshots](../examples/ios/README.md)

## Your golf profile

Tap the person icon on the home screen, then **Create account**. Choose a display name and a six-digit PIN. Add a photo, short bio, home course and self-reported handicap now or later under **Edit profile**. **Golf bag** lets you select up to 14 clubs for quick access while playing. **Activities** opens your saved sessions, including unfinished rounds. Saved shot counts include examples and no-reads.

These accounts work on this device only. The app starts in Guest on a fresh launch. To return, tap the person icon and choose your name. Sign out before handing over the phone. Names and photos appear on the sign-in screen. There is no online sign-in, cross-device sync or forgotten-PIN recovery. Keep your PIN safe.

Existing recordings and new Guest sessions remain in Guest. Signed-in sessions, shots, full-swing clips and saved impact bursts go to that golfer’s [local library](../docs/GAME-SESSIONS.md#what-gets-saved). Diagnostic files, camera settings and experimental model settings remain device-wide. A PIN controls access in the app. It does not encrypt exports or protect device diagnostics.

## Play and Progress

The greeting and handicap come from the current profile. Guest has no assumed name or handicap. Tap the avatar for **Me**, the weekday strip for **Progress**, or **Resume** for the original game and position. The weekly goal is three distinct days. A streak counts consecutive Monday–Sunday weeks with at least one qualifying shot. An unfinished week without a shot preserves the preceding streak until Sunday ends. Dates use the phone’s local calendar.

Choose four, eight or twelve calendar weeks including this week on **Progress**. Tap a club to feature it on **Play**. Averages use that window, with regulation and projected foam carries listed separately. Play highlights the newest flight in orange and shows up to eleven older paths in gray. After five qualifying shots, the consistency line counts carries within five yards of the unrounded mean.

**Progress** shows the latest estimated carry alongside the average. The flight chart uses available traces from the latest 20 qualifying shots. When the latest trace is missing, earlier traces stay gray. Tap the chart for coverage and dated carries. A missing trace does not remove an otherwise valid carry from the statistics.

**Carry consistency** shows up to 20 shots from oldest to newest. Filled orange dots fall within five yards of the selected club and ball average for the whole date window. The count covers all qualifying shots in that window. At 20 shots, compare the latest ten and the preceding ten against that same average. Tap for details. A change between two small groups does not establish lasting improvement.

Scroll down for your challenge and club distances. Tap a club to bring its charts back into view. The weekly goal, streak and calendar count practice across all clubs. Tap the calendar to see qualifying shot counts by day.

A qualifying shot belongs to the current library, has a known club and a valid captured launch and carry. The summary omits preview sessions, examples, manual or imported launches, mulligans, pending strokes, failed captures and review-only attempts. Counts can be lower than the totals in Me or Sessions. These are model estimates and can include different playing conditions.

**Start challenge** fixes the selected club’s rounded mean as the target. Select the same club and ball in Range. The next ten qualifying Range carries after confirmation count across sessions, even if you leave setup and return later. Aim for eight within five yards of the target. Check progress or end the challenge on **Progress**. Only one challenge per library is active. This practice drill does not establish five-yard measurement accuracy.

## Automatic ball calibration in Play

1. Open a Play mode and choose **Behind**, **Trail** or **Lead**. Tap **Set up with ball** and use **Regulation**. In Behind, mount the phone upright with the charging port down. In either side view, turn the top edge left and follow the level. The specialized Close Trail mount and foam mode use different setup instructions.
2. Place one white regulation ball directly on a level mat **without a tee**. Use the dashed guide. In Behind, tap the mat to move the box. In the side views, tap the ball center if the solid ring misses. Stabilize the stand and wait for six consistent measurements.
3. Behind asks you to confirm **Use height and align target**. The side views apply the measured height automatically. Confirm the source reads **Ball**, then mark both ends of the same long mat edge pointing downrange. Use **Check mat edges** if both edges are visible. Check that both yellow lines follow the correct edges before accepting.
4. Move the ball within the box or set a tee for the shot. Choose the actual club and tee setting. Restart setup after moving the phone. For field collection and interpretation, see [Live 3D capture](../docs/LIVE-3D.md) and [ball height and mat direction](../docs/SIDE-CALIBRATION.md).

The same 240 fps camera supplies setup and shot video. The app uses a 42.67 mm diameter, the observed outline and gravity to estimate the vertical drop to the bottom of the ball. A tee under the calibration ball makes the result too low. Six samples must agree within 10 mm for Behind or the larger of 15 mm and 1.5% for the sides. This checks repeatability. Version 12 (Behind), 13 (Main on the sides) and 14 (Lead Ultra Wide) save numeric evidence in `capture.stereo.trial.ballSetup`. The app discards setup images.

For Main, stage the [native detector](../docs/NATIVE-DETECTOR.md) with the Xcode build setting `DIMPLE_FLIGHT_DETECTOR` pointing to the private export. Older launch regressors remain available in historical and specialized paths. **Record only** continues recording independently of shot detection.

## Lead at 0.5× and 240 fps

See [measured coverage and limitations](../docs/LEAD-RESULTS.md) and the [first-session guide](../docs/FIELD-LIVE-3D.md#first-session-with-the-ultra-wide-camera).

Regulation **Lead** in Play requests the physical Ultra Wide lens at 1920 × 1080 and 240 fps. If that format is unavailable, setup shows **1× Main**. You can also choose Main for comparison. Changing lenses clears aim and calibration. Stereo, AR and foam use Main.

- Start in **Shot Lab**. Turn the top edge left, mount the phone across from you clear of the swing and shot, aim about 45° down and level the long edge. Leave about two thirds of the view open toward the target. Use bright, even light.
- Start with a white regulation ball directly on the mat. Once the height locks, align the target, set the club and enter the tee gap for the shot in **Setup**. During a session, select the club first, reopen the club picker and use **Tee → Apply** to change its saved gap. Wait for **Ready**. The camera shortens its exposure for motion once armed. Add light if the image becomes too dark. Try high-contrast colored balls after checking white.
- To compare with TrackMan, follow the [field attempt log and pairing check](../docs/FIELD-LIVE-3D.md#pair-lead-attempts-with-trackman). Keep an ordered record of the club, ball color, tee gap, time and reference result for **every** attempt. Include missed triggers and no-reads in the count. Start with a short set and check that the videos open before continuing.
- In **Sessions**, open the filmstrip for the 960 × 540 impact frames and the play icon for the matching color clip when available. A triggered burst requests a 1080p review movie from the compressed video buffer even on a no-read. A missed trigger creates no burst. Video storage can fail independently of the burst. Check **Clips** for saved movies.

Set `DIMPLE_LEAD_TEMPORAL=/private/path/LeadTemporal.json` when building with Xcode. A missing model leaves 0.5× available for collecting unscored attempts in Shot Lab. Scored modes require the model and a spin estimate. Accuracy on real Ultra Wide swings needs independent testing.

The 0.5× setup uses the frame lens matrix when available. Otherwise it estimates focal length from the active format's field of view and assumes a centered principal point. The `leadOptics` field records the source, format, distortion correction state and intrinsics in unrotated 960 × 540 pixel centers. Burst metadata includes `frameOptics`, sensor timestamps, shutter duration, ISO, exposure offset and the source of the rolling-shutter estimate. The 3 ms readout is a prior. The color clip and burst share a UUID in separate `FullSwings` and `Strike` directories. The burst's `requestedClipID` records the request. Verify the corresponding `swing.mov` and its clock before training.

## Stereo calibration in Play

1. For a separate height measurement choose **Other ways to set height → Use stereo** on the side, or **Cancel** then **Stereo check** in Behind. The [AR mat scan](#optional-3d-mat-scan) and manual height are also available. Behind foam and Close Trail still offer their original stereo setup.
2. Mount the phone in its final position with the hitting surface visible. Leave the stand still while the phone checks Main and Ultra Wide, then returns to Main at 240 fps. A ruler and an AR sweep are optional. The check samples the visible surface beyond the hitting box. A small foreground object can be an outlier. A broad second surface, reflections or low texture can make the result unreliable.
3. Check the stereo height, place the hitting zone and complete the position’s usual target alignment. Close Trail still requires the specified mount and forward angle. If calibration fails, retry or use manual setup. Stereo never replaces your remembered manual height.
4. Leave the stand in place for the session. Each saved live attempt gets its own copy of the current calibration evidence. Repeat setup after moving the phone, even if tilt and roll look unchanged. Gravity cannot detect a level slide or a pan.

In horizontal Play setup, turn the top edge of the phone to the left. Follow the arrow over the preview. Two arrows adjust downward tilt. A single arrow identifies the end to raise. When the bar turns green, keep the stand still. A green level means the phone angle is ready. Wait for the measured stereo height before aiming. **Use manual height** switches to manual setup.

Lead with Main accepts 45–75° down. Lead with Ultra Wide accepts 33–75° down. Close Trail needs 52.38° down within 3°. Both use a ±1.5° roll limit. Standard Trail uses its own more upright camera position. Each guide uses that position’s capture rules.

The setup uses three synchronized pairs and checks surface agreement across frames and regions. It then checks the 1080p Main view against setup landmarks, gravity and a short measurement of delivered frame times. A matched view alone cannot supply a height. Verified height and focal length set the scale of the camera geometry. The existing impact models and their training ranges still apply. A single high-speed view cannot directly measure every airborne depth, club point or body joint.

### Reviewing and exporting a shot

Open **Data → Stereo calibration** on a saved shot or view the calibration in Behind clip review. The check ID links the shot to a numeric report under `Documents/StereoChecks`. Stereo setup images and audio are discarded. The saved video or burst remains the source for replay. A missing trigger can still leave a swing unsaved. Use [continuous recording](#continuous-recording-for-field-tests) when measuring detection coverage.

- `capture.stereo` on shots and clips and `stereo` in impact metadata contain the position, original manual height when available, trial, capture gravity and any invalidation reason. The trial includes the paired lens matrices, relative rotations, baseline, timestamps, floor fits, image agreement and Main cadence. Older and non-stereo records can omit this field.
- When a resting ball is localized, `address` stores its 960 × 540 sensor pixel, tee clearance, radius, estimated center and ground point in meters relative to the camera. The axes point right, up and forward in the unrotated sensor frame. The raw paired camera transforms use a downward image Y axis. Target axes require a known heading. Missing observations stay absent.
- A rejected or expired trial is useful for measuring failure rates. Do not treat a height inside a failed fit as applied calibration. Compare independent remounts and reference measurements before relying on absolute accuracy.

### Review in 3D

Use **Play → Range** and complete ball, stereo or AR setup and target alignment. Select the actual club. Frame one golfer with both feet, hands, club and ball visible. Leave the stand fixed and save a swing. Close the live camera, then open the saved shot in **Data → Review in 3D**. The same review is available from the shot editor, individual Behind clips and Saved impacts. Drag to orbit, select a fixed view or scrub the slider. **Near impact** slows the launch window. **Full window** shows the available motion up to 850 ms before and 480 ms after the event. A short impact burst covers much less time.

A saved attempt needs a camera setup, a resting ball, original frames and usable timing. New 3D records can also retain an explicitly entered height. The report labels that source as manual. Automatic analysis runs one attempt at a time after camera release while the app is active. Reopening review can build a missing report after a restart. Skipped setup, continuous takes and video without a located event can lack a reconstruction. A no-read may still have usable measurements. Retain missing tracks when evaluating coverage.

- **White ball** uses timed image centers and a gravity model anchored at the resting center. Behind may follow the ball beyond the original crop while the images agree. The path ends at the supported samples. A dashed path means depth is sensitive to small image errors. The review withholds launch values for those fits. A solid path can still be wrong if the setup is wrong.
- **Orange shaft** connects a detected clubhead to a grip inferred from both wrists. It assumes a straight shaft with a grip-to-head length based on club selection. Competing depths, an unknown club or hidden wrists can leave the shaft unavailable. The tracker never forces contact.
- **Teal joints** combine single-person 3D pose, 2D visibility and repeated foot support. Body scale assumes a planted ankle center 8 cm above the mat. A raised heel is allowed. Close views often omit the feet.

Use the share icon in the 3D sheet to export the numeric `swing-3d-v1.json` saved beside the source. This contains no frames. Keep it with the recording and its calibration metadata using `shotID` and `trialID`. The source image observations use unrotated 960 × 540 pixel centers. Times are seconds relative to the event on the source clock. The event can be a trigger or departure frame. Fitted contact can differ. Observation confidence is a detector score or a tracking weight, including fixed weights of 0.75 for archived head points and 0.8 for burst ball points. It does not measure depth accuracy.

Camera XYZ is in meters right, up and optical forward from the active lens. When an independent aim exists, `target` also expresses each track in meters downrange, right and above the mat, with zero on the floor under the resting ball. Without aim the replay is camera-relative. Use `flightDepthUncertain`, `notes`, sampling counts and fit diagnostics when interpreting results. Stereo uses two cameras during setup. AR tracks the chosen surface during a sweep. Each swing uses one high-speed stream. Review does not change scoring, carry, spin or the flight used by the game.

For regression checks run `bash ci/mat-scan.sh` on a Mac with Xcode and an iPhone simulator runtime. To reproduce the optional diagnostic, set `DIMPLE_AIRBORNE_SWEEP=1` in the test process and run `AirborneTrackTests/testSyntheticViewSweep`. The sweep uses synthetic center noise, gaps and mild drag with exact geometry for four viewpoints. Of 384 launches, 335 met all three development limits with 50 ms available and 226 did so with 23 ms. The limits are 3 mph for speed and 1.5° each for direction and elevation. All Behind fits triggered the sensitivity warning in this sweep. These results measure the solver on constructed inputs. Validate real camera coverage, delivery and timing separately using independent remounts, launch monitor readings and a calibrated second view.

### What the check measures

If Main supplies its 240 fps intrinsic matrix, the check uses that measurement. With only a nominal field of view, it tests whether the pixels agree with the fixed 1× Main view measured at setup. This requires stable setup optics and matched 1080p framing, with tighter motion limits and landmarks near the edges. No image shift or zoom is fitted. Reports from version 2 onward keep the nominal comparison in `nominalHandoff` for diagnosis. The `measuredIntrinsics` flag stays false in this case.

Version 8 uses the same Main camera exposure policy as Behind when checking the 240 fps view in all positions. The default setup limit is 2 ms. A selected 1 ms limit stays in effect. After the comparison, the camera restores the shot exposure, including the short shutter used for impact tracking. The report includes measured shutter duration and ISO for the comparison frame when available.

If Main starts at 240 fps but its initial timing window misses the required rate, the check can measure one more complete window. The first window remains in the report as `startupCadence`. A slow second window, a 120 fps format or corrupt timestamps still fail. The floor estimate is applied only when the view and timing checks pass.

Version 7 resets the exposure limit during horizontal 30 fps setup. If automatic exposure keeps reporting an adjustment, both lenses must show stable shutter duration and ISO over ten readings spanning at least 290 ms. The `stableExposurePairs` counter shows how many pairs required that check. The 240 fps camera reapplies its own exposure limit.

For a downward Standard Trail view with a dense grid, the fit can correct up to 0.4% relative horizontal image scale. It also checks for abrupt disparity changes across adjacent bands, since a step can look like a change in camera height. The sparse control retains the original fit. A smooth or untextured change in floor height can still be hard to distinguish from optics. The selected surface and physical accuracy require separate verification.

Version 6 adds numeric frame counts, pairing delays and reasons for discarded samples to the setup report. During stationary setup at 30 fps, Main and Ultra Wide frames may differ by up to 17 ms. The matcher retains up to two frames per lens and consumes each frame at most once. The timing of moving shots, floor agreement and high-speed view checks are unchanged. Older reports omit the new fields.

Version 5 records the selected position and whether the player was in Record only, including on failed checks. At 20° down or more on standard Trail, the check samples more rows through the center of the mat and fewer columns at the sides. Main-lens Lead needs 45–75° down and a level long edge. When 240 fps supplies only an assumed center, a difference within 1% of each image dimension can proceed to the fixed-grid image check. The limit on measured median displacement remains 2.5 pixels.

Version 4 lets the visible floor and nearby features carry the check when a wall is blank. Matches must span two directions and include the lower view. A narrow stripe of detail is insufficient. The report records the spread, lower-view count, previous coverage decision and estimated shift at the image corner from scale or rotation. This last measurement can reject a crop change even if a small pan hides it on one side. Floor agreement, phone stillness and the return to the Main view are checked separately. No ruler is needed.

Version 3 compares two sampling grids on the same pairs when resolution allows. The 32 × 28 grid includes the original 16 × 14 sites. Each pair gets an independent lens and height fit. Four additional fits each omit one region and predict its matches. Only `floor` can supply a candidate. The original `sparseFloor` grid serves as a control. Both can include `fits` with regional counts, omitted heights, prediction errors, lens corrections and residuals, even when a height is withheld.

## Camera Lab

Open **Play → More → Camera Lab**. The settings row above **Record video** shows the selected preview lens, position, resolution and requested rate. Tap it to set up a take. Camera Lab keeps its settings and results separate from Play and Record only.

1. Choose **Behind** for an upright phone or **Trail** or **Lead** for a horizontal phone with the top edge to the left. Keep the stand fixed. Pick one rear lens or **Two cameras** for Main and Ultra Wide together. Dual mode uses the same resolution and frame rate on both lenses. Choose which lens supplies the preview and optional estimates.
2. Choose an available 720p or 1080p format and frame rate. The app checks the hardware again when you apply the format. Check the actual fps and camera drops in the preview. Lower the rate or resolution if the pair exceeds the device budget. **Max exposure** limits shutter time to reduce blur. Try Auto first and 2 ms or 1 ms in bright light.
3. Leave **Live reads** off to record immediately. For optional launch estimates, enable it at 60 fps or faster with the flight detector installed. Enter the height of the selected lens above the mat. Tap the center of a white regulation ball resting directly on the mat, then a point farther along the intended line on the same level surface. Use **Reset** to correct the marks.
4. Tap **Record**. With live reads, wait for ball lock before swinging. Place each new ball at the same mark. The lab attempts ball speed, launch angle and signed direction on the preview feed. A weak track can return a reason without numbers. A missed trigger may create no entry. Count actual swings separately.
5. Tap **Stop** to finish. Open **Takes** for playback, saved frame rates, drops and live results. **Share take and data** exports local files from the active golfer’s take. Each lens has a silent movie and a CSV of sample timestamps. Use the raw timestamps and offsets in `capture.json` to align the streams. Matching frame numbers do not imply simultaneous exposures. `take.json` records the test settings, initial gravity when available, optional calibration marks and results.

Recording continues across missed shots. Leaving the foreground, a camera interruption, low storage or a writer failure can end a take early. Check each movie before counting it as complete. Camera Lab does not combine the two views into a stereo launch or change scores. The live detector uses a manual ground plane, nominal lens optics and a stationary-ball departure trigger. Its performance with real swings, especially at lower rates and on Ultra Wide, needs device testing.

For a lens comparison, keep the mount, ball, club, lighting and target fixed. Record Main alone at 240 fps, Ultra Wide alone at 240 fps and the pair at its highest working rate. Repeat the marks for each lens. Log misses and matched reference values for every take.

## Continuous recording for field tests

1. Choose **Play → … → Record only**. Select **Behind** for upright video, or **Trail** or **Lead** for landscape video with the top edge left. Tap **Set up camera**. When the preview is live, **Record without setup** starts immediately. For a calibrated take, tap **Stereo check** and wait for a verified height or enter a manual height in feet, frame the hitting zone, tap **Align target** and mark two points on a straight mat edge toward the target. Both options work on an empty mat without a detection model.
2. For the calibrated option, tap **Start recording**. In either mode, check that the red border appears and the elapsed time and frame count advance. Swing as many times as you like. The camera saves everything between swings, including practice swings, setup motions and missed detections. There is no game, scoring, automatic trimming or ten-second limit.
3. Leave Dimple open. Tap **Stop recording** and wait for **Saved in Clips**. Open **Record only → … → Clips** to play or share the movie and camera data. Start a new take if the phone moves. **… → Record 10 s** remains a separate timed option in Camera setup.

Budget about 540 MB/min at 240 fps or 270 MB/min at 120 fps. Actual file size varies. The screen stays awake while recording. Moving to the background, low storage or a sustained camera stall stops capture and the app tries to finish the partial movie. A write failure or force quit can still lose footage. Verify a short pilot take before a long session.

With an active check, the take includes the trial in `continuous.stereoTrial` as well as the calibration record in `capture.stereo`. A quick recording can retain that report without a target line. Check actual frame times separately from the setup cadence.

Each take includes a silent H.264 `swing.mov` and `capture.json`. Guest saves in **Files → On My iPhone → Dimple → FullSwings → unique ID**. For signed-in golfers use **Clips** in the same profile and share both files. Keep both files together. For offline splitting, use the movie’s frame presentation timestamps. The sidecar stores the start request time, camera and ball settings, position and orientation. **Record without setup** omits height, tee, zone and aim. For an aligned take the saved zone and target line use the original sensor coordinates. Initial equipment settings may differ from individual swings. Record club changes and reference times separately.

`continuous.timing` summarizes accepted frames, elapsed seconds and intervals longer than 1.5 nominal frame periods. Check `interrupted`, `mountChanged` and `continuous.stopReason`. Missing timing means finalization was unconfirmed. A continuous take has no detected impact or single-swing frame array.

New continuous takes include optional `continuous.timing.poseSamples`. Each entry gives seconds relative to the movie clock and the latest available gravity-derived up vector in sensor coordinates (`upRaw`, an array of three numbers). Missing or stale motion leaves the vector absent. The first and last written frames are retained. Sampling starts about every half second and becomes less frequent on long takes to stay within 4,096 entries. Compare tilt and roll near a strike against the original setup. Sensor delay and sparse samples limit timing precision. These values cannot detect a slide or rotation around the vertical axis.

## Optional 3D mat scan

In a new game or **Record only**, choose **Behind**, **Trail** or **Lead** and tap **Optional AR mat scan**. For Close Trail, select the closer mount first and choose the club from the scan button. A completed AR scan starts a comparison with the 240 fps Main view. Keep the phone still through this step. **Skip scan** returns to camera setup.

1. Point the phone at the hitting mat. Reach forward and back or move sideways while sweeping across a well-lit edge. The bar measures 25 cm of horizontal travel. Turning in place cannot establish the distance. You can stay planted.
2. A blue grid shows the horizontal surfaces ARKit has detected. Aim the crosshair at the top of the mat and tap **Use this surface**, or tap the grid there. The selection turns orange. Watch for the floor or a table at a different height. Use the restart arrow to start over.
3. Put the phone in its final stand, upright for Behind or top edge left for Trail and Lead. Follow the level and hold bar, check the estimated lens height, then tap **Continue to camera**. The point can leave the frame. Leave the phone in place through handoff. Check for the **AR** height label and align your target before playing. If the check fails, rescan or choose manual height. Manual height alone cannot enable 3D review.

Brief tracking gaps preserve your selection and movement progress. A dim grid means tracking is recovering. Keep a well-lit edge in view and let the hold bar refill. If tracking restarts or the surface stays lost for more than 1.5 seconds, select the mat again.

**Optional Behind comparison.** Choose **Add point B for comparison** after selecting a recognizable A. Mark B on the same mat at least 40 cm away. Keep both visible from the stand, then tap **Compare in camera**. Tap the same points in order in the high-speed view. Orange rings show projected points, crosses show your taps, and distances are in 960 × 540 sensor pixels. **Use height only** returns to the one-surface path during scanning. In the comparison, enter decimal feet under **Tape measure** to see the height difference. **Continue to setup** discards those comparison inputs.

The mesh estimates a surface boundary. It does not certify every square was observed, identify the mat material or reconstruct the room. Tracking loss may require another sweep. No AR images, room map, tapped coordinates or tape-measure entry are saved. New camera clips and impact records can carry [ground geometry alongside video](../docs/GROUND-VIDEO.md). A gravity mismatch of 2° or more invalidates the measurement. Gravity alone cannot detect panning or moving the stand without changing tilt or roll. Rescan after moving it. Legacy scan metadata alone never supplies 3D scale. A verified AR mount can supply height and lens geometry to the same live measurement and replay paths as stereo. Existing shot and club restrictions still apply. Continuous takes preserve calibration evidence for later processing and do not automatically produce per-swing replays.

### Verifying the AR transfer

Dimple keeps the height, orientation and lens information from the final steady AR frame. It compares that image with five Main frames spanning 100–200 ms near the end of a continuous 240 fps timing check. Focus changes and timing retries reset the sample window. The setup images stay in memory only. A scan left waiting expires after 12 seconds.

When Main supplies measured intrinsics, Dimple uses them directly. Otherwise the format field of view gives a starting estimate. Dimple accounts for a centered crop and estimates one scale about the sensor center from alternating regions of an 8 × 6 grid. It applies the same scale to focal length and the optical center's offset. The resulting focal length must be within 2% of the nominal Main value. Dimple never fits a translation or rotation to absorb a pan. An actual axial camera move in a flat scene can resemble a scale change. Keep the stand fixed.

The five images are smoothed and averaged for landmark matching. With an estimated scale, at least seven spatially distributed regions must agree on the fit. The other 24 regions are reserved for verification. At least nine and at least half of the textured verification regions must match, including evidence near the edges and on the mat side. Dimple checks residual drift, coverage and consistency across the view, then tests the same independent landmarks in each individual frame. A brief camera movement can invalidate the comparison even if the average looks steady.

With a steady Core Motion reading at the final AR frame, version 11 compares that sensor with gravity readings at the five Main images. The AR plane still defines the floor. Four agreeing images including the last, at least three distinct sensor timestamps and all five visual checks are required. A marginal isolated reading can be excluded. Missing baseline data keeps the original version 10 check. The report retains image diagnostics on motion failures.

In **Data**, open **AR calibration** to inspect the check ID, frame count, landmark count and accepted focal length. Version 10 of the trial in the capture field `stereo` preserves the original `ar` measurement, nominal or measured `highSpeed` lens and numeric `arMapping` evidence. Rejected fits are diagnostic only. A verified correction supplies Main geometry to 3D reconstruction, using the scanned plane and retaining motion measurements separately. The exported review names its source in `conventions.calibrationSource`. The independent `groundScan` features, previous version 9 trials and dual-camera stereo trials retain their original interpretation.

To test on a phone, repeat one setup with each method at the same mount. Record the pass rate and check the reported height against an independent measurement. With each successful mount, save two swings from different resting positions and verify the check ID stays the same while ball coordinates change. Move the stand, confirm a rescan is required after a tilt, and align the target again. A check passing cannot establish launch accuracy or detect every sideways slide.

On a Mac with Xcode and an iPhone simulator, `bash ci/mat-scan.sh` checks the scanner against the device SDK and exercises geometry, saved metadata, simulated surfaces, camera navigation and fallback in a temporary test host without Unity. For physical validation, repeat each position across independent remounts. Include failed scans, check the height against a tape measure, and confirm a saved clip after handoff. Hardware accuracy cannot be established in the simulator.

## Remember camera settings

For **Behind**, tap the ball below the preview to choose **Regulation** or **Foam**. Expand the foam profile to check diameter and mass. A resumed round keeps its original ball. New sessions remember your last valid club. Pick or change it in the session before swinging. If the club is blank, the monitor waits for a selection.

For manual setup, tap **Enter camera height**. Measure vertically from the hitting mat to the center of the rear lens. Enter decimal feet, for example **3.5** for 3 ft 6 in. The field accepts 0.98–5.25 ft and up to three decimal places. Dimple remembers the height for future sessions. Tap the ball below the preview to update it if you move the phone. Older setups need a first entry because their stored heights could have been defaults.

Tap **Frame hitting zone**. Move the box over the hitting area, or drag a corner to resize it. Tap **Align target**, then tap two points on a straight mat line parallel to play, near end first and 1–2 m apart. Use **Undo** if the first point is misplaced. You can start with an empty box. Repeat alignment after moving the phone.

For an optional height check in **Behind** setup, place one white regulation ball **directly on the mat** in the box. Tap the ball settings below the preview. If six consecutive outline fits agree within 10 mm, you’ll see a second estimate. A tee, an incorrect ball size or a shadow can bias it. Check it with a tape measure. If the value matches, tap **I verified … · Use this height** while the ball is still locked. Otherwise enter the measured height yourself. Recheck the alignment after changing height. This check does not run in **Record only**.

For eligible automatic regulation clips withheld because the ball size disagreed with setup, open **Clips → Review → Recheck with measured heights**. Enter the actual camera height in feet and the clearance below the ball in millimetres. Use **On mat** for zero clearance. **Recheck this clip** reruns the analysis for a temporary estimate. It leaves the saved setup, recording, analysis and score unchanged. A timing or tracking failure can still prevent a flight.

With **Omniverse camera · Experimental** enabled, automatic **Behind** recordings at 240 fps also check for a swing, likely contact and a departing regulation ball. Keep your hands, shoulders, hips and feet in view through the finish. Open **Review** to see each check. A short chip or a hidden wrist can leave the swing unclear. The video remains available and the game waits for another swing. A detected strike can still have no score if the timing or launch is uncertain.

On private builds with the [Behind video classifier](../docs/RTX-LIVE.md#experimental-video-model-in-review), open **Review → Video model** to see **Likely hit**, **Unlikely hit** or **Unclear**. This experimental second opinion uses the video alone. It cannot add or remove a score. It groups non-strikes together, including practice swings and missed balls.

If a locked regulation ball disappears behind an obstruction and the camera cannot confirm departure, Behind may save a video for review. The clip cannot advance the game. A ball that returns promptly to the same spot cancels the pending review.

A saved automatic swing can also have a late trigger. If a 240 fps regulation clip loses sight of the ball for over 40 ms, the analyzer can check the start of that interval for a short outward track. It needs at least four observations and a contact estimate consistent with the video. **Timing uncertain** keeps the track available in **Replay swing** and leaves carry and score blank. To recheck an earlier clip, open **Clips → Review → Analyze swing**. This does not change a saved score.

During play, the camera fits the ball outline and uses its diameter and gravity to estimate the vertical drop from the lens to the ball bottom. Clearance equals lens height minus this drop. Three frames must agree within 10 mm. Values within about 8 mm of the mat count as grounded. Estimates outside the accepted range, poor edges and early swings use the saved club fallback (initially 35 mm for Driver and zero for other clubs). The live view and clip review label that fallback as assumed. An incorrect lens height, ball diameter or blurred edge can bias all three frames. This is an experimental estimate with no physical accuracy guarantee.

When a regulation ball locks, the Ready cue waits up to 0.45 seconds for the initial check. A stable clearance below −30 mm or above 132 mm shows **Check camera height**. Tap **Setup** between swings to remeasure. Capture continues during the check and warning. If two more groups of three frames agree that an existing tee estimate is incompatible, the camera discards it and uses the selected club’s fallback until it gets a valid estimate. The first obscured frame freezes the selection for that swing.

## Read your range session

In portrait Range, select **Auto**, **Camera** or **Game** to follow the ball or keep one view visible. After a shot the results show carry, total distance and ball speed. Open **…** between swings to pause, review available video, change the delay or return to setup. **Resume** waits for a fresh ball lock. **Save and exit** keeps the session open for later. **End session** asks for confirmation.

**Closest to the Pin** groups shots at each distance into sets of ten. Play can continue into another set. Best on green uses the closest qualifying landing at that target across the session. **Shot Lab** brings estimated contact to the top of Impact when the relevant measurements exist.

Select one club in **Dispersion** to see average carry and how many shots fall within five yards of it. The rings are five yards apart. The orange outline marks the latest visible shot. Switch between carry and total to move the plotted endpoints while keeping the carry summary fixed.
Open **Review shots** or select the session from **Sessions**. With two or more flight estimates, tap or drag across **Carry by shot** to inspect individual distances in yards. Attempts without a carry estimate are marked with a cross and excluded from the average. The summary counts all attempts.

## Unity graphics in SwingScope

> **Deprecated for simulator previews** — older WebGL-only SwingScope builds and installations with an outdated Unity player. The same app icon can open different builds on different simulators. Verify the installed player before capturing gameplay.

Build the **SwingScope** scheme to use the Unity courses in the same app as the camera and session library. The standalone Unity player has its own menus and simulated shots. Installing it separately does not update SwingScope.

From the repository root, use Xcode with the iOS SDK and a licensed Unity 6000.3.12f1 editor with iOS Build Support.

```sh
# Set UNITY_EDITOR to the .app path if installed outside Unity Hub.
bash iOS/Tools/build-golf.sh ios
open iOS/SwingScope.xcodeproj
```

Select your signing team and run SwingScope on an iPhone. The build embeds the signed Unity framework and matching course data from `Unity/Builds/Player`. Rerun the script after changing the Unity scenes or scripts. For another build location, set the Xcode build setting `GOLF_PLAYER_DIR` to a directory containing both `UnityFramework.framework` and `Data`. Use matching bundles, including both scenes and the SwingScope display bridge. The older standalone 0.6.0 export lacks the bridge.

For Apple silicon simulator testing, run `bash iOS/Tools/build-golf.sh sim` before the first build and whenever Unity sources change or the export’s origin is uncertain. Then build and install the SwingScope scheme on the intended simulator. The build uses `Unity/Builds/SimulatorPlayer` or the `GOLF_SIMULATOR_DIR` build setting. Pass `-openShotLab` as an Xcode launch argument for a camera-free startup check. Run `RecorderTests/testEmbeddedDisplay` to check the transition from Tour Range to Shot Lab and the three session modes. Both iPhone and simulator builds require a Unity export for their platform. The build stops with the appropriate export command if the framework or scene data is missing. If the player cannot start, the app shows **Unity player unavailable** before opening any game controls. Mac Catalyst supports the clip recorder and session archive. Only standalone browser demos use WebGL.

- **Range, Closest to the Pin and Play a Course** keep the recorder, preview controls and saved rounds. After camera setup, the embedded Unity player draws the terrain, shot and overhead view. Open **Sessions → Course replay** to draw a previously saved trajectory.
- **Shot Lab** previews the simulated path on the same Unity practice field. It never writes a shot to the current session.
- **Tour Range** on the home screen opens the standalone five-target simulation inside SwingScope. Use **Done** to leave. This optional practice mode uses its own controls and does not record camera swings or create session entries.

### Simulator captures

[Home](../examples/ios/unity/unified-home.jpg) · [Tour Range](../examples/ios/unity/tour-practice.jpg) · [Range](../examples/ios/unity/range-tee.jpg) · [Pin challenge](../examples/ios/unity/closest-tee.jpg) · [Pebble Beach](../examples/ios/unity/course-tee.jpg) · [Shot Lab](../examples/ios/unity/lab-preview.jpg) · [Simulated flight](../examples/ios/unity/lab-flight.jpg)

The Unity export, compiled frameworks, local inference weights and device signing assets stay out of Git. The editable renderer lives in [Unity](../Unity), and the integration contract is in [Game sessions](../docs/GAME-SESSIONS.md#shared-display). [Course and asset credits](../docs/TOUR-RANGE.md#third-party-assets) apply.

## Play a swing

For **Trail** and **Lead**, turn the top edge left. Both let you start on an empty mat. For **Behind**, see [upright setup](#remember-camera-settings).

1. **Camera height** — Use automatic ball setup or measure vertically from the hitting mat to the center of the active lens and enter decimal feet. Dimple remembers separate manual heights for each position and Lead lens. For Trail (0.33–5.25 ft), use the in-app placement guide. For right-handed play, start 1.77 m behind the ball and 57 cm right when facing the target. Keep the downward tilt under 45°. For Lead (1.64–8.2 ft), mount high across from you, just ahead of the ball. Tilt down 33°–75° for 0.5× or 45°–75° for 1×, with roll within ±1.5°. Keep the stand clear of the swing and shot.
2. **Hitting zone** — Choose the ball type. Tap the mat to move the box, leaving room for early flight. Trail also allows dragging the box. Keep the ball away from the striped edges. For a scored Lead round use a regulation ball.
3. **Align target** — Tap the near end of a mat edge parallel to play, then a second point farther along it toward the target. Use **Undo** for a misplaced first point. Trail also supports **Screen edge**. Tap the ends of the physical bottom edge from left to right, below the horizon. If setup needs a correction, follow the instruction above the button. Tap **Start round** on a course or the corresponding start button in another mode. Wait for Ready before swinging.

If Start is unavailable, keep the measured height and follow the live instructions for the selected position.

- **Trail** checks the box against the ground visible from the camera. If you see **Move box lower** or **Move box higher**, tap it to try an in-range part of the picture. Confirm that the box covers the real hitting spot. The suggestion is based on geometry and cannot identify the mat. If the second aim mark is rejected, tap a different point without redoing the first. Use **Undo** to replace the first mark.
- **Lead** shows both tilt and roll when the camera needs adjustment. Aim about 45° down at 0.5× or 58° down at 1×. Keep roll within ±1.5°. Correcting the height entry cannot fix these angles.
- If the phone moves enough to reset the box and aim, place the box again and mark the target. Check the height if the lens moved vertically. A slide or rotation about the vertical axis can change aim without triggering a warning.

**Check mat edges** is optional in Trail and Behind setup after you mark a mat line. Place the box inside a darker hitting strip with both long edges visible against lighter turf. The app looks for two boundaries that point the same way on the floor. Check both yellow lines against the live image. Choose **Use strip aim** only if both follow the strip and the strip is parallel to your target. **Keep my marks** preserves your line. If the camera moves or the edges disagree, check placement and mark again. The app cannot tell where a simulator is aimed.

For standard Trail play, the following options also apply.

1. **Shot delay** — During setup or in the round menu (…), choose Instant (default), 3, 5, 10, 15 or 20 seconds. The app remembers the choice across games. Time starts once the automatic shot and game state are saved. Tap **Play now** to skip this wait once. A no-read, manual preview, saved replay or Shot Lab shot has no countdown.
2. On the range or pin challenge, put the next ball anywhere in the usable part of the square. While the app looks for the ball, the game fades behind the live camera. The game returns to full view at **Ready**. Tap the camera button to inspect placement again. On the course, accept the result to move to the next lie or take a mulligan. Use **… → Camera setup** if the phone or hitting spot moves. Recheck alignment after any change in camera orientation, even if the app does not warn you.

**Row timing** — In **Zone → Lens / tee**, keep the stand fixed. Slide one straight vertical edge sideways across a plain contrasting background several times in both directions for six seconds. Keep the edge angle constant. The experimental measurement uses the change in row skew with velocity. If the sweep fails, the previous setting stays in place. Repeat to check consistency. Changing the edge angle with the direction of motion can mimic a scan. Use **Clear timing correction** to switch off the correction.

**Ball outline** — Enter the tee height first. Hold a white regulation ball still in the zone at 1080p. **Measure ball outline** applies a lens height from three recent previews. Compare it with the ruler measurement before starting. Occlusion, a soft edge or clipped highlights can bias this estimate.

**Marked ball** — In **Ball type**, enable **Marked ball · optical spin only** for a white regulation ball with irregular dark dots. Use bright light and 1080p at 240 fps. A shot without enough consistent optical evidence stays in history with launch data when available. It does not score. With this option off, regulation spin may come from the existing historical estimator. See the [measurement and simulation checks](../docs/PHONE-ACCURACY.md).

**Tee height** is the clearance under the ball. Use zero on the ground. In **Lens / tee**, choose **Mark ball on mat** with the ball directly on the hitting surface. Tee it up at the same spot, then tap **Use estimate** and check the millimeters. Even a small movement toward or away from the lens can look like a change in height. The stepper accepts a measured value. Use **Reset to ground** before returning to the mat. Selecting a club does not change this setting.

### Capture and recovery

Wait for **Ready · swing now** before each swing. During automatic play Dimple watches for ball departure and checks for a brief burst of motion around the most recent confirmed position. A short obstruction can trigger an extra video. Only a valid flight can advance the game. The first playable result ends the turn. Wait for Ready again before the next intended shot.

**Review videos.** While the camera is watching a regulation ball, Dimple can save a possible swing even when it cannot measure the shot. In **Sessions**, look for a review video in the Trail shot list or under **Recordings without a shot** for Lead and Behind. These videos never create a score or advance the turn.

- **Lead** can keep a clip when the ball disappears under the club, the mat becomes visible and the camera sees outward motion too briefly for a launch fit.
- **Trail** can keep a clip when a stationary ball near the edge of the box disappears during a short motion pulse. Return the ball to the usable part of the box before the next shot.
- **Behind** can keep a clip when the last frame before a brief interruption showed a locked ball and the next frames show empty mat.

The camera can still miss events before a lock, during a pause or if storage runs out. For a full video independent of detection, use **Record only** and check that the timer is advancing before the first swing.

**Miss logging is automatic.** While the live camera is watching, Dimple saves a small grayscale timeline of the selected zone, even before Ready. Sudden motion, a rejected impact or loss of ball lock can also save a short silent full-frame video for investigation. Normal captures that produce no launch stay in shot history with their analysis result. Diagnostic events never affect scoring. Logging stops when the watch ends, including pauses for menus and playback.

**Keep last 6s** is an optional shortcut to put up to six seconds of silent video in **Review shots**. It has no effect on automatic logging or your lie.

Automatic shot clips use up to two seconds around the event. Saving starts immediately while analysis runs in order. With three analyses outstanding, further clips are saved for review only. Two review writes may be active at once. If both are busy and the analysis queue is full, an automatic capture pauses with an error. Resume through camera setup.

**Sound assist** in **Zone → Lens / tee → Automatic capture** starts off and asks for microphone access when enabled. A sharp sound can support weaker tee movement. Nearby bays may cause extra clips. Sound alone cannot trigger a recording. No audio is written to disk. A permission denial leaves visual capture available.

**Local storage** is in **Files → On My iPhone → Dimple**. The **Dimple Diagnostics** folder rotates old zone images and possible-miss clips independently, with budgets of 768 MiB and 512 MiB. The event index **Dimple-capture.jsonl** rotates at about 8 MB and keeps one previous file. Videos may show people around the mat. Keep these files private. See [what is saved and how to investigate a miss](../docs/CAPTURE.md).

**Exposure limit** controls how long the camera gathers light for each frame. Start with **Auto** (the default), then try **2 ms** for a shorter streak or **1 ms** in bright light. The iPhone still adjusts ISO and can expose for less than the selected limit. The app remembers your choice. Check the live exposure and ISO after the preview settles. If the ball looks dark or noisy, add light or return to Auto. Changing the limit leaves the frame rate and row readout calibration alone. Open **Lens / tee** to change this setting.

For a comparison, keep the lighting, ball, club and camera position fixed. Alternate limits and count all swings, including failures to trigger. In **Capture conditions**, automatic shots show the camera readings sampled near the trigger. Those readings can differ from the exact impact frame. Older shots have no recorded limit. A sharper streak alone does not establish more accurate launch measurements.

The iPhone simulator uses synthetic video. Select **Play example swing** to exercise the analyzer and game together. **Next example** repeats the clip. With no local model, choose **Preview controls** (under **…** on the live camera screen) for presets, course data entry and the manual recorder. A clean checkout excludes private weights.

The **…** menu lets you review shots, save and exit, or finish. Open **Sessions** to resume unfinished games, see a scorecard or range summary and watch or export a shot. Live shots keep the original video. Presets and manual launches get a labeled simulated flight movie. See [how to connect a new map and how shots are stored](../docs/GAME-SESSIONS.md).

**Video tracking** — Open **Sessions**, select a practice session, scroll to the shots and tap the play icon. **Tracer** shows the orange ball path and the pale blue clubhead trail. Each trail grows as the video reaches its tracked positions. Rewinding removes later segments. Tap the rewind icon for the full recording, including any visible takeaway. A dashed pale blue segment bridges one or two uncertain frames. Longer gaps stay open. The labels follow the tracked positions. Ball speed is the estimated launch speed of the ball you hit, including foam. Club speed is the estimated speed at the strike. Both values stay fixed while the labels move. Try **Impact** at **1/32×** or use **Frames** in shot details to step through the recording.

For a real 240 fps swing with a reliable launch, tap **Club** in the replay for a close-up that spans the available takeaway, downswing and follow-through. Use **Impact** to jump to the last tracked frame before contact or **Finish** for the last supported frame. Filled positions show an interpolation notice and have no angle. The edge line appears only when the camera sees a consistent moving highlight on the clubhead. Its tilt is relative to screen horizontal, positive when rising to the right. Reflections, perspective and camera roll can change it. For a known club and reliable regulation delivery, the experimental review separately estimates face angle, face-to-path and dynamic loft by inverting a centered collision. An off-center strike can bias all three. The contact point remains unknown. Club delivery also appears near the top of the shot details. Missing model weights or uncertain estimates can leave the trail visible without a speed. All review overlays are computed locally and leave the recording and score unchanged.

### Change clubs between swings

Tap **Club** or the current club. Use the bag icon for **My bag** if you saved one, or open a category to see the full catalog. Tap any club to apply it immediately. **Lofts → 56°** saves the exact **SW 56°** label. The selected tile turns orange and shows a checkmark. Closing the picker without a selection leaves it unchanged. Voice and camera recognition pause while picking. If a shot starts before your tap, the picker explains why the selection could not be applied.

- **Behind** offers the picker in the live footer. Wait for a fresh ball lock after switching. **Ball only** denotes a launch measurement without a scored flight. Foam scoring requires a supported club.
- **Trail and Lead** remember tee height separately for each club and position. Select **Woods → Driver** to restore its height, initially 35 mm. Tap the club again, then **Tee** to set the gap between the mat and ball. Use **Apply** to save a measured height or **On mat** for 0 mm. Wait for **Ready** before swinging. Close Trail supports Driver and 7 iron.
- **Record only** offers an optional club label before recording. It starts blank and remembers the last video choice separately. Use **Clear club** to remove it. A continuous movie has a single label. Check the saved label in **Clips**. Stop and start another take to label a new club.

The label stays with the recording even if the shot has no score. Selecting a club does not replace the measured launch angle, speed or spin with a preset. [See the club picker and tee controls](../examples/ios/README.md#changing-clubs).

Use 240 fps for [driver recovery](../docs/CAPTURE.md#driver-capture). An unscored result can still contain ball speed, angles, an experimental club reading and a video. Open the shot in Sessions for details. Dimple needs usable spin to play a regulation shot. A launch outside the spin model's range can stay unscored.

For a foam practice ball, open **Ball → Ball type** and select **Foam**. Check the mass and diameter. The optional per-install preset in the app container at `Library/Application Support/DefaultPracticeBall.json` uses the same JSON as a saved practice ball (for example `{"material":"EVA","grams":9,"diameterMM":42.6}`). An explicit profile selection takes precedence, including switching back to Regulation.

The detector checks local color contrast automatically. If the game keeps asking you to place a ball, keep the whole ball visible and use a plain contrasting mat. A yellow outline highlights a nearby candidate. Move it inside the square or use **… → Camera setup** to realign. Yellow stripes indicate positions outside the calibrated range or aim limits. Color alone cannot identify the material. For a synthetic trial in the simulator choose **Range → Outdoor iron → Orange foam** or **Yellow foam**, then **Play example swing**. The two clips use the same 9 g foam delivery in different lighting. Keep spare balls outside the square. A ball that blends into the background can still fail to register. See the [color and lighting tests](../docs/COLOR.md).

The [shot library](../docs/SHOTS.md) adds a half-speed 6 iron and a short pitching-wedge chip. In the simulator choose **Range → Outdoor iron → 50% 6 iron** or **PW chip**, then **Play example swing**. These are fixed synthetic videos. The app measures the moving ball. Club, strike location and swing path are simulation inputs only.

## Replay a shot

Use **Sessions → select a session → Course replay** to watch a saved shot on the original 3D map. The orange tracer follows the simulated ball through flight, bounce and roll. Jump to **Landing**, drag the timeline, pause or restart. The same button is in the camera player for shots that reached the game. The app stores the game path with each shot and plays it offline without affecting the round.

Tap **Replay last** between swings, or open **Sessions**, choose a session and tap the play icon beside a shot. The video opens at ⅛ speed just before impact when a launch is available. Tap **Impact** to watch contact again, drag the timeline to inspect a moment or skip back to see the whole recording. Tap **Tracer** to compare with the original footage. **Simulated flight** shows the estimated regulation ball to first landing when a projection is available.

## Brand

The app is named Dimple. Its mark is an orange ball with seven dimples, and the wordmark is set in lowercase.

- **Color** — Warm black `#0F0C0A`, linen text `#F4ECDD` and one orange `#FF8A1F` for the mark, every control and a confirmed ball. Yellow marks a caution, red marks recording and pale blue draws the clubhead trail, so none of them reads as the brand orange. The values live in [Theme.swift](App/Theme.swift) for the native screens and in [interface.css](../course/interface.css) for the bundled course pages.
- **Type** — Headlines and large numbers use Fraunces Soft. Controls and body text use the iPhone system font, so they follow the text size chosen in Settings.
- **Controls** — Controls over the camera or the course are frosted pills that let the scene show through. One orange button on a screen marks the next thing to do.

To regenerate the bundled fonts, wordmark and mark, download the Fraunces, Fraunces Italic and Bricolage Grotesque variable fonts and install `fonttools`, `brotli` and `uharfbuzz`. Then run the generator and redraw the icon.

```sh
python iOS/Tools/brand.py Fraunces.ttf Fraunces-Italic.ttf BricolageGrotesque.ttf
(cd iOS && swift Tools/Icon.swift)
(cd course && npm ci && npm run build && npm run range)
```

The Unity Tour Range screen draws its own controls and still uses its earlier colors.

## Try it

Open `SwingScope.xcodeproj` in Xcode with the iOS 17 or newer SDK. Follow the [Unity setup](#unity-graphics-in-swingscope) for your iPhone or simulator, then run the SwingScope scheme. For clip analysis alone, choose My Mac (Mac Catalyst) and open Recorder.

For manual analysis in the simulator choose **Range → Preview controls → Record swing**. Open the **Outdoor iron** menu. Choose **50% 6 iron**, **PW chip**, a full shot, **Practice swing**, **Dotted drive**, **Foam iron**, **Orange foam**, **Yellow foam** or **Dotted foam**. Leave the default markers in place for a reference run. Press **Lock alignment** and **Run replay**. Inspect **Frames** to step through the track, then **Save** and reopen it from **… → Review shots**. Move the arrow and repeat to see how target choice changes the reported direction. Reset alignment from the example menu.

**Foam at Home** uses the [club-based simulation](../docs/FOAM-PHYSICS.md#club-based-scoring). Select the club before each swing and use 240 fps. A successful estimate can count in the range, pin challenge and course. A missing club selection, short clip, unavailable model or uncertain delivery leaves the shot unscored. The original video and available launch metrics stay in Sessions. The bundled foam examples lack a full club track and demonstrate launch-only behavior. Previous scores and replay files are preserved.

**Automatic spin** tries to match surface rotation across multiple windows of high-speed video. Dots can help. For regulation balls, an inconclusive match uses a [labeled estimate](../examples/ios/automatic-spin.png) from historical launches within the training bounds. A weak track or unsupported launch can leave both fields unavailable. For foam balls, only accepted optical rotation is shown in the foam reading. The regulation simulation derives spin from impact.

## Enable inference

For the archived detector, download [BallNet.bin](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/ballnet-shots-v0.1.0/BallNet.bin) from the [training release](../docs/BALLNET.md), verify its SHA-256 digest and place it in `iOS/Fixtures/` before building. This skips the detector training and export steps. Spin and club delivery require separate exports.

A source checkout without `Fixtures/BallNet.bin` supports capture, playback, alignment and export in collection mode. It withholds estimates. To enable detection, follow the [shot library recipe](../docs/SHOTS.md#reproduce) including its color checkpoint. In that Python environment on macOS, run from the repository root before rebuilding the app.

```sh
python -m pip install 'coremltools==9.0' 'protobuf==5.29.5'
python -m vision.ios_export private/matrix/shots.pt iOS/Fixtures
```

The exporter checks a sample against PyTorch. For spin, train [SpinNet](../docs/MOTION.md) and provide a local launch monitor CSV in the format used by evaluate.py. An optional private `Fixtures/FlightProfile.json` contains the five regulation flight coefficients as a JSON array. For older local setups, the build extracts just these coefficients from `FoamModel.json` using Python 3. Without either file it uses the default coefficients.

```sh
python -m vision.ios_spin private/motion/spin.pt private/shots.csv iOS/Fixtures/SpinModels.json
```

Rebuild after export. Keep local weights and real recordings out of Git. The ten included 240 fps clips are synthetic. Their JSON files supply camera parameters and alignment only. To make another replay, use FFmpeg with libx264 and run `python -m vision.ios_fixture path/to/synthetic.npz private/replay` from the repository root.

## Automatic trajectory detection

For automatic 240 fps shots, install BallNet as described above and add the two [Core ML models](https://github.com/ichen27/golf-launch-monitor-ios/releases/tag/ios-trajectory-v0.1.0) before building. Run from the repository root on macOS.

```sh
URL=https://github.com/ichen27/golf-launch-monitor-ios/releases/download/ios-trajectory-v0.1.0
for model in DenseBall.bin PrecisionNet.bin; do
  curl -fLsS "$URL/$model" -o "iOS/Fixtures/$model"
done
(cd iOS/Fixtures && shasum -a 256 -c ../../examples/trajectory/ios-SHA256SUMS)
```

DenseBall finds candidates in 33 frames around the trigger. PrecisionNet refines the center and diameter before the native tracker estimates launch. Both models run on the phone for regulation and foam balls. The shot details show the detector used for new analyses. Reopening an older missed automatic shot can recover a trace for playback without changing the saved score.

BallNet handles setup, manual clips and 120 fps shots. It also retries an automatic shot when the pair is missing, fails or yields no valid launch. Both paths can return a no-read. See [training, export and validation limits](../docs/TRAJECTORY.md).

## Record a paired shot

1. Place the phone on a stable support behind the ball, with the top edge to the left, on a level hitting surface. Keep the entire setup clear of the swing. Use bright light. Select **Use camera** and grant access. The app requests the rear wide camera at 240 fps or falls back to 120 fps on compatible devices.
2. Tap **Lens / tee**. Measure the lens center above the hitting surface in cm and the gap from the surface to the bottom of the ball in mm. Enter zero for a ball on the mat. Drag the square over the resting ball. In collection mode without detection, center the square on the ball manually.
3. Place the arrow on a visible point on the ground along your intended target line. The aim sensitivity is the direction change for a two-pixel arrow error. It excludes other calibration errors. Lock alignment, then **Record swing**. Stop after one swing or wait for the eight-second limit. Realign after any phone movement.
4. Verify the player code and actual club for each swing, particularly when players share a session. Pair by monitor shot ID. Record the environment, outcome, source of spin and normalization status. Leave unavailable readings blank. Save practice swings, failed tracks and monitor misses so coverage can be evaluated.
5. Use **Export shot** to share the silent movie and metadata. Each recording is stored locally in Documents/SwingScope under a unique ID. The movie is swing.mov. The shot.json file stores setup, requested capture format, initial exposure and ISO, available timestamps, tracking results, reference fields and errors. Use only footage you have permission to collect.

See the [optional camera, spin and flight comparison](../docs/IOS-STUDY.md) for private build settings, native replay and benchmark results.

## Interpretation and tests

The solver uses gravity, field of view and calibrated heights to intersect rays with a level plane. It fits launch speed in mph, elevation and signed direction in degrees (positive right) from detected ball positions, apparent size and sample times. The experimental learned correction is disabled. Manual reference fields remain independent of automatic readings. A weak track, high aim sensitivity or detected tilt change can suppress a reading. Yaw and translation can go unnoticed. Live lens distortion defaults to zero. Sensor readout defaults to zero until measured for this camera and format. Check timing gaps, exposure and device orientation on hardware before using any result.

First build the simulator player as described above. Run from this directory using an installed simulator name. To regenerate project files after changing project.yml, use XcodeGen.

```sh
xcodebuild -project SwingScope.xcodeproj -scheme SwingScope \
  -destination 'platform=iOS Simulator,name=iPhone 18 Pro' \
  -parallel-testing-enabled NO test
```

To check automatic Behind swings against known outcomes, use a dedicated simulator with the matching camera models. Copy each test recording's folder containing `capture.json` and `swing.mov` into the simulator app's `Documents/FullSwings` under its original UUID. Put a `BehindReplay.json` array in `Documents`. Each entry needs an `id` matching a guest recording and an `expected` value of `flight`, `review` (track with no score), `absent` (no supported flight), or `frameGap` (irregular samples near impact). For a review track, optionally add the Boolean `sizeMismatch` to check the ball-size warning. With the experimental pack enabled, set the optional Boolean `confirmedStrike` to check the combined swing, contact and departure decision independently of the launch outcome. Supply `contactSeconds` only for a manually checked impact with four or more visible ball positions. Run `PortraitAnalysisTests/testOptionalBehindReviewReplay` with the same scheme. The test reads those movies without replacing saved results. Keep personal recordings and the manifest out of Git.

Tests cover pose, a moving and stationary ball, dropped observations, video writing and timing, reference validation, replay and the save flow. With the detector installed, the full and partial reference strikes must fall within 3 mph and 1.5 degrees of their rendered values. The practice swing must produce no reading. Additional tests exercise dotted and plain shots, fallback selection, ball dimensions, projection and saved history. Numerical parity tests with weights installed target the evaluation checkpoints. Retraining or changing the flight calibration can change these values. For real validation, compare manual centers and detector tracks on identical paired clips, hold out players and venues, and report coverage alongside errors separately indoors and outdoors.
