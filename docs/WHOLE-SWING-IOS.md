# Portrait setup and swing recording

Build the SwingScope scheme with the [iOS instructions](../iOS/README.md) and matching private player and model inputs. On **Play**, choose **Range**, **Play a Course** or **Closest to the Pin**. Under **Position**, tap **Behind**, check the game settings and tap **Set up camera**. The rear preview opens directly. The back arrow leaves setup without starting a round.

## Continuous recording for field tests

1. Choose **Play → … → Record only**. Stand the phone upright. Confirm the ball type and rear camera height in feet, frame the hitting zone and tap **Align target**. Mark two points along a straight line parallel to the target, near point first. This works on an empty mat without a detection model.
2. Tap **Start recording** once. Check that the red border appears and the elapsed time and frame count advance. Swing as many times as you like. The camera saves everything between swings, including practice swings, setup motions and missed detections. There is no game, scoring, automatic trimming or ten-second limit.
3. Leave Dimple open. Tap **Stop recording** and wait for **Saved in Clips**. Open **Sessions → Clips** to play or share the movie and camera data. Start a new take if the phone moves. **… → Record 10 s** remains a separate timed option in Camera setup.

Budget about 540 MB/min at 240 fps or 270 MB/min at 120 fps. Actual file size varies. The screen stays awake while recording. Moving to the background, low storage or a sustained camera stall stops capture and the app tries to finish the partial movie. A write failure or force quit can still lose footage. Verify a short pilot take before a long session.

Each take lives in **Files → On My iPhone → Dimple → FullSwings → unique ID** as a silent H.264 `swing.mov` and `capture.json`. Keep both files together. For offline splitting, use the movie’s frame presentation timestamps. The sidecar stores the start request time, initial camera and ball settings, orientation, zone, floor line and precise lens height. The initial club and tee settings are defaults, not per-swing labels. Record club changes and reference times separately.

`continuous.timing` summarizes accepted frames, elapsed seconds and intervals longer than 1.5 nominal frame periods. Check `interrupted`, `mountChanged` and `continuous.stopReason`. Missing timing means finalization was unconfirmed. A continuous take has no detected impact or single-swing frame array.

## Placement and calibration

Measure your actual setup. Keep the stand outside the swing and ball path.

- **Portrait**. Place the rear camera beside the golfer’s trail arm, looking toward the target. Measure 2.5 m back from the ball along the shot line, then move 48 cm toward the feet, approximately on the hand line. Set the lens 90 cm above the ground, aimed parallel to the target line. Start level in **Two marks**. In **Hitting zone**, tilt up to bring the shoes and ball lower in the image. The original 3° downward setup is still available. See the [framing comparison](PORTRAIT-ACCURACY.md#framing-tradeoff). Stand the phone upright, charging port down. Check that you see a side profile, with the ball to the right of the player. These dimensions assume a right-handed golfer.
- **Historical recordings**. Recordings keep their original aspect ratio. Saved games reopen with their original camera. Choose [Trail side](../iOS/README.md#horizontal-setup) for the angled rear camera in any new game.
- **Equipment**. Tap the summary below the camera. Select your club and **Regulation** or **Foam**. For foam, expand the profile to verify material, mass and diameter. Measure lens height from the mat to the lens center and tee height from the mat to the bottom of the ball. Use 0 mm for a ball on the mat. The app remembers approved equipment, including tee height by club. A resumed round retains its ball profile.
- **Timing**. For an optional check, open **Equipment → Help → Camera and timing → Timing**. Keep the phone fixed and slide a rigid, high-contrast horizontal edge up and down through the middle of the frame for six seconds.

## Automatic portrait sessions

The [portrait models](PORTRAIT-TRAINING.md) enable automatic capture. Use 1080p at 240 fps. Without the models, **Record 10 s** saves manual footage.

1. In **Hitting zone**, use the faint outline to frame both shoes and the raised club. **Low guide** places the feet lower in the image. Choose **Level guide** under Alignment for more space below them. The orange ring marks the square’s center. Drag inside the square to move it, drag a corner to resize or tap the mat to reposition. **Reset square and aim** restores the suggested area and clears floor marks.
2. Follow the center arrows between the blue and amber walls. **Camera direction** assumes the rear lens points along the shot line. If the phone angles inward, choose **Mark aim** in Equipment. Tap two points on a straight floor line parallel to the target, near point first and far point 1–2 m ahead. This correction applies across the square. Repeat it after moving the phone.
3. Tap **Start Range**, **Start challenge** or **Start round**. The square can be empty or already contain one ball. Use white for Regulation. Foam samples each ball’s color automatically. Keep spare balls outside the square. Wait for **Ready to swing** before each shot.
4. During play, the guides are read-only. Change club or tee height from the club menu. A height change in **Two marks** pauses play for new marks. Use **… → Change setup** to adjust the camera, **Save and exit** to keep a game open, or **End session** to finish.

### During play

**Auto** shows the camera while searching and the game once a ball is stable and the game is ready. If the tracker loses the ball, Ready clears immediately. Auto holds the scene for half a second before returning to the camera. A confirmed swing stays on Game through analysis, playback delay and flight. Tap **Camera** or **Game** to pin a view. Choose **Auto** to restore switching. Optional spoken cues are under **More → Settings → Speak shot results**.

Between swings, open the small map or **Views → Map**. On a course, drag the point to preview both distances and select **Aim here** to commit. Drag the 3D scene to look around. **Recenter** returns to your saved aim. See [aiming by game](../iOS/README.md#aim-between-shots). Resolve any pending course shot before the next swing.

An automatic clip typically includes two seconds before impact and 1.3 seconds after. Only automatic readings requested by the game can score. A swing during playback may save video only. **No read · Hit again** leaves the same lie. A save failure can leave no playable movie.

**Views** opens **Impact**, **Data** or **Replay** for the latest available shot. Scoring pauses while inspecting the map or a shot. Wait for Ready again after closing it. In **Sessions**, filter the Range dispersion map by club, choose **Carry** for first landing or **Total** for final position and tap a point to inspect the swing. The native impact views for [7 iron](../examples/ios/impact/7-iron.png) and [driver](../examples/ios/impact/driver.png) use illustrative inputs. See [how to read the diagrams](../iOS/README.md#read-an-impact-diagram).

### What can affect a reading

Check the selected ball and club before starting. The equipment sheet saves ball mass, club, tee heights, lens height and framing when you tap **Done**. A resumed round keeps its original ball. Mark a fresh target line when moving the phone.

**Foam at Home** uses the same game modes, hitting zone and two-mark option. With the [club model](FOAM-PHYSICS.md#club-based-scoring) installed, a clear automatic reading plays a simulated regulation shot. Keep the approaching clubhead visible. If the ball or club fit fails, the video stays in Clips and the game waits on the same lie. Open **Data** to compare the fitted foam launch with the simulated result. A color change needs no setup. If you switch to a different weight, diameter or material, check the profile before starting a new round. Real-world coverage by color and scoring accuracy remain unverified.

The square defines where Dimple looks for the resting ball. The app estimates its apparent size from the image and checks the circular outline before locking. It watches the small area around the locked ball at capture speed. In Regulation, a possible departure must expose the surrounding mat again. A blocked view, a strong lighting change or another bright round object can still prevent a reading. The square is in the camera image, so the physical area it covers varies with perspective. **Ready to swing** confirms a stable lock and, in a game, an open turn. Launch and carry estimates still depend on the camera position and visible flight.

In **Foam**, use a steady mat and keep the club clear until the ball locks. If the app reports low contrast, try a different mat or better lighting. A ball indistinguishable from the mat may look like an empty zone. During **Checking ball**, the camera keeps recording. A ball that comes back into view after a waggle generally cancels the trigger. Fast outward movement or a sustained disappearance can save video even if the mat shifts. Pausing during this check or a long camera stall can leave a review-only clip. A saved clip by itself never advances a game.

The model accepts driver, 3 or 5 wood, 4–9 iron, PW, GW, SW and LW. Enter 0–60 mm of tee height. Misalignment changes direction and offline estimates. Lighting, distance, ball size and an obstructed view can affect capture. Accuracy across arbitrary camera placements remains unverified.

For a measured reference, choose **Equipment → Alignment → Two marks**. Use the placement above. Tap the ball center and then a ground mark 1–2 m ahead on the target line. Replace each ball at the same spot. This option checks placement more tightly and assumes level ground and a standard ball radius. Use surveyed marks to evaluate alignment accuracy. With just the ball marked, **Auto video only** can record unscored footage.

For a reference session, hit one pilot shot first and play back the saved clip. Verify the impact, actual frame cadence and timestamps. Log every monitor swing, including missing clips, false triggers and no-reads, before comparing estimates. An automatic trigger does not certify a strike or its accuracy.

## Record and inspect individual takes

1. Select the actual club. In **Camera setup**, tap **… → Record 10 s**. Take your stance and make one swing near the middle of the interval. Allow time for the follow-through. Use **Stop** to finish early. Manual takes stay separate from game scoring. With [portrait analysis](PORTRAIT-TRAINING.md) installed, mark both points before recording for automatic impact detection and launch, delivery, spin and flight estimates. Open **Review** to inspect the saved result or correct the impact frame. Other configurations save footage for offline review.
2. Choose **Sessions → Clips** to play a take or share its movie and JSON together. Both are saved under **Files → On My iPhone → Dimple → FullSwings → unique ID**. Plan for roughly 90 MB per ten seconds at 240 fps. The movies can show people and the room. Keep them private.
3. Log the clip ID, monitor shot ID, actual mount position and light. Count missed swings and framing failures. Alternate mounts within each club and condition. Two swings made in sequence will differ. Only synchronized cameras or a paired simulation can compare the same swing.
4. Keep the movie and sidecar together for the [offline camera calibration workflow](../vision/whole_calibration.py). Quarantine interrupted, short or invalid clips. Evaluate with a separate recording session before using a new model to score shots.

## Interpret the files

- `swing.mov` holds native landscape sensor pixels. Portrait uses a clockwise 90° track transform. Honor it exactly once. A rotation of old footage cannot substitute for moving the camera.
- `capture.json` holds a unique ID, club, mount, viewpoint and approximate recording request time in Unix milliseconds. The `capture` snapshot includes selected fps, raw dimensions, exposure in seconds, ISO and camera name. The recorder prioritizes 240 fps, then 120, using the highest supported 16:9 width from 1280 through 1920 at that rate.
- `lensCM` and `teeMM` are the entered measurements. Optional `alignment` includes the ball and target in unrotated 960 × 540 pixel-center coordinates, horizontal radius in meters and angle in degrees. `upRaw` is gravity-derived up in the unrotated camera basis. `focalPixels` is the field-of-view estimate at raw image width. Optional `configuredReadoutSeconds` is the stored sweep estimate.
- `clock.seconds` holds presentation timestamps in seconds from the first encoded frame. `clock.measuredFPS` measures average recorded cadence. `clock.gapCount` counts intervals greater than 1.5 nominal frame periods. The number of frames lost in each gap is unknown. An absent clock indicates an unverified recording. Review mount changes, interruptions, short manual takes and gaps. Automatic clips are normally shorter than four seconds.

- Automatic captures add an `automatic` object with a session UUID, sequence and estimated departure time. The detected ball center is stored as `ballRaw`. Zone clips also store `zone` with inclusive center limits in 960 × 540 sensor coordinates. Optional `zone.targetLine` stores `nearRaw` and `farRaw` floor taps. Without it the second alignment point is projected along the camera heading, including in older clips. A successful export adds the video-relative offset in seconds. A failure may leave a diagnostic sidecar without a playable movie.

Run `SwingScopeTests/PortraitDisplayTests` for automatic and pinned views, zone gestures and scoring during inspection. Run `SwingScopeTests/FoamTriggerTests`, `SwingScopeTests/PortraitTriggerTests`, `SwingScopeTests/PortraitBufferTests` and `SwingScopeTests/PortraitAnalysisTests` for automatic capture. Run `SwingScopeTests/FullSwingTests` to check mount selection, coordinate projection, rejection of invalid calibrations, cadence and gap detection, and writing and reading real MOV tracks in both orientations with synthetic samples. Simulator results cannot establish physical camera timing, actual alignment, exposure stability, framing, sustained frame rate or launch accuracy.
