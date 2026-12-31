# Dimple on iPhone

## Changing clubs

Tap the club to open the picker. Tap a tile to select it and return to the camera. The selected tile has a checkmark. On Trail or Lead, use **Tee** to adjust the gap between the mat and the ball. [How club selection works](../../iOS/README.md#change-clubs-between-swings) covers exact wedge lofts, foam scoring and optional video labels.

| Trail setup with an 8 iron | Record only with a 4 hybrid |
| --- | --- |
| ![Trail setup with 8 iron selected and tee set to 0 mm](club-selection/trail.png) | ![Record only with 4 hybrid selected and Clear club available](club-selection/record-only.png) |

[Open the tee height editor example](club-selection/tee.png). The 34 mm gap is an example for Driver. Use the measured height for your setup.

Captured on Dimple iPhone 18 Pro in the simulator at [9680afb](https://github.com/ichen27/physics-informed-ml-golf-sim/commit/9680afb6579d3dcd4c19aa74e2ba122eb87f5b1a). The app binary, Unity framework UUID and scene data matched the build and export. These screens use simulated camera input. The isolated tee editor has a blank background.

## Progress

Choose a club and a date range to see average carry, the latest shot and how tightly the shots group. Scroll down for the challenge, club distances, weekly goal and calendar. Practice days count across clubs. [How Progress works](../../iOS/README.md#play-and-progress) explains the scoring rules.

| Flight paths and consistency | Challenge, distances and practice |
| --- | --- |
| ![Seven iron with 14 of 20 shots within five yards of average](progress/combined-carry.png) | ![Seven iron challenge, four clubs and eight days played](progress/combined-practice.png) |

With [no shots](progress/empty.png), Progress offers a shortcut to Range. With [three shots](progress/three-shots.png), it shows the individual carries and how many more shots will unlock the challenge.

Captured on Dimple iPhone 18 Pro in the simulator at [34dd99f](https://github.com/ichen27/physics-informed-ml-golf-sim/commit/34dd99f24e3e25b9f02ef88123b12c28a38f093d), build 122132. The installed binary, Unity framework UUID and scene data matched the build and export. Run `GolferUITests/testPlayAndProgress` and `GolferUITests/testProgressBeforeFiveShots` in the SwingScope scheme to reproduce these screens with simulated shots. The calendar follows the test date.

## Earlier Play, Progress and Me screens

Portrait simulator captures from [a82a673](https://github.com/ichen27/physics-informed-ml-golf-sim/commit/a82a673) on Dimple iPhone 18 Pro. The application binary, embedded Unity framework UUID and scene data matched the simulator build and export. The first two screens use the same illustrative golfer and generated flights. The last two show an account created through the profile form with no practice history. All account details and distances here are examples.

| Play | Progress | Me | First practice |
| --- | --- | --- | --- |
| ![Play with a selected iron and four game modes](progress/play.png) | ![Calendar and club carries](progress/progress.png) | ![Local golf profile](progress/me.png) | ![The first practice prompt](progress/first-practice.png) |

Open the avatar to edit [your profile](../../iOS/README.md#your-golf-profile). Select a club on Progress to feature it on Play. [How days, distances and challenges are counted](../../iOS/README.md#play-and-progress) explains qualifying shots and the limits of the estimates.

To reproduce these earlier views on the simulator, check out the linked revision and run `GolferUITests/testPlayAndProgress` and `GolferUITests/testCreateEditBagAndSignIn` in the SwingScope scheme. The sample launch argument `-practiceDashboardFixture` is available on the simulator only. The fixture is in memory and leaves saved activities unchanged.

## Behind camera setup

Enter the camera height in decimal feet, choose a ball and follow [the setup guide](../../iOS/README.md#remember-camera-settings). Use the club menu between swings.

| Regulation | Foam | Target alignment |
| --- | --- | --- |
| ![Regulation ball settings](cameras/behind-regulation.png) | ![Foam ball settings](cameras/behind-foam.png) | ![Hitting zone and marked mat line](cameras/behind-alignment.png) |

Captured on the Dimple Mat Alignment simulator at [7333514](https://github.com/ichen27/physics-informed-ml-golf-sim/commit/733351400c98f231f8b212b01439892457e85056). The installed Unity framework and scene data matched the simulator export. The synthetic preview shows the target line before a live ball lock. The foam values are an example profile.

## Earlier landscape screens

These landscape captures use the iPhone simulator with synthetic footage and preset shots. The distances show simulated outcomes. The app requires the embedded Unity player for gameplay. [Build the app and try a swing](../../iOS/README.md).

## Choose a mode

Tap an illustration to start a session. Use **Resume** to return to an unfinished session. Shot Lab opens a separate practice space without changing your history. The iPhone app also includes [Tour Range](unity/tour-practice.jpg), a separate five-target practice mode.

![Mode selection with three illustrated courses](unity/unified-home.jpg)

## Set up and swing

These screens use a fixed synthetic camera frame with no detections. Check the [phone position](camera-step.jpg), enter the lens height and tap the hitting spot to position the square. You can leave the zone empty.

![Setting the detection zone before placing a ball](ball-step.jpg)

In **Aim**, tap a near point and a far point along the same mat edge. Choose an edge parallel to the target line. Drag either marker to adjust. The dashed line previews your aim in the zone. Tap **Start playing**, [place a ball in the square](first-ball.jpg) and wait for **Ready** before swinging. **Shot delay** gives you time to walk back to the phone. You can change it in the [round menu](unity/shot-delay.jpg), too.

![Two numbered points aligned with the simulated mat and the shot delay control](aim-and-delay.jpg)

With an [example swing](setup.png), setup starts with the example already aligned. A saved shot waits for the chosen delay. **Play now** skips the remaining time for that shot. [See the ball in flight](unity/automatic-flight.jpg).

![Saved shot countdown over the embedded Unity range](unity/countdown.jpg)

Use **Preview controls** to try a preset swing.

![Driving range before a shot with the Unity player](unity/range-tee.jpg)

After a range shot, the left column shows the latest result. The upper right shows the session average. Use **Replay last** for a closer look.

![Driving range with an example shot and an overhead shot map](unity/range-result.png)

### Closest to the Pin

Select a target on the [pin map](unity/closest-tee.jpg). The [pin leaderboard](pin-history.png) keeps your best distance for each pin. The first landing on the green determines the distance to the flag.

![Unity pin challenge](unity/closest-tee.jpg)

### Play a Course

Tap the hole number for the scorecard. The ball gets a [head start](unity/course-launch.jpg) before the camera rises to one side. Follow the [shot shape](unity/course-flight.jpg) across the fairway and watch the [landing area](unity/course-approach.jpg) as the ball comes down. After a shot, review its landing, distance, height and speed before moving to the next lie.

![Pebble Beach with the hole map and controls](unity/course-tee.jpg)

## Review the session

Tap or drag across the carry chart to inspect a shot. Bars run from oldest to newest. A cross marks a missing estimate. Tap **Carry by shot** to collapse the chart. The list below starts with the newest shot.

![Range session with simulated carry by attempt](carry-history.png)

Open a shot to inspect the launch, watch the original clip when available, or replay the simulated path. **Frames** shows [the tracking points](track.png) on each frame. You can also review the [still-air estimate](estimate.png) or the [experimental regulation-ball projection](foam-flight.png) from a foam strike.

![Shot review and readings](shot-metrics.png)

![Tracer over a synthetic swing](swing-replay.png)

Choose **Course replay** to scrub through a saved flight on the original map.

[Earlier saved-shot controls](course-replay.png)

## Explore Shot Lab

Move the contact point and adjust delivery to see the predicted launch and [flight](unity/lab-flight.jpg) change. [Model assumptions and controls](../../docs/RANGE.md#shot-lab)

![Driver preview in the embedded Unity range](unity/lab-preview.jpg)

[View a shot in flight](unity/lab-flight.jpg).
