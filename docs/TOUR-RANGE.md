# SwingScope Tour Range

This standalone macOS sample tests a realistic coastal look for driving practice. It runs offline with simulated shots. The [three-mode Unity player](../Unity/README.md) is separate.

![Tee with five practice greens](../examples/tour/tee.png)

## Play

Unzip the [Mac player](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/tour-range-v0.1.0/SwingScope-Tour-Range-Mac.zip) and open **Tour Range.app**. It is a universal, ad hoc signed build for testing, without Apple notarization.

Press **Space** or click **HIT**. The starting 7-iron at 100% carries about 160 yards in calm air. Press **R** to watch the same shot again. Try a fade with the same settings and compare the landing marks. Replays leave your shot count unchanged.

| Control | Effect |
| --- | --- |
| Click a flag, use the yardage menu or press 1–5 | Select 75, 110, 160, 215 or 275 yards and load a suggested club and power |
| Club menu or C | Choose from 13 clubs |
| Up and down arrows | Adjust power |
| Left and right arrows | Change aim relative to the flag |
| Shot shape menu or S | Choose straight, draw or fade |
| Calm or wind indicator | Cycle crosswind |
| Follow or V | Toggle the landing camera |
| M | Toggle audio |
| Reset | Clear session results after confirmation |

## How the scene works

The tee uses fixed coastal artwork with a projected ball, flags and tracer. Follow switches to a real-time 3D view for the approach. This is a fictional practice range with a fixed viewpoint at the tee. The visual contours are scenic. The flight model uses level ground with different surfaces for bounce and roll. The sample has no live sensor feed, persistent shot log or iOS build.

The original scene, artwork, shaders, controls and test driver are in [Assets/Tour](../Unity/Assets/Tour). The shot integrator is shared with the other modes. The sample adds a surface lookup for its own greens, sand, water, fairway and rough. See [course data notes](PEBBLE.md) for the separate course included in the project. Existing third-party terms apply. No additional redistribution license is granted.

## Edit, build and verify

The [editable project](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/tour-range-v0.1.0/SwingScope-Tour-Range-Project.zip) includes Unity sources, course inputs and sample captures. Download both archives and the [checksums](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/tour-range-v0.1.0/SHA256SUMS.txt) together to verify with `shasum -a 256 -c SHA256SUMS.txt`.

Open the extracted Unity folder in an activated Unity 6000.3.12f1 Editor with Mac build support. Let the package manager resolve URP 17.3.0. Open Assets/Tour/TourRange.unity and enter Play Mode. For a standalone build, close the Editor and run these commands from the directory containing Unity. Set UNITY_EDITOR to your Unity.app path for a custom installation.

```bash
bash Unity/build.sh tour
open "Unity/Builds/Mac/Tour Range.app"
```

Quit the player before running the automated check in a graphical Mac session.

```bash
"Unity/Builds/Mac/Tour Range.app/Contents/MacOS/Tour Range" -tourSmoke -logFile -
```

Look for `Tour checks passed` and the capture directory in the log. This tests all five presets, target alignment, power, shot shape, wind, replay and reset. For changes to shared physics, also run the [regular player checks](../Unity/README.md) and the repository tests. Include updated captures with visual changes.

See the [tee](../examples/tour/tee.png), [club selection](../examples/tour/clubs.png), [flight](../examples/tour/flight.png), [approach](../examples/tour/follow.png), [landing](../examples/tour/landing.png) and [result](../examples/tour/result.png) from the player.
