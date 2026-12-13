# SwingScope Tour Range

This standalone macOS sample tests a realistic coastal look for driving practice. It runs offline with simulated shots. The [three-mode Unity player](../Unity/README.md) is separate.

Clear Coast reduces haze over the far greens and gives the fairway, coastal grasses and shallow water more distinct colors. Compare the [previous tee view](https://github.com/ichen27/golf-launch-monitor-ios/blob/tour-range-v0.2.1/examples/tour/tee.png) from the same camera.

![Clear Coast tee with five practice greens](../examples/tour/tee.png)

## Play

Unzip the [Mac player](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/tour-range-v0.2.2/SwingScope-Tour-Range-Mac.zip) and open **Tour Range.app**. It is a universal, ad hoc signed build for testing, without Apple notarization.

Press **Tab** to scout the landing area, then press **Space** or click **HIT**. The starting 7-iron at 95% carries about 160 yards in calm air. Press **R** to watch the same shot again. Try a fade with the same settings and compare the landing marks. Replays leave your shot count unchanged.

| Control | Effect |
| --- | --- |
| Click a flag, use the yardage menu or press 1–5 | Select 75, 110, 160, 215 or 275 yards and load a suggested club and power |
| Club menu or C | Choose from 13 clubs |
| Up and down arrows | Adjust power |
| Right-drag, click turf or use left and right arrows | Change aim relative to the flag |
| Shot shape menu or S | Choose straight, draw or fade |
| Calm or wind indicator | Cycle crosswind |
| Scout or Tab | Rise above the tee or return to the ball |
| Follow or V | Follow the ball from launch through roll, or track it from the tee |
| M | Toggle audio |
| Reset | Clear session results after confirmation |

## How the scene works

The terrain, pins, markers and ball share one 3D world. The camera turns with your aim and can follow a shot all the way to its resting point. The wind moves the grass and flags, and waves break around the rocks. Only the distant sky and mountains use a backdrop. The [earlier version](https://github.com/ichen27/golf-launch-monitor-ios/releases/tag/tour-range-v0.1.0) is available for comparison.

The same height function shapes the mesh and feeds the flight model for impacts and roll. Suggested power is calibrated for a straight shot in calm air from the elevated tee. The range is fictional. Trees and shoreline rocks are decorative, the overhead map is illustrative and the distances are simulated. The sample has no live sensor feed, persistent shot log or iOS build.

The original scene, artwork, shaders, controls and test driver are in [Assets/Tour](../Unity/Assets/Tour). The shot integrator is shared with the other modes. The sample adds a surface lookup for its own greens, sand, water, fairway and rough. See [course data notes](PEBBLE.md) for the separate course included in the project. Existing third-party terms apply. No additional redistribution license is granted.

## Edit, build and verify

The [editable project](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/tour-range-v0.2.2/SwingScope-Tour-Range-Project.zip) includes Unity sources, course inputs and sample captures. Download both archives and the [checksums](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/tour-range-v0.2.2/SHA256SUMS.txt) together to verify with `shasum -a 256 -c SHA256SUMS.txt`.

Open the extracted Unity folder in an activated Unity 6000.3.12f1 Editor with Mac build support. Let the package manager resolve URP 17.3.0. Open Assets/Tour/TourRange.unity and enter Play Mode. For a standalone build, close the Editor and run these commands from the directory containing Unity. Set UNITY_EDITOR to your Unity.app path for a custom installation.

```bash
bash Unity/build.sh tour
open "Unity/Builds/Mac/Tour Range.app"
```

Quit the player before running the automated check in a graphical Mac session.

```bash
"Unity/Builds/Mac/Tour Range.app/Contents/MacOS/Tour Range" -tourSmoke -logFile -
```

Look for `Tour checks passed` and the capture directory in the log. This tests all five presets, target framing, terrain contact, scout and follow movement, power, shot shape, wind, replay and reset. To record a silent frame sequence, add `-tourFilm` to the check and look for the film directory in the log. Frames are numbered JPEGs at 24 fps. For changes to shared physics, also run the [regular player checks](../Unity/README.md) and the repository tests. Include updated captures with visual changes.

Watch the [nine-second practice shot](../examples/tour/shot.mp4) or see the [scout view](../examples/tour/scout.png), [tee](../examples/tour/tee.png), [club selection](../examples/tour/clubs.png), [flight](../examples/tour/flight.png), [approach](../examples/tour/follow.png), [landing](../examples/tour/landing.png) and [result](../examples/tour/result.png) from the player.
