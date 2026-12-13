# SwingScope Range for Unity

The standalone player includes the driving range and Closest to Pin. Click the upper-left control to change drills. Click the club to cycle, set power and aim with the plus and minus buttons, then select **Hit shot**. On the pin map, select a yardage to aim at that flag and load its stock club. Reset clears the current run. Changing drills also clears it.

The field appears at runtime. The range and the browser edition share the ground elevations, turf maps, trees' locations and 121 preset trajectories. Unity draws the terrain, cypress groves, sky, ball and controls. The camera tracks each shot until first impact. The pond and bunkers are landmarks. This version uses accelerated playback and does not simulate bounces, capture live swings or save shot history. The Swift app and its course mode remain separate.

## Version 0.1.0

| Download | Use |
| --- | --- |
| [Mac player](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/unity-range-v0.1.0/SwingScope-Unity-Mac.zip) | Unzip and open SwingScope Range.app. Universal macOS build for local testing, ad hoc signed and unnotarized. |
| [Unity project](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/unity-range-v0.1.0/SwingScope-Unity-Project.zip) | Extract and open the Unity folder to edit the C# sources, scene and rendering assets. |
| [iOS project](https://github.com/ichen27/golf-launch-monitor-ios/releases/download/unity-range-v0.1.0/SwingScope-Unity-iOS.zip) | Extract and open Unity-iPhone.xcodeproj in Xcode on macOS. Requires signing for installation. |

[Player captures](https://github.com/ichen27/golf-launch-monitor-ios/tree/unity-range-v0.1.0/examples/range/unity) show the tee, ball flight, landing and pin drill. No redistribution license has been granted. Unity and other third-party components retain their own terms.

## Edit and build

Install and activate Unity 6000.3.12f1 with the required target support. Allow package resolution on first open, including Universal Render Pipeline 17.3.0. Open Assets/CypressCove.unity and select **SwingScope → Prepare driving range** before Play Mode. The same menu has Mac and Xcode build commands for the active Build Profile.

For a command-line build, close the project in the Editor and run either command from the directory containing Unity. Set UNITY_EDITOR to the Unity.app path or its executable if using a custom install.

```sh
bash Unity/build.sh mac
bash Unity/build.sh ios
```

The build script uses Unity Editor batch mode. Logs appear under Unity/Logs. The Mac player is under Unity/Builds/Mac. The iOS export requires iOS Build Support and writes to Unity/Builds/iOS. Open Unity-iPhone.xcodeproj, choose your development team under Signing & Capabilities, use an available bundle identifier and select a connected iPhone running iOS 17 or later. Run the Unity-iPhone scheme in landscape.

## Verify

Run the Mac player with its opt-in test flag from a graphical macOS session.

```sh
"Unity/Builds/Mac/SwingScope Range.app/Contents/MacOS/SwingScope Range" -rangeSmoke -logFile -
```

The player saves four frames in the temporary folder printed at startup, tests both drills and resets to a 7 iron. Look for `Range checks passed` and exit code 0. Version 0.1.0 produced 159.9 yards of carry and 2.8 yards left with a 7 iron at −1°, then finished 0.5 yards from the 175-yard pin. The exported Xcode project compiled for a generic iOS device with signing disabled. Physical iPhone touch controls, rendering and performance remain unverified.
