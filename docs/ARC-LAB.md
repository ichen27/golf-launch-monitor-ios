# Export Dimple flights to Arc Lab

[arc_export.py](../arc_export.py) reads a local copy of a saved range game or a frozen research comparison. It writes a JSON array of `arc-lab/test-v1` tests for private playback. It never modifies a session or trains a model. Keep the outputs private even though they omit videos, timestamps, UUIDs, player fields and fitted coefficients. The trajectories and reference values are still shot data.

Use Python 3.13 with the [research environment](../README.md#run-a-shot) and Node 22 or newer. The JavaScript adapter uses only built-in modules. Give every output a fresh filename under the ignored `private/` directory or outside this checkout. Outputs use owner-only permissions.

## Try a synthetic saved shot

```sh
mkdir -p private
python arc_export.py saved examples/arc-lab/range-shot.json --out private/example.json
python -m unittest discover -s tests -p 'test_arc_export.py' -v
```

For this public preset, the [ready-to-import JSON](../examples/arc-lab/range-replay.json) contains the same test as the command above. Open **Tests → Import JSON** in [Arc Lab](https://github.com/ichen27/arc-lab) and select the file. Look for **Range · #1**, 100.4 yd carry and 103.7 yd total. The sample uses only synthetic data. Keep exports from personal sessions private.

The [fixture](../examples/arc-lab/range-shot.json) is a shortened preset trace from [rangeStroke](../course/rangeSession.js) aimed five degrees right. Substitute one or more local `shot.json` files to inspect saved games. This mode accepts still-air range and pin games with a complete level trace. It rejects sloped courses and missing games.

The adapter rotates each stored sample into the aim frame, removes the ball radius from the center height and drops duplicate terminal samples. It preserves the saved launch and first-contact time. Saved games have no velocity samples, so speed after launch is the average over the preceding interval, with zero at rest. A saved trace has no reference or spin substitution. The original fitted coefficients cannot be recovered from the record.

## Reproduce a paired spin comparison

Use the existing private research artifacts for one session. Select the first and last in-session **reference attempt** numbers, inclusive. The example window below is illustrative.

```sh
python arc_export.py paired \
  --crosswalk private/Shot-crosswalk.csv --window 2 4 \
  --trackman private/trackman.json --replay private/final.npy \
  --archive private/ground/launch.npz --profile private/FlightProfile.json \
  --out private/comparisons.json --ledger private/attempts.json
```

| Input | What the adapter reads |
| --- | --- |
| Crosswalk | One row per reference attempt. `trackman_no`, `tm_measurement_id`, `match_status`, `dimple_no`, `club`, `dimple_result`, `dimple_ball_mph` and `dimple_spin_rpm`. Unmatched attempts remain in the ledger. Dimple-only clips do not count as reference attempts. |
| TrackMan | The original `strokes[].measurement` joined by ID. Ball speed is in m/s. Carry and signed carry side are in meters. Normalized measurements are excluded. |
| Frozen replay | One numeric row per match in ascending Dimple number. The first five columns are ball speed in mph, launch angle and direction in degrees, spin in rpm and axis in degrees. Later predicted outcomes are ignored. |
| Comparison archive | The last two blocks of `x` contain reference launches then replay launches. The first two columns of `y` repeat radial carry and signed side in yards for both blocks. Both must agree with the input rows before export. |
| Flight profile | A local five-number array for [Dimple's course simulator](../course/physics.js). It goes to the simulator via standard input and stays out of the tests. |

**Pinned** runs the offline replay through the calibrated simulator on a level fairway in still air. **Current** replaces only spin rate and axis with the reference values. Both retain the camera replay's speed, elevation and direction. **Full TrackMan** (orange) starts a third simulation with all five TrackMan launch inputs. The diamond is TrackMan’s reported virtual landing. The gap between orange first contact and the diamond compares the two flight predictions. Only the launch and landing reference are supplied by TrackMan. All three include simulated bounce and roll. The [adapter](../course/arc_export.js) records seconds, meters forward, right and up, and speed in m/s. First landing and apex are indices into these samples. Positive direction, spin tilt and offline distance point right. Replaying these paths preserves the calibration. Recomputing with public defaults can give different results.

The separate ledger counts original launch and spin availability, original no-reads and unmatched attempts. The error summaries cover only matched replays. Reference forward distance is the positive square root of carry squared minus offline distance squared. Landing miss is the distance between first-contact points in this plane. Carry and offline errors are signed prediction minus reference, in yards. The two mean absolute errors summarize those components separately.

Treat the comparison as a development diagnostic. It uses reference spin as an input, so an improvement measures sensitivity to better spin information. It cannot establish that a phone could recover those values or that a learned model would improve by the same amount on independent sessions. TrackMan virtual landing is itself a modeled reference. Keep future evaluation sessions separate from development.

## Unity replay

![A seven iron at address in the web version of the range](../examples/range/unity/arc-address.png)
![Comparing two paths on the same clock](../examples/range/unity/arc-flight.png)

Use the [versioned web player](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/arc-replay-v6) or build it from a clean checkout on macOS with Unity 6000.3.12f1 and Web Build Support. Run the command below from this repository. Set `UNITY_EDITOR` if the editor is outside the usual Hub folder. The Web and iOS builds disable the Unity splash screen during scene preparation. Rebuild the player to pick up this setting. The build generates settings and texture import metadata locally. It also runs the existing ball and map scale checks.

```sh
bash Unity/build.sh web
node --test course/unity.test.js
```

Set `ARC_UNITY_DIR` in the [Arc Lab server](https://github.com/ichen27/arc-lab) to the absolute path of `Unity/Builds/range/Build`. Open the site with `#unity`. Try **Tests → Examples → 7 iron · Opposite curves, same landing**. Pause at Apex, drag backward and compare the same instant in Side or Top. Those charts also work in the standalone HTML.

### Explore Range and Closest to the Pin

Open `#range` in [Arc Lab](https://github.com/ichen27/arc-lab) for the five Cypress Cove range greens, or `#pins` for all ten Closest to the Pin targets. Web players from v5 onward load each practice layout on first use. Move the camera freely or jump to a target. Returning to a shot restores the level replay surface. Exploring leaves shot data, attempts and scores alone.

[Range](../examples/range/unity/arc-range.png) · [Closest to the Pin](../examples/range/unity/arc-pins.png)

Keep `practice-v1`, `range.png` and `pins.png` beside the Web build products. The [chart exporter](../Unity/Assets/ArcPracticeChart.cs) uses the same half-yard contours, banks and elevation model as the player. The navigation JSON contains only map dimensions and tee-to-target routes. Its source is [Cove.json](../Unity/Assets/Resources/Cove.json).

| Map | Web camera selector | Targets in order, yd |
| --- | --- | --- |
| Range | `range` | 52, 102, 151, 226, 307 |
| Closest to the Pin | `pins` | 50, 75, 100, 125, 150, 175, 200, 225, 250, 300 |

The range distances are rounded horizontal distances to the flags. Closest to the Pin uses Dimple’s target labels. Both are fictional practice layouts. Tour Range is a separate mode.

Pass the map selector to `ArcReplay.ShowCourse`. Here `hole` is the one-based target index. This example aims from the tee towards the fifth pin at 150 yd.

```json
{"map":"pins","hole":5,"east":91.44,"south":310.896,"height":2,"yaw":0,"pitch":-7,"fov":51}
```

Browser coordinates use metres east and south from the top left. The charts cover 182.88 × 329.184 m, with the tee at (91.44, 310.896). Unity converts once to practice yards, including height and orthographic span. Omitting `map` or using `pebble` opens Pebble Beach. After building, use `node --test course/unity.test.js` to verify every exported target, both charts and the original course.

### Explore Pebble Beach

In Arc Lab, open `#pebble` with player v4 or later to fly over the course or inspect any of the 18 tees and greens. Switching back to replay restores the level practice range. The explorer is a camera view. It never opens a round, changes saved shots or records a score.

[Overhead view](../examples/pebble/unity/arc-map.png) · [On the course](../examples/pebble/unity/arc-course.png)

Keep `pebble-v1` and `pebble.png` beside the range files. The Web build extracts map dimensions, par, blue yardage and routes from [Pebble.json](../Unity/Assets/Resources/Pebble.json) and renders a north-up navigation chart at two metres per pixel. Trees are decorative. The elevation grid and surface geometry use USGS 3DEP and [© OpenStreetMap contributors](https://www.openstreetmap.org/copyright). The [modified database](../course/layout.json) is available under ODbL 1.0. See [course inputs and limits](PEBBLE.md#scope-and-evidence).

The browser sends a camera to `ArcReplay.ShowCourse`. This example looks down the seventh hole.

```json
{"hole":7,"east":1009.6,"south":1368.86,"height":42,"yaw":173,"pitch":-28,"fov":62}
```

- `hole` uses 1–18. The v6 Web player samples elevation every metre around the selected hole. The grid spacing increases to 3, 7 and 14 m farther from that hole. Flying to another hole leaves this grid in place until you select the new hole. All 1,744 tree locations contribute to the grove. Trees more than 160 m from the selected route use simplified crowns and trunks. A separate texture retains the one-metre surface contours across that mesh when the GPU supports 2,300-pixel textures.
- `east` and `south` measure metres from the northwest corner of the 2,300 × 2,200 m grid. `height` is 1.7–5,000 m above the rendered ground or water. Unity uses east, up and north. The course camera never applies the practice range conversion to yards.
- `yaw` turns clockwise from north. `pitch` runs from −90° down to +90° up. Vertical `fov` is 25–80°. Looking straight down uses an orthographic projection with a vertical span of twice the height times the tangent of half the field of view. Both axes use one scale.
- Run `node --test course/unity.test.js` after building to compare all exported routes and chart dimensions with the original inputs. Check hole 7 and 18 from ground level and from the map. Switch back to a pinned comparison and inspect both paths at the same time as before.

### Read the selected flag

The v6 player projects the top of the selected flagstick into the browser view. The **direct distance** runs horizontally from the tee or practice mat to the base of the flag. **Rise** is the model’s ground elevation at the flag minus the ground elevation at the start. Positive means uphill. Flying the camera changes the marker’s position while the two measurements stay fixed.

The [blue scorecard](PEBBLE.md#scope-and-evidence) and the map answer different questions. Hole 14 plays 559 yd on the card. Its modeled tee and pin are about 516 yd apart in a straight line across the dogleg. The 2026 card shown by Arc Lab lists 392 yd for hole 15. The unchanged `pebble-v1` export carries the 2024 value of 393 yd. Treat the direct measurement as an estimate within the model. The pin, tees and terrain are approximate. It cannot establish current pin placement, shot carry or the distance needed to clear a hazard.

The optional `framePin` boolean in `ShowCourse` requests a pitch adjustment toward the selected target. The player preserves the supplied yaw. It applies the adjustment only for a forward-facing target in perspective. Omit the field or set it to `false` when the user controls the view directly. Overhead views remain orthographic.

For each accepted course frame, [ArcReplay](../Unity/Assets/ArcReplay.cs) calls the [browser bridge](../Unity/Assets/Plugins/WebGL/ArcPinView.jslib). Listen for `arc-pin-view` on the Unity canvas. Its `detail` object contains the following numeric fields.

| Fields | Meaning |
| --- | --- |
| `x`, `y` | Normalized viewport coordinates of the flagstick top, measured from the upper left. Hide off-screen positions outside 0–1. |
| `depth` | Signed distance in metres along the camera’s forward axis. Hide the marker at zero or negative depth. Being in front of the camera does not guarantee an unobstructed view. |
| `horizontal`, `rise` | Horizontal tee-to-pin distance and signed elevation change in metres, including on both practice layouts. |
| `pitch` | Applied camera pitch in degrees, positive up. Preserve it when switching to free flight. |

The bridge is compiled into the Web player. Older players still support the camera commands they already provided and do not report the new projection. The Web explorer’s distant trees, fixed mowing directions, filtered ground textures and calmer practice pond are visual changes. The iPhone game and the level replay retain their existing terrain and scale.

### Player and inspection model

Select **Woods ’19** or open `#woods-2019` on the v3 player. [Full view](../examples/range/unity/finish.png) and [behind](../examples/range/unity/finish-rear.png) show the same static sculpture. Only the camera changes. The model is an interpretation of the [2019 Masters finish](https://www.youtube.com/watch?v=UzRmUq2KfkU&t=39s). In regular playback the Web range uses an articulated version of the same golfer. Open `#wood-study`, `#iron-study`, `#wedge-study` or `#chip-study` and press Play to see the approach to impact. Full wedges use the iron swing. The short motion requires the explicit sand wedge chip preset.

The moving [player](../Unity/Assets/ArcGolfer.cs) uses fifteen pivot-local groups. The arms follow the hands on a common shaft. The shirt twists across nineteen 56-vertex sections from the belt to the shoulders. The back foot rolls about the toe. The golfer follows illustrative Web poses, including on recorded ball flights. The mesh and animation are original approximations. No source footage ships with the build.

[FinishBuild](../Unity/Assets/Editor/FinishBuild.cs) adds the model only to the temporary Web build scene. It reads the checked-in `Finish.bytes` and `Player.bytes` files. To reproduce it, install dependencies in [Arc Lab](https://github.com/ichen27/arc-lab), then run `node scripts/portrait.js ../physics-informed-ml-golf-sim/Unity/Assets/Editor/Finish.bytes ../physics-informed-ml-golf-sim/Unity/Assets/Editor/Player.bytes` from that checkout. [Source and portable GLB](https://github.com/ichen27/arc-lab/blob/main/docs/portrait.md). The mesh data comes from Arc Lab under its [MIT license](https://github.com/ichen27/arc-lab/blob/main/LICENSE). See [the included notice](ARC-PORTRAIT-LICENSE.txt).

The ARC1 stream has one batch per material. Each starts with an RGB value, vertex count and index count (little-endian uint32, uint16 and uint32). Each vertex has three signed 16-bit coordinates in 0.1 mm units and three signed normal bytes. Triangle indices are local unsigned 16-bit values. Model dimensions are artistic estimates. The highest point is the iron at 2.0905 m. The editor checks the bounds and reverses winding when reflecting X. ARC2 stores each player part as a length-prefixed short ASCII name and a little-endian uint32 payload size, followed by ARC1 material batches without a second file header. Keep the generated `portrait-v1` and `woods-v1` capability markers alongside the four build products. A portrait frame contains just `portrait: true`, eye, aim and field of view.

### How the display works

The browser sends one frame to `ArcReplay.ShowFrame` through Unity's [JavaScript interface](https://docs.unity3d.com/6000.3/Documentation/Manual/web-interacting-browser-unity-to-js.html). The [Web display](../Unity/Assets/ArcReplay.cs) uses the same Cypress Cove scene, Coastal Kit, regulation ball and practice assets as the iPhone project. Its camera, clock and shot geometry come from the browser. It never advances a shot, modifies the source trace or posts a score.

- Each path is an array of up to 201 triplets in forward, right and up order, in metres. The host adds one ball radius to ground-relative height. The range swaps axes to right, up, forward and divides once by 0.9144. Visual trails are sampled for display. Their tips use the interpolated position at the playhead.
- A missing pin or landing reference has an empty array. A blue ring identifies the second ball at distance. The amber diamond indicates the virtual landing reference on the ground. A bunker, tree or patch of grass in the scene cannot change the replay. Both paths use their stored bounce and roll.
- The 24-value pose describes grip, head, hosel, shaft axis, face normal and face-up direction, followed by hip and torso turns, shift, rise, a wood flag and time. The optional frame-level `chip` flag changes the stance and trail heel. The [golfer](../Unity/Assets/ArcGolfer.cs) places its limbs procedurally. Even for a saved real shot, the swing is illustrative. This display contains no measured body landmarks or shaft bending history.
- Switching away sends `Suspend` to turn off the range camera. Native iOS and Mac builds retain their existing controls, terrain behavior and scoring.

The compiled player is a separate distribution. See [data and license limitations](../Unity/README.md#data-and-limits), [third-party texture sources](TOUR-RANGE.md#third-party-assets) and the [scale guide](GOLF-SCALE.md).
