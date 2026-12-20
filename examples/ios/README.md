# Dimple on iPhone

The iPhone simulator previews use synthetic footage and preset shots. The distances show simulated outcomes. The app requires the embedded Unity player for gameplay. [Build the app and try a swing](../../iOS/README.md).

## Choose a position

Under **Position**, tap a dot to see where to put the phone. The diagram shows a right-handed golfer from above. All four modes offer **Behind** for full-body replay and **Trail side** for a [close-up of the club and ball](../../docs/HORIZONTAL-VIEWS.md). A new Range session also offers **Lead side** for [experimental, unscored impact review](../../docs/STRIKE.md).

| Behind | Trail side | Lead side |
| --- | --- | --- |
| ![Behind for full-body replay](cameras/range.jpg) | ![Trail-side clubhead and ball view](cameras/trail.jpg) | ![Lead-side impact trial](cameras/lead.jpg) |

[Download the interactive Range preview](cameras/position.html?raw=1) and open it in a browser. The dots switch between simulator screenshots. Only the position selector is interactive in this preview.

[Trail-side placement guide](cameras/placement.jpg) · [Play a Course](cameras/course.jpg) · [Closest to the Pin](cameras/closest.jpg) · [Shot Lab](cameras/lab.jpg)

Captured on the Dimple Mat Alignment simulator at [8508a8c](https://github.com/ichen27/golf-launch-monitor-ios/commit/8508a8c69b0fd53d78c65be0e9d65a21f0ae12cf). The installed Unity frameworks and scene data matched the simulator export.

## Play, Progress and Me

Portrait simulator captures from [a82a673](https://github.com/ichen27/golf-launch-monitor-ios/commit/a82a673) on Dimple iPhone 18 Pro. The application binary, embedded Unity framework UUID and scene data matched the simulator build and export. The first two screens use the same illustrative golfer and generated flights. The last two show an account created through the profile form with no practice history. All account details and distances here are examples.

| Play | Progress | Me | First practice |
| --- | --- | --- | --- |
| ![Play with a selected iron and four game modes](progress/play.png) | ![Calendar and club carries](progress/progress.png) | ![Local golf profile](progress/me.png) | ![The first practice prompt](progress/first-practice.png) |

Open the avatar to edit [your profile](../../iOS/README.md#your-golf-profile). Select a club on Progress to feature it on Play. [How days, distances and challenges are counted](../../iOS/README.md#play-and-progress) explains qualifying shots and the limits of the estimates.

To reproduce these views on the simulator, run `GolferUITests/testPlayAndProgress` and `GolferUITests/testCreateEditBagAndSignIn` in the SwingScope scheme. The sample launch argument `-practiceDashboardFixture` is available on the simulator only. The fixture is in memory and leaves saved activities unchanged.

## Choose a mode

Choose Range, Play a Course, Closest to the Pin or [Shot Lab](../../iOS/README.md#shot-lab). Use **Resume** to return to an unfinished session with its original camera. The iPhone app also includes [Tour Range](unity/tour-practice.jpg), a separate five-target practice mode.

Tap **Play a Course** to [see the available courses](course-selection.png). Select **Pebble Beach** to choose holes, set rules and pick a camera position.

## Shot Lab

The iPhone 18 Pro simulator ran [9438fd2](https://github.com/ichen27/golf-launch-monitor-ios/commit/9438fd2) with synthetic clips. The numbers illustrate the app’s estimates. The installed Unity framework and scene data matched the simulator export. Shot Lab keeps the camera open without starting a 3D scene.

| Play | Live | Numbers | Impact |
| --- | --- | --- | --- |
| ![Play menu](shot-lab/play.png) | ![Camera and launch summary](shot-lab/live.png) | ![Landing and roll](shot-lab/numbers.png) | ![Overhead and side angles](shot-lab/impact.png) |

![Horizontal camera and shot data](shot-lab/horizontal.png)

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

## Explore Shot Builder in Arc Lab

Move the contact point and adjust delivery to see the predicted launch and [flight](unity/lab-flight.jpg) change. [Model assumptions and controls](../../docs/RANGE.md#shot-lab)

![Driver preview in the embedded Unity range](unity/lab-preview.jpg)

[View a shot in flight](unity/lab-flight.jpg).
