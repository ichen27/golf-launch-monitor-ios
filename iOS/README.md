# SwingScope recorder

The app appears on the iPhone as **Dimple**. See [Brand](#brand) for the mark, colors and type.

On **Play**, choose **Range**, **Play a Course**, **Closest to the Pin** or **Shot Lab**. For **Play a Course**, select **Pebble Beach** to open round settings, even while it is the only course. Under [Position](../examples/ios/README.md#choose-a-position), tap a dot to see how to place the phone, then tap **Set up camera**. The diagram shows a right-handed golfer from above.

Dimple remembers the last position you used for play. **Sessions** and the home screen’s resume card show the position saved for each game. Resume keeps that position, the original round settings and the current lie. Start a new game to change positions.

| Position | Phone placement | What the recording supports |
| --- | --- | --- |
| [Behind](../docs/WHOLE-SWING-IOS.md) | Stand the phone upright behind you, in line with your hands. | Full-body replay with automatic joint and shaft overlays and a [motion inspector](../docs/SWING-MOTION.md). Body points are two-dimensional. Small club and ball details can be hard to resolve. |
| [Trail side](#horizontal-setup) | Place the phone behind the ball, right of the target line, with the top edge left. | Standard Trail records video. [Close Trail](../docs/TRAIL-IMPACT.md) uses a separate high mount, short bursts and a Driver or 7 iron. |
| [Lead side](../docs/STRIKE.md) | Mount the phone high across from the player and slightly downrange. | Captures a short sequence around impact. Use a white regulation ball for play, or foam for unscored detection and replay. |

All four camera setups support Range, Course, Closest to the Pin and Shot Lab. A playable regulation shot needs launch and supported spin. [Horizontal delivery](../docs/HORIZONTAL-DELIVERY.md) explains which readings come from the image and which are inferred. Accuracy, trigger reliability and latency still need real-device measurements.

Tap **…** to open the **More** sheet. Choose **Record only** for unscored swings, **Settings** for spoken results and shot delay, or **Arc Lab** for experiments. **Sessions → Clips** opens saved recordings without starting the camera. Older horizontal videos keep their original aspect ratio.

See [horizontal capture exports](#horizontal-capture-exports) for the build settings and [model sources](../vision/models/README.md) for training and export. The standard Trail and Behind foam simulations require a reliable club reading. Lead and close Trail use foam for review only.

[Browse the simulator screenshots](../examples/ios/README.md)

## Your golf profile

Tap the person icon on the home screen, then **Create account**. Choose a display name and a six-digit PIN. Add a photo, short bio, home course and self-reported handicap now or later under **Edit profile**. **Golf bag** lets you select up to 14 clubs for quick access while playing. **Activities** opens your saved sessions, including unfinished rounds. Saved shot counts include examples and no-reads.

These accounts work on this device only. The app starts in Guest on a fresh launch. To return, tap the person icon and choose your name. Sign out before handing over the phone. Names and photos appear on the sign-in screen. There is no online sign-in, cross-device sync or forgotten-PIN recovery. Keep your PIN safe.

Existing recordings and new Guest sessions remain in Guest. Signed-in sessions, shots full-swing clips and saved impact bursts go to that golfer’s [local library](../docs/GAME-SESSIONS.md#what-gets-saved). Diagnostic files, camera settings and experimental model settings remain device-wide. A PIN controls access in the app. It does not encrypt exports or protect device diagnostics.

## Play and Progress

The greeting and handicap come from the current profile. Guest has no assumed name or handicap. Tap the avatar for **Me**, the weekday strip for **Progress**, or **Resume** for the original game and position. The weekly goal is three distinct days. A streak counts consecutive Monday–Sunday weeks with at least one qualifying shot. An unfinished week without a shot preserves the preceding streak until Sunday ends. Dates use the phone’s local calendar.

Choose four, eight or twelve calendar weeks including this week on **Progress**. Tap a club to feature it on **Play**. Averages use that window, with regulation and projected foam carries listed separately. Play highlights the newest flight in orange and shows up to eleven older paths in gray. After five qualifying shots, the consistency line counts carries within five yards of the unrounded mean.

A qualifying shot belongs to the current library, has a known club and a valid captured launch and carry. The summary omits preview sessions, examples, manual or imported launches, mulligans, pending strokes, failed captures and review-only attempts. Counts can be lower than the totals in Me or Sessions. These are model estimates and can include different playing conditions.

**Start challenge** fixes the selected club’s rounded mean as the target. Select the same club and ball in Range. The next ten qualifying Range carries after confirmation count across sessions, even if you leave setup and return later. Aim for eight within five yards of the target. Check progress or end the challenge on **Progress**. Only one challenge per library is active. This practice drill does not establish five-yard measurement accuracy.

## Collect a simulator session

Choose **Shot Lab** for continuous capture without game playback. Use **Behind** for full swings, standard **Trail side** for landscape video or Lead and close Trail for short impact bursts.

1. Switch from **Foam** to **Regulation** before hitting a real ball. Confirm the actual club and the gap under the ball when using a tee. Recheck the lens height and aim after moving the phone.
2. Put the box over the ball. Check the detection, remove the ball and verify the cue clears. Replace it. Tap **Start** and wait for **Ready**.
3. Hit one easy iron and check the new clip and reading. If a swing fails to trigger, tap **Keep last 6s** (the rewind button) immediately while the camera is live. This saves up to six seconds of rolling video, including any available frames before a lock. A manual save never creates a score.
4. In **Sessions**, open the game or Shot Lab session for results. For Lead and close Trail, use **Saved impacts** for automatic bursts or **Clips** for manually kept video. Regulation sessions save all triggered bursts, including no-reads. At 27 MB per burst, 60 attempts can use about 1.6 GB before any manually kept movies.

Keep the reference monitor's shot order, including misses and no-reads. A detected ball, a saved video, a launch estimate and a scored shot are four separate outcomes.

## Check detection before swinging

Select **Foam** at home or **Regulation** for a real ball. New setups share this choice across positions and retain the previous foam measurements. When upgrading from separate settings, a saved Behind foam profile takes precedence over a horizontal Regulation setting until you choose a ball again.

1. Fix the phone in position. Enter the lens height above the mat and the gap under the ball for an adjustable mount. Use the specified mount for close Trail. Move the box onto the hitting area. You can start with an empty mat.
2. Check the blue and red walls. **Mark aim** sets the direction along the mat. Tap a point near you and a second point farther toward the target. Until you set aim, the walls show the default heading for the mount. Keep the Lead camera square to play even after marking the line.
3. Place one ball within the dashed boundary, with the club clear. Watch for a stable detection. Move the ball to another spot in the box. The aim lane should follow the ball, leaving the search area fixed. Remove the ball to check that the cue clears.
4. Wait for a fresh **Ready** after starting. A preview ring confirms visibility only. Check the camera angle, light and contrast if detection fails. A foam check cannot validate real-ball launch or spin.

The floor grid, raised box and walls use camera orientation, lens geometry and a level mat. The dashed boundary is the search area at ball-center height. Ground dots show where nearby image patches look like the mat. They can be confused by shadows, repeated colors and obstacles. This single-camera estimate cannot measure terrain depth. Repeat setup and aim if you move the phone.

After the ball settles, Behind and standard Trail can highlight a visible shaft near the ball. The impact cameras can mark a moving club edge. These cues depend on what the camera sees. They are separate from the ball lock.

For Behind with a regulation ball, **Equipment and help → Impact sound timing** is off by default. Enable it to request microphone access. This option saves only the time of an isolated sound peak relative to the camera trigger. A missing microphone, unavailable camera clock or external microphone leaves video timing active. A nearby sharp sound can disagree with the video and hold a shot for review. Sound alone never triggers a capture.

**Contact timing** in automatic clip review shows the estimated instant in the recording and the signals available for that estimate. The camera needs a clear view of the resting ball before the club passes. The fitted time can differ from the selected analysis frame. A long obstruction or uncertain timing can leave a track available for review without a projected flight or score. The uncertainty reflects fit sensitivity. Only a synchronized reference can establish actual contact accuracy.

For iPhone testing, keep the project's Swift optimization setting at `-O`. With `-Onone`, live scans can exceed the 550 ms freshness limit. Trail displays **Slow scan** for delayed results and records scan times in the capture log.

## Voice and club detection

Tap the waveform in setup or during play to toggle spoken results, club scanning or voice commands. See [Voice and club detection](../docs/DIMPLE-HANDS-FREE.md) for camera coverage, club markings, permissions and offline audio setup.

## Remember camera settings

Tap the equipment summary and confirm your club, ball type and foam mass. **Done** saves the selection. New portrait sessions restore it along with the lens height, guide and per-club tee height. Resuming a saved round keeps its ball profile. An existing installation can supply an initial portrait selection in `Library/Application Support/PortraitSetup.json` before these choices are saved.

## Inspect a full swing

Open **Sessions → Clips → Play swing** on a 240 fps portrait recording. **Tracer** starts on and looks for the golfer and club on the device. Wait a few seconds for the overlays. Tap **Motion** for the frame inspector. Step through samples or use **Contact** where available. Tap the shaft and wrist readout for [measurements and limitations](../docs/SWING-MOTION.md). The [Motion comparison](../docs/PORTRAIT-MOTION-PREDICTION.md) requires the optional ClubDelivery.json export. Review leaves recorded shots and scoring unchanged.

## Shot Lab

Choose **Play → Shot Lab**, then select **Behind**, **Trail side** or **Lead side**. Trail also offers the closer impact mount. Select the club and ball in setup. Frame the hitting area, confirm the target line and start. Shot Lab uses the existing camera and automatic detection without loading a course or waiting for a flight animation.

- **Live** pairs the camera with ball speed, launch angle and direction, carry, total, apex, spin, club speed and smash factor. Tap the arrows on the camera to expand it or return to the readings.
- **Numbers** shows the shot in detail. Carry ends at first landing. Total includes bounce and roll on a simulated level fairway in still air. Offline distance and deviation describe each endpoint relative to the target line. Left and right are from behind the ball looking toward the target.
- **Impact** draws overhead and side views of the club and launch. Scroll down for contact when available, spin axis, backspin and sidespin. Read the source label before interpreting a number. A dash means that the reading is unavailable.

The player chooses the club. Delivery, contact and spin can be inferred. Foam launch and simulated regulation flight are separate. If no reliable flight is available, the dashboard clears the previous reading. Review recordings in **Sessions**. Only accepted shots contribute to carry statistics. A new clip analysis can change the swing readings while the original simulated flight stays fixed. Older projections without a saved stopping point have no total or total deviation.

The separate **More → Arc Lab → Build a shot** experiment is called **Shot Builder**. Its inputs are hypothetical and never create Shot Lab sessions.

## Read your range session

Open **Sessions** and choose a Range session. Each dot on the dispersion map shows where a shot landed (**Carry**) or stopped (**Total**). The centerline represents each shot’s saved aim. Filter by club to compare median carry and the width of the group at the selected endpoint. Tap a dot or shot row to open **Impact** and **Data**.

Look under **Recordings without a shot** for clips that have no matching shot record. With two or more carry estimates, tap or drag across **Carry by shot** to inspect distances in order. A cross marks an unscored attempt. The average uses counted shots with a carry estimate.

## Unity graphics in SwingScope

> **Deprecated for simulator previews** — older WebGL-only SwingScope builds and installations with an outdated Unity player. The same app icon can open different builds on different simulators. Verify the installed player before capturing gameplay.

Build the **SwingScope** scheme to use the Unity courses in the same app as the camera and session library. The standalone Unity player has its own menus and simulated shots. Installing it separately does not update SwingScope.

From the repository root, use Xcode with the iOS SDK and a licensed Unity 6000.3.12f1 editor with iOS Build Support.

```sh
# Set UNITY_EDITOR to the .app path if installed outside Unity Hub.
bash iOS/Tools/build-golf.sh ios
open iOS/SwingScope.xcodeproj
```

The [shared engine build](../docs/ENGINE.md#rebuild-and-verify) packages the JavaScriptCore code for native shots and Unity practice. Use the matching player export for this checkout. Select your signing team and run SwingScope on an iPhone. The build embeds the signed Unity framework and matching course data from `Unity/Builds/Player`. Rerun the script after changing the Unity scenes or scripts. For another build location, set the Xcode build setting `GOLF_PLAYER_DIR` to a directory containing both `UnityFramework.framework` and `Data`. Use matching bundles, including both scenes and the SwingScope display bridge. The older standalone 0.6.0 export lacks the bridge.

For Apple silicon simulator testing, run `bash iOS/Tools/build-golf.sh sim` before the first build and whenever Unity sources change or the export’s origin is uncertain. Then build and install the SwingScope scheme on the intended simulator. The build uses `Unity/Builds/SimulatorPlayer` or the `GOLF_SIMULATOR_DIR` build setting. Pass `-openShotLab` as an Xcode launch argument for a camera-free startup check. Run `RecorderTests/testEmbeddedDisplay` to check the transition from Tour Range to Shot Builder and the three rendered games. Both iPhone and simulator builds require a Unity export for their platform. The build stops with the appropriate export command if the framework or scene data is missing. If the game is unavailable during live play, use **… → Change setup** to retry. Mac Catalyst supports the clip recorder and session archive. Only standalone browser demos use WebGL.

- **Range, Closest to the Pin and Play a Course** support both game cameras and preserve saved rounds. After camera setup, the embedded Unity player draws the terrain, shot and overhead view. Open **Sessions → Course replay** to draw a previously saved trajectory.
- **More → Arc Lab → Build a shot** opens Shot Builder on the Unity practice field. Choose **Physics Lab** for [offline experiments](../docs/ENGINE.md) and shot export. Launch with `-openShotLab -openEngine` to check the bundled lab.
- **More → Arc Lab → Watch in 3D** opens the five-target Tour Range when the Unity player is available. Use **Done** to leave. Both lab activities keep experiments out of game scores and session history.

### Earlier simulator captures

[Home](../examples/ios/unity/unified-home.jpg) · [Tour Range](../examples/ios/unity/tour-practice.jpg) · [Range](../examples/ios/unity/range-tee.jpg) · [Pin challenge](../examples/ios/unity/closest-tee.jpg) · [Pebble Beach](../examples/ios/unity/course-tee.jpg) · [Shot Builder](../examples/ios/unity/lab-preview.jpg) · [Simulated flight](../examples/ios/unity/lab-flight.jpg)

The Unity export, compiled frameworks, local inference weights and device signing assets stay out of Git. The editable renderer lives in [Unity](../Unity), and the integration contract is in [Game sessions](../docs/GAME-SESSIONS.md#shared-display). [Course and asset credits](../docs/TOUR-RANGE.md#third-party-assets) apply.

## Play a swing

These steps cover **Behind**. For **Trail side**, use the [landscape instructions](#horizontal-setup).

1. On **Play**, choose a game and tap **Behind** under **Position**. **Range** offers shot delay. **Closest to the Pin** adds a flag distance. **Play a Course → Pebble Beach** offers a hole preview, Front 9, Back 9 or All 18, mulligan rules, wind and altitude. Tap **Set up camera**. Backing out before starting leaves history unchanged.
2. Fix the phone upright with the rear camera looking downrange. Tap the equipment summary to check club, ball, lens height and tee height. Frame both shoes and the raised club. Drag the box onto the mat, drag a corner to resize it or tap to reposition. An empty box is fine. Use **Mark aim** and tap the floor near you, then farther toward the target, to override the default camera direction.
3. Tap **Start Range**, **Start challenge** or **Start round**. Place one ball in the box and wait for **Ready to swing**. **Auto** switches from the camera to the game when the tracker and game are ready. Tap **Camera** or **Game** to hold that view until you select **Auto** again.
4. Use the club menu between swings. The grid button opens **Views** for **Map**, **Impact**, **Data** or **Replay** when available. Scoring pauses during inspection. Wait for a fresh Ready cue on return. **Play now** skips the current playback delay.
5. Use **… → Change setup** to adjust framing, **Save and exit** to resume later, or **End session** to finish. **Sessions** groups games under **In progress** and **Finished**. Resume an unfinished game to recheck the camera with the saved round and ball profile.

### Aim between shots

Tap the small map or choose **Views → Map**. In **Range**, tap the expanded map to set aim within ±8°. In **Closest to the Pin**, tap a numbered green to change flags. Only first landings on the selected green qualify for its best distance.

On a course, tap or drag a point on the map to see the distance from ball to point and from point to pin. The header shows the direct distance to the pin. Drag the 3D scene to look around. **Aim here** saves the new virtual direction. **Cancel** on the map or **Recenter** in 3D restores the previous view. Resolve the last shot before aiming again. The camera’s physical alignment stays fixed.

The [portrait bundle](../docs/PORTRAIT-TRAINING.md) is required for live scoring. Without it the camera still saves manual video. The simulator can exercise the upright flow with a provisioned synthetic clip. The `-exampleRecorder` launch argument selects the older movie-based test fixtures on the simulator only.

### Horizontal setup

For **Lead side**, follow the [high-angle setup](../docs/STRIKE.md). For **Trail side → Use the closer impact mount**, select Driver or 7 iron and follow the [close Trail guide](../docs/TRAIL-IMPACT.md). Close Trail needs the [TRAIL_FIT calibration](#horizontal-capture-exports) for spin and scored flight. Both mounts save regulation bursts before sending a playable shot to the game. Retry failed saves before swinging again. Use **Review** between shots or **Sessions → Saved impacts** for the original frames. Foam review leaves game scores unchanged.

For standard Trail video, choose **Trail side → Set up camera**. The following steps use that setup.

Select **Trail side → Placement guide** to compare **Reference** and **Closer · Trial**. The diagram shows the lens position for right-handed play, looking downrange. The reference is 1.77 m behind the ball and 57 cm right of the target line. The trial is 1.65 m behind and 60 cm right. Both use an 89 cm lens height. Use your measured height and recheck aim after every move. The guide does not set calibration or change the estimator. The [matched simulation](../docs/HORIZONTAL-VIEWS.md) found a larger image but fewer usable club tracks at the closer mount.

Keep the stand in your own bay, clear of the golfer, shot path and divider. Switch to **Behind** if the stand would obstruct another player.

1. **Camera** — Allow camera access. Put the phone on a steady stand clear of the swing and ball path. Turn the top edge left. Frame the mat and early flight. Tap **Lens height**, enter the measured height from the mat to the center of the rear lens in whole centimeters (10–160), then tap **Set height**.
2. **Zone** — Tap the hitting spot or drag the box over it. Leave room clear of yellow stripes. The pale dots assume level ground. Switch between **Regulation** and **Foam**. Tap the club and ball summary and open **Ball settings** for foam measurements or spin options. **Lens / tee** includes tee height and optional exposure settings.
3. Tap **Mark aim** and choose **Mat edge** for a line parallel to play or **Screen edge** for a level line perpendicular to play. For a screen, tap the left and right ends of the physical bottom edge below the horizon. Use **Fit bright screen to dark floor** only with good contrast. For a mat, tap two points more than 0.4 m apart on a straight mat edge parallel to the target line. Tap the near point first, then the far point toward the target. Drag either point or fine-tune point 2 with the arrows. The walls and dashed center line preview the direction in the box. Tap **Start** for your activity. Place one ball in the clear part of the box and wait for **Ready · swing now**. The app records automatically using the detected ball position and the two fixed mat points. Regulation shots require launch and spin. Foam shots require launch angles and a reliable club estimate.
4. **Shot delay** — In setup or in the round menu (…), choose Instant (default), 3, 5, 10, 15 or 20 seconds. The app remembers the choice across games. Time starts once the automatic shot and game state are saved. Tap **Play now** to skip this wait once. A no-read, manual preview, saved replay or Shot Lab shot has no countdown.
5. On the range or pin challenge, put the next ball anywhere in the usable part of the box. While the app looks for the ball, the game fades behind the live camera. The game returns to full view at **Ready**. Tap the camera button to inspect placement again. On the course, accept the result to move to the next lie or take a mulligan. Use **… → Camera setup** if the phone or hitting spot moves. Recheck alignment after any change in camera orientation, even if the app does not warn you.

**Row timing** — In **Zone → Lens / tee**, keep the stand fixed. Slide one straight vertical edge sideways across a plain contrasting background several times in both directions for six seconds. Keep the edge angle constant. The experimental measurement uses the change in row skew with velocity. If the sweep fails, the previous setting stays in place. Repeat to check consistency. Changing the edge angle with the direction of motion can mimic a scan. Use **Clear timing correction** to switch off the correction.

**Ball outline** — Enter the tee height first. Hold a white regulation ball still in the zone at 1080p. **Measure ball outline** applies a lens height from three recent previews. Compare it with the ruler measurement before starting. Occlusion, a soft edge or clipped highlights can bias this estimate.

**Marked ball** — In **Ball settings**, enable **Marked ball · optical spin only** for a white regulation ball with irregular dark dots. Use bright light and 1080p at 240 fps. A shot without enough consistent optical evidence stays in history with launch data when available. It does not score. With this option off, regulation spin can use [club delivery](../docs/HORIZONTAL-DELIVERY.md) or a historical launch estimate. See the [measurement and simulation checks](../docs/PHONE-ACCURACY.md).

**Tee height** is the clearance under the ball. Use zero on the ground. In **Lens / tee**, choose **Mark ball on mat** with the ball directly on the hitting surface. Tee it up at the same spot, then tap **Use estimate** and check the millimeters. Even a small movement toward or away from the lens can look like a change in height. The stepper accepts a measured value. Use **Reset to ground** before returning to the mat. Selecting a club does not change this setting.

### Legacy capture and recovery

Wait for **Ready · swing now** before each swing. During automatic play Dimple watches for ball departure and checks for a brief burst of motion around the most recent confirmed position. A short obstruction can trigger an extra video. Only a valid flight can advance the game. The first playable result ends the turn. Wait for Ready again before the next intended shot.

**Miss logging is automatic.** While the live camera is watching, Dimple saves a small grayscale timeline of the selected zone, even before Ready. Sudden motion, a rejected impact or loss of ball lock can also save a short silent full-frame video for investigation. Normal captures that produce no launch stay in shot history with their analysis result. Diagnostic events never affect scoring. Logging stops when the watch ends, including pauses for menus and playback.

**Keep last 6s** is an optional shortcut to put up to six seconds of silent video in **Review shots**. It has no effect on automatic logging or your lie.

Automatic shot clips use up to two seconds around the event. Saving starts immediately while analysis runs in order. With three analyses outstanding, further clips are saved for review only. Two review writes may be active at once. If both are busy and the analysis queue is full, an automatic capture pauses with an error. Resume through camera setup.

**Sound assist** in **Zone → Lens / tee → Automatic capture** starts off and asks for microphone access when enabled. A sharp sound can support weaker tee movement. Nearby bays may cause extra clips. Sound alone cannot trigger a recording. No audio is written to disk. A permission denial leaves visual capture available.

**Local storage** is in **Files → On My iPhone → Dimple**. The **Dimple Diagnostics** folder rotates old zone images and possible-miss clips independently, with budgets of 768 MiB and 512 MiB. The event index **Dimple-capture.jsonl** rotates at about 8 MB and keeps one previous file. Videos may show people around the mat. Keep these files private. See [what is saved and how to investigate a miss](../docs/CAPTURE.md).

**Exposure limit** controls how long the camera gathers light for each frame. Start with **Auto** (the default), then try **2 ms** for a shorter streak or **1 ms** in bright light. The iPhone still adjusts ISO and can expose for less than the selected limit. The app remembers your choice. Check the live exposure and ISO after the preview settles. If the ball looks dark or noisy, add light or return to Auto. Changing the limit leaves the frame rate and row readout calibration alone. Open **Lens / tee** to change this setting.

For a comparison, keep the lighting, ball, club and camera position fixed. Alternate limits and count all swings, including failures to trigger. In **Capture conditions**, automatic shots show the camera readings sampled near the trigger. Those readings can differ from the exact impact frame. Older shots have no recorded limit. A sharper streak alone does not establish more accurate launch measurements.

The iPhone simulator uses synthetic video. Select **Play example swing** to exercise the analyzer and game together. **Next example** repeats the clip. With no local model, choose **Preview controls** (under **…** on the live camera screen) for presets, course data entry and the manual recorder. A clean checkout excludes private weights.

The **…** menu lets you review shots, save and exit, or finish. Open **Sessions** to resume unfinished games, see a scorecard or range summary and watch or export a shot. Live shots keep the original video. Presets and manual launches get a labeled simulated flight movie. See [how to connect a new map and how shots are stored](../docs/GAME-SESSIONS.md).

## Video tracking

Open **Sessions**, select a practice session, scroll to the shots and tap the play icon. **Tracer** shows the orange ball path and the pale blue clubhead trail. Each trail grows as the video reaches its tracked positions. Rewinding removes later segments. Tap the rewind icon for the full recording, including any visible takeaway. On standard Trail at 240 fps, a white line marks the shaft next to a tracked head when at least three consecutive frames agree on its motion. A dashed pale blue segment bridges one or two uncertain frames. Longer gaps stay open. The labels follow the tracked positions. Ball speed is the estimated launch speed of the ball you hit, including foam. Club speed is the estimated speed at the strike. Both values stay fixed while the labels move. Try **Impact** at **1/32×** or use **Frames** in shot details to step through the recording.

For Lead and close Trail, use **Review frames** after capture or **Sessions → Saved impacts** later. Step through the burst. Orange follows the ball, blue follows the clubhead and a white segment marks a visible shaft. A kept movie without timing or a burst with only one sighting may have no usable path. Tracers show camera observations in the video plane. They do not reconstruct the club in 3D or change a score.

For vertical swings, use **Sessions → Clips → Play swing**, **Replay swing** in the analysis, or the session play button. **Tracer** shows a violet backswing, pale blue approach and follow-through, and orange ball flight. Mint points follow visible joints and a yellow line follows the shaft. Tap **Swing** for the takeaway, **Impact** for slow playback near contact, or **Face** to pause at the estimated strike. A white line tracks the visible rim when adjacent frames agree. The short orange bar at address projects the estimated face angle using the saved camera pose. These are different quantities. Moving labels keep the estimated launch and strike speeds fixed. **Close-up** magnifies both tracks together. The trail stops when the tracker loses the head. Club delivery estimates never generate positions. The player rechecks older v2 estimates in memory when the current detector is available. A partial recording can still show body points or a timed clubhead approach. Missing observations stay blank. Use **Analyze swing** or **Choose impact frame** to retry. Sharing the original movie keeps it free of overlays.

### Read an impact diagram

Select a shot in **Sessions** or use **Views → Impact** during play. The target points up in the top view and right in the side view. Orange shows the ball launch, dashed blue shows club travel and dotted violet shows the direction perpendicular to the clubface. Spin loft is the 3D angle between club travel and that face direction. Smash factor is ball speed divided by club speed.

**Data** separates the saved game flight from available camera estimates, including foam launch. A dash means a value is unavailable. Club delivery, strike position and spin can be inferred. The face diagram shows estimated contact when available. Reanalyzing a clip preserves the score.

The [7 iron](../examples/ios/impact/7-iron.png) and [driver](../examples/ios/impact/driver.png) screenshots show the native [ImpactDiagram](App/ImpactDiagram.swift) with illustrative inputs. For regulation clips, [clubhead review](../docs/PORTRAIT-CLUB.md) explains the tracking evidence and validation limits.

For a landscape 240 fps swing with a reliable launch, tap **Club** in the replay for a close-up that spans the available takeaway, downswing and follow-through. Use **Impact** to jump to the last tracked frame before contact or **Finish** for the last supported frame. Filled positions show an interpolation notice and have no angle. The edge line appears only when the camera sees a consistent moving highlight on the clubhead. Its tilt is relative to screen horizontal, positive when rising to the right. Reflections, perspective and camera roll can change it. Review shows the saved [horizontal delivery](../docs/HORIZONTAL-DELIVERY.md) when available. A clear track may support contact on one or both face axes. For older recordings without saved delivery, review may estimate face angle, face-to-path and dynamic loft assuming centered contact. Off-center strikes can bias those estimates. Club delivery also appears near the top of the shot details. Missing model weights or uncertain estimates can leave the trail visible without a speed. All review overlays are computed locally and leave the recording and score unchanged.

### Horizontal camera and examples

In the horizontal camera setup, tap **Club** or the selected club. Tap **Irons** to see 2–9 in two rows. Tap an iron to apply the label and close the grid. For a 56° sand wedge, choose **Wedge loft → SW 56°**. Reopening the grid starts in the selected club’s group. During automatic play the same picker is available at the lower left while placing the ball or waiting to swing. It remembers your last choice across sessions. Use **Clear club** to leave the label blank. The label is saved with each new recording, including a no-read. The club's static loft does not override measured launch angle, speed or spin.

For a driver, choose **Woods → Driver**. Measure the gap from the mat to the bottom of the ball in millimeters, then tap **Apply**. For a ball resting directly on the mat, tap **Ball on mat · 0 mm**. The live button shows the current gap. Check this each time you set up the camera, even when the club is remembered. To change the gap, select Driver again. When switching away from a raised tee, confirm the new gap or return to the mat. Wait for **Ready** after any change.

Use 240 fps for [driver recovery](../docs/CAPTURE.md#driver-capture). An unscored result can still contain ball speed, angles, club estimates and a video. Open the shot in Sessions for details. Dimple needs usable spin to play a regulation shot. A launch outside the spin model's range can stay unscored.

For a foam practice ball, open **Ball → Ball type** and select **Foam**. Check the mass and diameter. The optional per-install preset in the app container at `Library/Application Support/DefaultPracticeBall.json` uses the same JSON as a saved practice ball (for example `{"material":"EVA","grams":9,"diameterMM":42.6}`). An explicit profile selection takes precedence, including switching back to Regulation.

The detector checks local color contrast automatically. If the game keeps asking you to place a ball, keep the whole ball visible and use a plain contrasting mat. A yellow outline highlights a nearby candidate. Move it inside the box or use **… → Camera setup** to realign. Yellow stripes indicate positions outside the calibrated range or aim limits. Color alone cannot identify the material. For a synthetic trial in the simulator choose **Range → Outdoor iron → Orange foam** or **Yellow foam**, then **Play example swing**. The two clips use the same 9 g foam delivery in different lighting. Keep spare balls outside the box. A ball that blends into the background can still fail to register. See the [color and lighting tests](../docs/COLOR.md).

The [shot library](../docs/SHOTS.md) adds a half-speed 6 iron and a short pitching-wedge chip. In the simulator choose **Range → Outdoor iron → 50% 6 iron** or **PW chip**, then **Play example swing**. These are fixed synthetic videos. The app measures the moving ball. Club, strike location and swing path are simulation inputs only.

## Replay a shot

Use **Sessions → select a session → Course replay** to watch a saved shot on the original 3D map. The orange tracer follows the simulated ball through flight, bounce and roll. Jump to **Landing**, drag the timeline, pause or restart. The same button is in the camera player for shots that reached the game. The app stores the game path with each shot and plays it offline without affecting the round.

Tap **Views → Replay** between swings, or open **Sessions**, choose a session and tap the play icon beside a shot. The video opens at ⅛ speed just before impact when a launch is available. Tap **Impact** to watch contact again, drag the timeline to inspect a moment or skip back to see the whole recording. Tap **Tracer** to compare with the original footage. **Simulated flight** shows the estimated regulation ball to first landing when a projection is available.

## Brand

The app is named Dimple. Its mark is an orange ball with seven dimples, and the wordmark is set in lowercase.

The portrait interface uses a wide course photograph, charcoal surfaces, near-white system type and orange selection accents. Primary buttons use dark text on white. Green signals **Ready to swing**. During play, status and club controls sit below the camera or course. See [Theme.swift](App/Theme.swift) and [interface.css](../course/interface.css).

To regenerate the bundled fonts, wordmark and mark, download the Fraunces, Fraunces Italic and Bricolage Grotesque variable fonts and install `fonttools`, `brotli` and `uharfbuzz`. Then run the generator and redraw the icon.

```sh
python iOS/Tools/brand.py Fraunces.ttf Fraunces-Italic.ttf BricolageGrotesque.ttf
(cd iOS && swift Tools/Icon.swift)
(cd course && npm ci && npm run build && npm run range)
```

The Unity Tour Range screen draws its own controls and still uses its earlier colors.

## Try it

Open `SwingScope.xcodeproj` in Xcode with the iOS 17 or newer SDK. Follow the [Unity setup](#unity-graphics-in-swingscope) for your iPhone or simulator, then run the SwingScope scheme. For clip analysis alone, choose My Mac (Mac Catalyst) and open Recorder.

For the earlier manual analysis flow, launch the simulator with `-exampleRecorder` and choose **Range → Preview controls → Record swing**. Open the **Outdoor iron** menu. Choose **50% 6 iron**, **PW chip**, a full shot, **Practice swing**, **Dotted drive**, **Foam iron**, **Orange foam**, **Yellow foam** or **Dotted foam**. Leave the default markers in place for a reference run. Press **Lock alignment** and **Run replay**. Inspect **Frames** to step through the track, then **Save** and reopen it from **… → Review shots**. Move the arrow and repeat to see how target choice changes the reported direction. Reset alignment from the example menu.

**Foam at Home** uses the [club-based simulation](../docs/FOAM-PHYSICS.md#club-based-scoring). Select the club before each swing and use 240 fps. A successful estimate can count in the range, pin challenge and course. A missing club selection, short clip, unavailable model or uncertain delivery leaves the shot unscored. The original video and available launch metrics stay in Sessions. The bundled foam examples lack a full club track and demonstrate launch-only behavior. Previous scores and replay files are preserved.

**Automatic spin** tries to match surface rotation across multiple windows of high-speed video. Dots can help. Standard Trail can estimate regulation spin from a supported 240 fps club track and launch. A [historical launch estimate](../examples/ios/automatic-spin.png) remains available within its training bounds when the club fit is unavailable. A weak track or unsupported launch can leave spin unavailable. For foam balls, only accepted optical rotation is shown in the foam reading. The regulation simulation derives spin from impact.

## Enable inference

### Shared impact comparison

To compare the [shared impact model](../docs/SHARED-IMPACT.md) with the recorded shot, set `DIMPLE_SHARED_IMPACT` to the absolute path of the trained `SharedImpact.json` in the target's Xcode build settings. Use the `confidence` training recipe for version 2. Its per-field weights reduce adjustments to well-supported club readings. Older version 1 exports ignore the weights. Keep the existing camera exports. New regulation shots with a supported launch can show **Compare impact estimates** under **Impact** and **Data**. The camera supplies the score in a comparison build. To enable the [seven-iron flight path](../docs/IRON-FLIGHT.md), also supply the checked earlier-day `IronCalibration.json` through `DIMPLE_IRON_CALIBRATION`. An eligible shot shows **Shared model · Used for flight**. Without this setting the build removes the shared weights and saves only the available evidence. The [reference validation tool](../docs/SHARED-VALIDATION.md) runs offline.

### Horizontal capture exports

Set absolute paths as Xcode build settings. A checkout without private exports still builds. The build log lists the selected files. Rebuilding with the settings removed clears the corresponding bundled models.

| Setting | Assets and behavior |
| --- | --- |
| `DIMPLE_HORIZONTAL_DIR` | Standard Trail pack. Requires `BallNet.bin`, `DenseBall.bin`, `PrecisionNet.bin`, `SpinModels.json` v1 and `Delivery.bin`. `CLUB_MODEL_DIR` can supply the last file separately. The first four replace the corresponding local fixture exports in the build only. |
| `CLUB_MODEL_DIR` | Directory containing `Delivery.bin`. Works on its own with the existing detector setup. The on-device path remains `Experimental/Delivery.bin` so club review and foam scoring can share it. |
| `TRAIL_FIT` | Close Trail calibration JSON file, version 2. Separate from ordinary Trail. |
| `STRIKE_FIT` | Lead calibration JSON file, version 1. Can be used without neural refinements. |
| `STRIKE_NETWORK_DIR` | Lead refinements. Requires `STRIKE_FIT` and v1 `ball.json`, `club.json` and `optical.json`. Optional `approach.json` requires both `launch.json` and `spin.json`. |

Without a pack, the existing `iOS/Fixtures` detector and spin exports remain available. BallNet can stand alone. DenseBall and PrecisionNet must be supplied together with BallNet. The legacy `SWINGSCOPE_EXPERIMENTS=YES` still selects `private/club-lab/Delivery.bin` when no directory is supplied. Explicit `NO` disables standalone `CLUB_MODEL_DIR` with a warning. The full pack is independent of this flag. Study assets still require both `DIMPLE_STUDY=YES` and `SWINGSCOPE_EXPERIMENTS=YES`.

The build checks the repository exporters’ Core ML header signatures and JSON versions, dimensions and weights using Python 3. It copies only known files from the selected locations. Verify exported models on Apple hardware for compilation, numerical parity and camera accuracy. Keep private exports and training data outside Git.

### Standard Trail detector setup

For the archived detector, download [BallNet.bin](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/ballnet-shots-v0.1.0/BallNet.bin) from the [training release](../docs/BALLNET.md), verify its SHA-256 digest and place it in `iOS/Fixtures/` before building. This skips the detector training and export steps. Spin and club delivery require separate exports.

Without a bundled BallNet, standard Trail retains capture, playback, alignment and export in collection mode. The Lead and close Trail trackers run independently. To enable detection, follow the [shot library recipe](../docs/SHOTS.md#reproduce) including its color checkpoint. In that Python environment on macOS, run from the repository root before rebuilding the app.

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

These steps use **Trail side**. See [portrait recording](../docs/WHOLE-SWING-IOS.md) for **Behind**.

1. Place the phone on a stable support behind the ball, with the top edge to the left, on a level hitting surface. Keep the entire setup clear of the swing. Use bright light. Select **Use camera** and grant access. The app requests the rear wide camera at 240 fps or falls back to 120 fps on compatible devices.
2. Tap **Lens / tee**. Measure the lens center above the hitting surface in cm and the gap from the surface to the bottom of the ball in mm. Enter zero for a ball on the mat. Drag the box over the resting ball. In collection mode without detection, center the box on the ball manually.
3. Place the arrow on a visible point on the ground along your intended target line. The aim sensitivity is the direction change for a two-pixel arrow error. It excludes other calibration errors. Lock alignment, then **Record swing**. Stop after one swing or wait for the eight-second limit. Realign after any phone movement.
4. Verify the player code and actual club for each swing, particularly when players share a session. Pair by monitor shot ID. Record the environment, outcome, source of spin and normalization status. Leave unavailable readings blank. Save practice swings, failed tracks and monitor misses so coverage can be evaluated.
5. Use **Export shot** to share the silent movie and metadata. Each recording is stored locally in Documents/SwingScope under a unique ID. The movie is swing.mov. The shot.json file stores setup, requested capture format, initial exposure and ISO, available timestamps, tracking results, reference fields and errors. Use only footage you have permission to collect.

See the [optional camera, spin and flight comparison](../docs/IOS-STUDY.md) for private build settings, native replay and benchmark results.

## Interpretation and tests

The solver uses gravity, field of view and entered heights to intersect rays with a level plane. It fits launch speed in mph, elevation and signed direction in degrees (positive right) from detected ball positions, apparent size and sample times. The experimental learned correction is disabled. Manual reference fields remain independent of automatic readings. A weak track, high aim sensitivity or detected tilt change can suppress a reading. Yaw and translation can go unnoticed. Live lens distortion defaults to zero. Sensor readout defaults to zero until measured for this camera and format. Check timing gaps, exposure and device orientation on hardware before using any result.

First build the simulator player as described above. Run from this directory using an installed simulator name. To regenerate project files after changing project.yml, use XcodeGen.

```sh
xcodebuild -project SwingScope.xcodeproj -scheme SwingScope \
  -destination 'platform=iOS Simulator,name=iPhone 18 Pro' \
  -parallel-testing-enabled NO test
```

Tests cover pose, a moving and stationary ball, dropped observations, video writing and timing, reference validation, replay and the save flow. With the detector installed, the full and partial reference strikes must fall within 3 mph and 1.5 degrees of their rendered values. The practice swing must produce no reading. Additional tests exercise dotted and plain shots, fallback selection, ball dimensions, projection and saved history. Numerical parity tests with weights installed target the evaluation checkpoints. Retraining or changing the flight calibration can change these values. For real validation, compare manual centers and detector tracks on identical paired clips, hold out players and venues, and report coverage alongside errors separately indoors and outdoors.
