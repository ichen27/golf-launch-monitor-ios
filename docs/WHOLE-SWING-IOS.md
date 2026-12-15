# Compare Dimple on two physical mounts

Build the regular SwingScope scheme using the [iOS build instructions](../iOS/README.md) and matching private player and model inputs. One Dimple installation includes both positions. Open **Full swing**, then select **Side · Portrait** or **Angled · Landscape**. Use the info button to return to the guide, or **Done** to return to the landscape game.

## Placement and calibration

The following dimensions are starting values for the comparison. Measure your actual setup. Keep the stand outside the swing and ball path.

- **Side · Portrait**. Place the rear camera beside the golfer’s trail arm, looking toward the target. Measure 2.5 m back from the ball along the shot line, then move 48 cm toward the feet, approximately on the hand line. Set the lens 90 cm above the ground, aimed parallel to the target line and slightly down. Stand the phone upright, charging port down. Check that you see a side profile, with the ball to the right of the player. These dimensions assume a right-handed golfer.
- **Dimple → Full swing**. Turn the phone sideways with the top edge left. Place the lens 1.86 m from the ball and 89 cm above the surface, about 18° off the line behind the ball on the side opposite the player. Aim 35 cm above the ball. This view concentrates on the ball and club at impact. A full body may extend beyond its frame.
- Set the measured lens and tee heights in the placement guide and choose **Frame swing**. Tap the title to reopen the guide. The dashed inset is only a framing aid. Gravity checks the physical mount before recording.
- For an optional timing check, tap **Timing**. Sweep a rigid, high-contrast edge in both directions through the middle of the frame for six seconds. In portrait, slide a horizontal edge up and down. In landscape, slide a vertical edge left and right. Keep its tilt fixed. The app estimates signed readout from edge skew and velocity. An inconsistent sweep leaves the previous estimate unchanged. This profile stays separate from game calibration. Verify it with an independent take before evaluation.
- For optional alignment, tap the ball center and then a ground mark more than 25 cm away toward the target. Repeat after moving the camera. The app estimates distance and unsigned angle from the taps, gravity, reported field of view and entered heights. It assumes a level surface and a standard ball radius. A successful two-tap check cannot establish real-world alignment accuracy. Use surveyed marks and independent checks for evaluation.

## Record and inspect

1. Select the actual club. Tap **Record 10 s**, take your stance and make one swing near the middle of the interval. Allow time for the follow-through. Use **Stop** to finish early. Recording stays separate from game scoring. With [portrait analysis](PORTRAIT-TRAINING.md) installed, mark both points before recording for automatic impact detection and launch, delivery, spin and flight estimates. Open **Review** to inspect the saved result or correct the impact frame. Other configurations save footage for offline review.
2. Choose **Clips** to play a take or share its movie and JSON together. Both are saved under **Files → On My iPhone → Dimple → FullSwings → unique ID**. Plan for roughly 90 MB per ten seconds at 240 fps. The movies can show people and the room. Keep them private.
3. Log the clip ID, monitor shot ID, actual mount position and light. Count missed swings and framing failures. Alternate mounts within each club and condition. Two swings made in sequence will differ. Only synchronized cameras or a paired simulation can compare the same swing.
4. Keep the movie and sidecar together for the [offline camera calibration workflow](../vision/whole_calibration.py). Quarantine interrupted, short or invalid clips. Evaluate with a separate recording session before using a new model to score shots.

## Interpret the files

- `swing.mov` holds native landscape sensor pixels. Portrait uses a clockwise 90° track transform. Honor it exactly once. A rotation of old footage cannot substitute for moving the camera.
- `capture.json` holds a unique ID, club, mount, viewpoint and approximate recording request time in Unix milliseconds. The `capture` snapshot includes selected fps, raw dimensions, exposure in seconds, ISO and camera name. The recorder prioritizes 240 fps, then 120, using the highest supported 16:9 width from 1280 through 1920 at that rate.
- `lensCM` and `teeMM` are the entered measurements. Optional `alignment` includes the ball and target in unrotated 960 × 540 pixel-center coordinates, horizontal radius in meters and angle in degrees. `upRaw` is gravity-derived up in the unrotated camera basis. `focalPixels` is the field-of-view estimate at raw image width. Optional `configuredReadoutSeconds` is the stored sweep estimate.
- `clock.seconds` holds presentation timestamps in seconds from the first encoded frame. `clock.measuredFPS` measures average recorded cadence. `clock.gapCount` counts intervals greater than 1.5 nominal frame periods. The number of frames lost in each gap is unknown. An absent clock indicates an unverified recording. Review mount changes, interruptions, clips shorter than four seconds and gaps.

Run `SwingScopeTests/FullSwingTests` to check mount selection, coordinate projection, rejection of invalid calibrations, cadence and gap detection, and writing and reading real MOV tracks in both orientations with synthetic samples. Simulator results cannot establish physical camera timing, actual alignment, exposure stability, framing, sustained frame rate or launch accuracy.
