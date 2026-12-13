# SwingScope on iPhone

These landscape captures use the iPhone simulator with synthetic footage and preset shots. The distances show simulated outcomes. The examples include the embedded Unity player and the offline WebGL fallback. [Build the app and try a swing](../../iOS/README.md).

## Choose a mode

Tap an illustration to start a session. Use **Resume** to return to an unfinished session. Shot Lab opens a separate practice space without changing your history. Builds with Unity also include [Tour Range](unity/tour-practice.jpg), a separate five-target practice mode.

![Mode selection with three illustrated courses](unity/unified-home.jpg)

[Home without the Unity player](game-modes.png)

## Set up and swing

The white ring and arrow set the ball and target line in the example video. On a phone the placement square and camera feed guide setup.

![Aligning a synthetic swing](setup.png)

Use **Preview controls** to try a preset swing.

![Driving range before a shot with the Unity player](unity/range-tee.jpg)

After a range shot, the left column shows the latest result. The upper right shows the session average. Use **Replay last** for a closer look.

![Driving range with an example shot and an overhead shot map](unity/range-result.png)

[Offline WebGL range result](range-result.png)

### Closest to the Pin

Select a target on the [pin map](unity/closest-tee.jpg). The [pin leaderboard](pin-history.png) keeps your best distance for each pin. The first landing on the green determines the distance to the flag.

![Simulated flight to the 175-yard pin](closest-to-pin.png)

### Play a Course

Tap the hole number for the scorecard. After a shot, review its landing, distance, height and speed before moving to the next lie.

![Pebble Beach with the hole map and controls](unity/course-tee.jpg)

[Offline WebGL course view](course-tee.png)

## Review the session

Tap or drag across the carry chart to inspect a shot. Bars run from oldest to newest. A cross marks a missing estimate. Tap **Carry by shot** to collapse the chart. The list below starts with the newest shot.

![Range session with simulated carry by attempt](carry-history.png)

Open a shot to inspect the launch, watch the original clip when available, or replay the simulated path. **Frames** shows [the tracking points](track.png) on each frame. You can also review the [still-air estimate](estimate.png) or the [experimental regulation-ball projection](foam-flight.png) from a foam strike.

![Shot review and readings](shot-metrics.png)

![Tracer over a synthetic swing](swing-replay.png)

Choose **Course replay** to scrub through a saved flight on the original map.

![Saved course shot at landing](course-replay.png)

## Explore Shot Lab

Move the contact point and adjust delivery to see the predicted launch and [flight](shot-lab-flight.png) change. [Model assumptions and controls](../../docs/RANGE.md#shot-lab)

![Driver preview in the embedded Unity range](unity/lab-preview.jpg)

[View a shot in flight](unity/lab-flight.jpg) or [inspect an edited driver delivery in the WebGL view](shot-lab.png).
