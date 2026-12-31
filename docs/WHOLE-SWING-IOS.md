# Compare Dimple on two physical mounts

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

**Historical recording protocol.** The controls below describe the two-mount study. For current use, follow the [Behind setup](../iOS/README.md#remember-camera-settings), [Trail setup](../iOS/README.md#play-a-swing) or [continuous recording guide](../iOS/README.md#continuous-recording-for-field-tests). The [horizontal camera guide](HORIZONTAL-DELIVERY.md) covers Lead and both Trail mounts.

Build the regular SwingScope scheme using the [iOS build instructions](../iOS/README.md) and matching private player and model inputs. One Dimple installation includes both positions. Open **Full swing**, then select **Side · Portrait** or **Angled · Landscape**. Use the info button to return to the guide, or **Done** to return to the landscape game.

## Placement and calibration

The following dimensions are starting values for the comparison. Measure your actual setup. Keep the stand outside the swing and ball path.

- **Side · Portrait**. Place the rear camera beside the golfer’s trail arm, looking toward the target. Measure 2.5 m back from the ball along the shot line, then move 48 cm toward the feet, approximately on the hand line. Set the lens 90 cm above the ground, aimed parallel to the target line and about 3° down. Stand the phone upright, charging port down. Check that you see a side profile, with the ball to the right of the player. These dimensions assume a right-handed golfer.
- **Angled · Landscape**. Turn the phone sideways with the top edge left. Place the lens 1.86 m from the ball and 89 cm above the surface, about 18° off the line behind the ball on the side opposite the player. Aim 35 cm above the ball. This view concentrates on the ball and club at impact. A full body may extend beyond its frame.
- Set the measured lens and tee heights in the placement guide and choose **Frame swing**. Tap the title to reopen the guide. The dashed inset is only a framing aid. Gravity checks the physical mount before recording.
- For an optional timing check, tap **Timing**. Sweep a rigid, high-contrast edge in both directions through the middle of the frame for six seconds. In portrait, slide a horizontal edge up and down. In landscape, slide a vertical edge left and right. Keep its tilt fixed. The app estimates signed readout from edge skew and velocity. An inconsistent sweep leaves the previous estimate unchanged. This profile stays separate from game calibration. Verify it with an independent take before evaluation.
- For alignment, tap the ball center and then a ground mark more than 25 cm away toward the target. Repeat after moving the camera. The app estimates distance and unsigned angle from the taps, gravity, reported field of view and entered heights. It assumes a level surface and a standard ball radius. A successful two-tap check cannot establish real-world alignment accuracy. Use surveyed marks and independent checks for evaluation.

## Automatic portrait sessions

With the optional [portrait models](PORTRAIT-TRAINING.md), open **Full swing → Side · Portrait**. The default **Hitting zone** mode lets you start with an empty mat. Keep the upright rear camera steady and aim it down the target line. Set the lens height for better distance estimates. The placement dimensions above are starting points. Zone setup has no exact tilt or station requirement.

1. Choose **Frame swing** and your club. Tap the hitting area for a standard box or drag from one corner to another. The white outline shows the actual area Dimple will search. Tap or drag again to replace it.
2. Choose Range, Closest to the Pin, Play a Course or Capture only and tap **Start Auto**. The zone can be empty or already contain a ball. The camera stays active while Dimple is in the foreground. Use the club menu before each club change. The app updates the assumed tee height and waits for a stable ball. A two-mark session pauses for new marks when the height changes.
3. Place one white regulation ball inside the box against a contrasting mat. Wait for **Ready to swing**. The game shows a live view of the zone. After each shot, replace the ball anywhere inside it. The detector has to find a stable ball again before the next swing.
4. The app saves roughly two seconds before impact and 1.3 seconds after. A saved video can have no readable launch. Only automatic reads requested by the game can score. A swing detected during playback can save video without counting on the next turn. Capture only saves swings without opening a game. Use **End**, then **Clips** to review.

In zone setup, **Mark aim** lets you tap two points on a straight ground line parallel to the target, near first and far second. Space them about 1–2 m apart. The direction follows the ball anywhere in the zone. Without those marks, the camera heading defines straight ahead. Misalignment can change direction and offline estimates. Lighting, distance, ball size and an obstructed view can affect capture or leave a shot unscored. Use 1080p at 240 fps. The model supports a driver on a 35 mm tee or a 3 or 5 wood, 4–9 iron, PW, GW, SW or LW off the ground. It has not been validated across arbitrary camera placements.

For a measured reference, choose **Two marks** in the guide. Set the trained camera position, tap the ball center and then a ground mark 1–2 m ahead on your target line. This option keeps the tighter placement checks. With just a ball tap, **Auto video only** records unscored footage. The separate **Record 10 s** option always records a manual take.

For a reference session, hit one pilot shot first and play back the saved clip. Verify the impact, actual frame cadence and timestamps. Log every monitor swing, including missing clips, false triggers and no-reads, before comparing estimates. An automatic trigger does not certify a strike or its accuracy.

## Record and inspect individual takes

1. Select the actual club. Tap **Record 10 s**, take your stance and make one swing near the middle of the interval. Allow time for the follow-through. Use **Stop** to finish early. Manual takes stay separate from game scoring. With [portrait analysis](PORTRAIT-TRAINING.md) installed, mark both points before recording for automatic impact detection and launch, delivery, spin and flight estimates. Open **Review** to inspect the saved result or correct the impact frame. Other configurations save footage for offline review.
2. Choose **Clips** to play a take or share its movie and JSON together. Both are saved under **Files → On My iPhone → Dimple → FullSwings → unique ID**. Plan for roughly 90 MB per ten seconds at 240 fps. The movies can show people and the room. Keep them private.
3. Log the clip ID, monitor shot ID, actual mount position and light. Count missed swings and framing failures. Alternate mounts within each club and condition. Two swings made in sequence will differ. Only synchronized cameras or a paired simulation can compare the same swing.
4. Keep the movie and sidecar together for the [offline camera calibration workflow](../vision/whole_calibration.py). Quarantine interrupted, short or invalid clips. Evaluate with a separate recording session before using a new model to score shots.

## Interpret the files

- `swing.mov` holds native landscape sensor pixels. Portrait uses a clockwise 90° track transform. Honor it exactly once. A rotation of old footage cannot substitute for moving the camera.
- `capture.json` holds a unique ID, club, mount, viewpoint and approximate recording request time in Unix milliseconds. The `capture` snapshot includes selected fps, raw dimensions, exposure in seconds, ISO and camera name. The recorder prioritizes 240 fps, then 120, using the highest supported 16:9 width from 1280 through 1920 at that rate.
- `lensCM` and `teeMM` are the entered measurements. Optional `alignment` includes the ball and target in unrotated 960 × 540 pixel-center coordinates, horizontal radius in meters and angle in degrees. `upRaw` is gravity-derived up in the unrotated camera basis. `focalPixels` is the field-of-view estimate at raw image width. Optional `configuredReadoutSeconds` is the stored sweep estimate.
- `clock.seconds` holds presentation timestamps in seconds from the first encoded frame. `clock.measuredFPS` measures average recorded cadence. `clock.gapCount` counts intervals greater than 1.5 nominal frame periods. The number of frames lost in each gap is unknown. An absent clock indicates an unverified recording. Review mount changes, interruptions, short manual takes and gaps. Automatic clips are normally shorter than four seconds.

- Automatic captures add an `automatic` object with a session UUID, sequence and estimated departure time. The detected ball center is stored as `ballRaw`. Zone clips also store `zone` with inclusive center limits in 960 × 540 sensor coordinates. Optional `zone.targetLine` stores `nearRaw` and `farRaw` floor taps. Without it the second alignment point is projected along the camera heading, including in older clips. A successful export adds the video-relative offset in seconds. A failure may leave a diagnostic sidecar without a playable movie.

Run `SwingScopeTests/PortraitTriggerTests`, `SwingScopeTests/PortraitBufferTests` and `SwingScopeTests/PortraitAnalysisTests` for automatic capture. Run `SwingScopeTests/FullSwingTests` to check mount selection, coordinate projection, rejection of invalid calibrations, cadence and gap detection, and writing and reading real MOV tracks in both orientations with synthetic samples. Simulator results cannot establish physical camera timing, actual alignment, exposure stability, framing, sustained frame rate or launch accuracy.
