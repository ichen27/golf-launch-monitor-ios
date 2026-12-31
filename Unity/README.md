# SwingScope Golf for Unity

Play Pebble Beach, Closest to Pin, Range and Tour Range in a single offline Unity 6 player. Select a tab at the top left. The scene builds its terrain at runtime. No browser, web server or sensor is required.

![Tour Range, Pebble Beach, Closest to Pin and Range](../examples/range/unity/modes.jpg)

For the camera, saved sessions and Shot Lab, [build the SwingScope iPhone app](../iOS/README.md#unity-graphics-in-swingscope). The downloads below are standalone games.

## Arc Lab web replay

[View the setup and flight](../docs/ARC-LAB.md#unity-replay) or [download the web player](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/arc-replay-v5). The Web build draws two supplied trajectories on a level version of the practice range. It has no standalone game controls. Use the separate [Arc Lab](https://github.com/ichen27/arc-lab) interface to load the player, play the swing, [visit Range and Closest to the Pin](../docs/ARC-LAB.md#explore-range-and-closest-to-the-pin) or [explore all 18 Pebble Beach holes](../docs/ARC-LAB.md#explore-pebble-beach) with a free camera.

## Downloads

[Version 0.6.0](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/unity-golf-v0.6.0) includes the following files.

| Archive | How to use it |
| --- | --- |
| [Mac player](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SwingScope-Golf-Mac.zip) | Unzip and open SwingScope Golf.app. Universal macOS build for local testing, ad hoc signed and unnotarized. |
| [Editable project](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SwingScope-Golf-Project.zip) | Extract and open the Unity folder. Includes the course layers, generators and captures alongside the project. |
| [iOS export](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SwingScope-Golf-iOS.zip) | Extract and open Unity-iPhone.xcodeproj in Xcode. Requires signing to install. |
| [Checksums](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SHA256SUMS.txt) | Run `shasum -a 256 -c SHA256SUMS.txt` alongside all downloads on the release page. |

## Read the overhead map

[Compare all four modes](../examples/range/unity/course-detail.jpg). The earlier version is on the left. The new maps on the right use a top-down capture of the playable scene. An overhead camera draws once per layout or light change. The ball, landing marks and aim update separately. Different turf colors help distinguish green, fairway and rough at small sizes.

| Mode | How to use the map |
| --- | --- |
| Tour Range | Click a numbered target or its dot to select it. Click elsewhere above the tee to adjust aim. |
| Range | Tap above the tee to set direction within eight degrees either way. The ring marks the simulated carry for the selected club and power. Small red dots mark practice flags. |
| Closest to Pin | Select a yardage or colored dot. The map shows the target radius and the chosen aim. |
| Pebble Beach | Tap to aim. The white line ends at the aim ring. The red flag marks the cup. The selected club and power still control distance. |

The practice tee falls away earlier to reveal the first targets. Mixed pines frame inland holes. Heather, reeds, rough and clipped collars use the same contour data as the bunkers and water. Trees and plants are decorative. The map depicts the game world and is unsuitable for real course navigation.

## Inspect a green

Between shots, click **Green** or press **G** for a full-width look at the terrain, bunker faces and flag. On Range, choose **Next green** to cycle through the five practice greens. Closest to Pin shows the selected target. Pebble Beach shows the current hole. Choose **Back to shot**, **G** or **Esc** to restore the previous camera and aim.

[Tee and green comparison](../examples/range/unity/links.jpg) · [Range bunker](../examples/range/unity/range-green.png) · [175-yard target](../examples/range/unity/pin-green.png) · [Seventh green](../examples/pebble/unity/seventh-green.png) · [All 18 approaches](../examples/pebble/unity/approaches.jpg)

## Tour Range

Select **Tour Range** between shots to practice on five coastal greens. Start at 160 yards and press **Space** to hit. Press **R** to replay, **Tab** to scout, **G** to inspect the green or **H** to hide and restore the controls. When the ball has stopped, close any open menu and choose **Back to Golf**. This ends the Tour session and restores your previous mode, aim, lie and score. Tour shots stay out of your round and practice statistics.

The [Tour Range guide](../docs/TOUR-RANGE.md) covers the controls, reusable Coastal Kit and standalone Mac download.

## Pebble Beach

The first launch opens the downhill seventh. Try the suggested gap wedge at full power in calm weather. It should carry about 105 yards onto the green. **Scorecard** opens [all 18 holes](../examples/pebble/unity/scorecard.png). Select a number to restart at that tee, or choose **New round from 1** to clear the card after confirmation.

- Tap the terrain or right-hand map to aim. The map distance is a reference. Choose the club and power independently. Use the arrows for half-degree adjustments, **Aerial** or V for the high camera, and **Calm** to set wind speed and direction. Wind stays fixed on the course until changed or relaunched.
- Select **Hit shot** or press Space. Alternatively, open **Shot data** to enter five measurements or paste [CSV text including its header](../docs/PEBBLE.md#replay-a-launch) and select a valid reading. The player reads clipboard text only when you select **Paste CSV**. Rows with missing, invalid or flagged data are skipped. Only the five launch values are retained in memory.
- Review the [flight](../examples/pebble/unity/coast-flight.png) and [result](../examples/pebble/unity/green.png). Replay with R, discard with **Mulligan**, or accept with Space. The player saves accepted lies and hole scores locally. Water or leaving the map costs a penalty stroke and a rehit. A missed green at five over ends the hole.
- The ball must finish on the target green to trigger automatic putting. Inside 54 mm is holed. Under 10 ft adds one putt, through 65 ft adds two and beyond adds three.

Daylight is the default. Select [Sunset](../examples/pebble/unity/sunset.png) to switch lighting. Compare [all 18 tee views](../examples/pebble/unity/tees.jpg), including [the first](../examples/pebble/unity/first.png), [the seventh](../examples/pebble/unity/pebble.png) and [the eighth](../examples/pebble/unity/eighth.png).

## Closest to Pin and Range

![Closest to Pin in Unity](../examples/range/unity/pin-result.png)

Select one of ten greens from 50 to 300 yards by tapping a target or its yardage. The game sets a stock club. Click the club to cycle, adjust power and aim, then hit. Only **first contact inside the selected green** qualifies. The ball can roll farther. The best distance in feet is stored locally for each target. Ties keep the first result. Tap **Best** to open the record board. Reset clears run statistics and landing marks while preserving records.

[Range](../examples/range/unity/tee.png) shows carry and lateral distance at first impact, the running average and up to 100 landings. Changing practice modes starts a fresh run.

## Shared scenery

[Compare daylight in all four modes](../examples/range/unity/daylight.jpg) with the previous version on the left and warm daylight on the right. The lower sun brings out copper in the dry grass and bark. Fairways and tree canopies retain deeper greens. The ball, ocean surface and interface keep their own colors.

Set **Daylight Warmth** in [LinksStyle](Assets/Tour/LinksStyle.asset) before starting the scene. The default of 1 gives warm daylight. Move toward 0 for the earlier neutral daylight. Both scenes use the same value. Pebble Beach Sunset turns off this adjustment and restores the shared setting on return to daylight.

The [Coastal Kit library](../examples/kit/README.md) pairs two views of each piece with its Unity files and setup instructions. [Register new pieces](../examples/kit/README.md#maintain-the-library) alongside their source.

Both scenes reference [LinksStyle](Assets/Tour/LinksStyle.asset). All four modes use the Tour ground shader for grass cuts, mowing grain, relief, bunker edges and near and distant shadows. They share the daylight sky, animated water, trees, rock and fescue geometry and ball. Each layout controls its own elevations, contours and planting. The sunset option uses a separate sky. Tree and rock positions are illustrative, with simpler crowns for distant trees.

[Compare all four layouts](../examples/range/layouts/README.md) or [reuse their components](../examples/kit/README.md#reuse-the-grass-on-another-layout). A single native grass patch follows the ball between Range, Closest to the Pin and all 18 Pebble Beach holes. Tour Range uses the same component in its own scene. Close blades follow the terrain triangles, including the variable spacing on Pebble. The shared material grades each cut and preserves the map’s original green and hazard boundaries.

[Check how grass fades into the background](../examples/range/distance/README.md). Compare the low camera views in motion or zoom in on the slope. Three overlapping bands of clumps carry the blades away from the ball before the ground texture takes over.

[Compare the seven cuts at Cypress Cove](../examples/range/cuts/README.md). The green uses close, crossed grain. The surround, fairway, secondary cut, rough, deep rough and fescue add progressively taller grass around a grounded ball in native play. The same course contours still determine play.

[See the four practice range refinements](../examples/range/refinements/README.md) in a matched drive. Compare the mowing stripes in flight, sheltered water, shade on the putting green and clearance around both tee markers.

[Compare near turf at address and landing](../examples/range/turf/README.md). The ground shader samples the existing ryegrass at two scales. The finer detail stays fixed to the ground as the camera follows the ball. The second layer fades with distance and skips overhead views.

[Headland](../docs/TOUR-RANGE.md) computes its contours directly. For the other layouts, [the generator](../course/links.js) measures distance to the original polygon and SVG edges. Each compressed grid stores green, sand, fairway and tee or shoreline distances. Negative values are inside a shape. Grid spacing is one metre on Pebble and half a yard in practice. These fields drive the terrain mesh, material transitions, grass and surf. The course mesh becomes coarser beyond the current hole.

The mapped games preserve the original carry, lie, roll, penalties and score calculations. The drawn ball follows the visible contours near impact. New bunker lips, rough undulations and practice slopes are visual approximations. They do not add slope or collision effects to those calculations. Tour Range retains its own terrain contact model.

## Edit and build

Activate Unity 6000.3.12f1 with the target modules. Allow the package manager to resolve Universal Render Pipeline 17.3.0. Open Assets/CypressCove.unity, choose **SwingScope → Prepare golf scene** and enter Play Mode. The SwingScope menu also has build commands for the active Build Profile.

For batch builds close the project in the Editor. Run either command from the folder containing Unity. Set UNITY_EDITOR to the Unity.app path or its executable if using a custom install.

```sh
bash Unity/build.sh mac
bash Unity/build.sh ios
```

Logs are under Unity/Logs. The Mac player is under Unity/Builds/Mac. The iOS export requires iOS Build Support. Open Unity/Builds/iOS/Unity-iPhone.xcodeproj, select your team in Signing & Capabilities, use an available bundle identifier and run the Unity-iPhone scheme on a connected iPhone with iOS 17 or later. Physical iPhone input, graphics and performance remain unverified.

## Rebuild the layers and verify

The player includes the generated assets. To change them, use Node 22.14 or newer and run `npm ci`, `npm run unity`, `npm run range` and `npm test` in course. Commit regenerated resources with their source changes. The generator reads layout.json and height.gz. Run `npm run unity` after changing practice outlines as well. It regenerates all three Links contour resources.

Run the native checks from a graphical Mac session.

```sh
"Unity/Builds/Mac/SwingScope Golf.app/Contents/MacOS/SwingScope Golf" -rangeSmoke -logFile -
```

The test checks the overhead texture at each target and verifies the inverse map projection. It ignores saved progress and never writes test scores. It checks 234 tee carries against the browser model, plays through the scorecard with suggested clubs, checks a water penalty, automatic putting, CSV filtering, both drills and target eligibility. It also checks material assignments, framing at ten pin targets, a Tour shot and returns to Pebble Beach and Range. It checks full-width green views and camera restoration. Look for captures of every tee, green and pin target in the temporary directory printed at startup. Expect `Range checks passed` and exit code 0.

## Data and limits

Independent approximation using USGS 3DEP elevations and [© OpenStreetMap contributors](https://www.openstreetmap.org/copyright). The [modified geographic database](../course/layout.json) is available under ODbL 1.0. See [course provenance and limitations](../docs/PEBBLE.md#scope-and-evidence) and [range geometry](../docs/RANGE.md). Tree locations are illustrative. Flight, roll, green contours and hazards are estimates. The standalone player has its own local scores. The Swift recorder, videos and browser history are separate. No redistribution license is granted for the original code or art. Unity and other third-party materials retain their own terms.
