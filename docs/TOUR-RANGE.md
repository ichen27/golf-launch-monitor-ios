# SwingScope Tour Range

Practice offline with simulated shots on five coastal greens. Select **Tour Range** in [SwingScope Golf](../Unity/README.md), or use the standalone macOS player below. In Golf, **Back to Golf** returns to the round or practice session you left.

The [shared scenery guide](../Unity/README.md#shared-scenery) explains how the other maps use the Tour renderer. The downloadable 0.6.0 players and screenshots below predate the shared physics integration. Build the current checkout to use it.

Headland focuses on the 160-yard green. Press **H** for an unobstructed view, **G** to inspect the sand and flag up close and **Space** to hit from the tee. Compare the [previous tee view](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/tour-range-v0.2.2/examples/tour/tee.png) from the same camera.

![Headland tee with five practice greens](../examples/tour/tee.png)

## Coastal Kit

[Searchable library and editable sources](../examples/kit/README.md) · [Unity package](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/CoastalKit.unitypackage) · [Offline gallery](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/Coastal-Kit.html)

Open the gallery and filter by **Trees**. Select a tree and click **Show original** or **Show updated** to compare the 0.4 and 0.5 models at either camera angle. Use **Keep** or **Revise**, then **Export notes** to save your review. **Export list** saves the filtered inventory with its source paths. The project components include additional terrain, vegetation, lighting and camera systems used in the game.

![Original pine, cypress and willow above the updated trees](../examples/kit/trees.jpg)

| Set | Individual prefabs |
| --- | --- |
| Ground | Putting Green, Fairway, Rough, Raked Sand |
| Bunkers | Pot Bunker, Crescent Bunker |
| Trees | Shore Pine, Wind Cypress, Weeping Willow |
| Plants | Golden Fescue, Blue Lupine, Dune Broom |
| Environment | Pacific Sky, Open Water |
| Equipment | Pearl Ball |

Import the complete package into a Unity 6000.3.12f1 URP 17.3.0 project. Drag a prefab from `Assets/CoastalKit/Generated/Prefabs` into a scene. For a quick check, place a Fairway at the origin, put the Pearl Ball at Y = 0.02333, add a directional light and frame the ball. Use Gamma color space to match the player. The package has no dependency on the golf game. The full project already includes the kit.

* One unit is a yard. For a metre-based scene, put the models under a parent scaled uniformly to 0.9144. The ball is 42.67 mm across at the authored scale. Tour Range keeps that diameter throughout flight. See the [scale guide](GOLF-SCALE.md).
* Each ground tile covers one square yard. The four repeating 1024 × 1024 color maps are in `Generated/Textures`. The range combines them with terrain shading and its existing relief maps.
* Bunkers are visual inserts. Cut a corresponding terrain opening and fit the lip to the grade. The playable range keeps its terrain-shaped bunkers and uses the shared sand texture so the ball still lands on the simulated height. Add colliders and gameplay rules separately in new scenes.
* Put the sky at the camera's local origin with far clip above 1,500 units. Set the water plane at sea level. The range enables a separate shore foam option that follows its coastline.
* The three trees have curved, tapered limbs and folded foliage cutouts. The pine uses needle clusters, the cypress uses fans and the willow uses hanging branchlets. The sprig textures store brightness, warmth, stem tint and silhouette in the four channels. Use them with the supplied Grove shader. Individual leaves can still look flat at extreme close range.

Use **Tools → Coastal Kit → Validate assets** to check the library. **Rebuild assets** regenerates the contents of `Generated` from the [editor sources](../Unity/Assets/CoastalKit/Editor) and refreshes the package. Duplicate any hand-edited variants outside that folder first. **Export package** writes `CoastalKit.unitypackage` at the Unity project root. The kit includes its own source notices.

For a fresh gallery, run the built player with `-tourSmoke -tourLibrary -logFile -` at 1280 × 720. It captures two isolated frames per item in the logged directory. Save each `kit-Name-N.png` as `examples/kit/views/Name-N.jpg` with the same spaces and capitalization. Keep the six baseline images in `views/previous` for the comparison. Follow the [library maintenance steps](../examples/kit/README.md#maintain-the-library) to refresh the inventory and embed all views in one file.

## Play

Unzip the [Mac player](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SwingScope-Tour-Range-Mac.zip) and open **Tour Range.app**. It is a universal, ad hoc signed build for testing, without Apple notarization.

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
| G | Inspect the selected green. Press G or Escape to return, or Space to hit from the tee |
| H | Hide or restore controls and markers. Keyboard controls stay active |
| Reset | Clear session results after confirmation |

## How the scene works

[Daylight Warmth](../Unity/README.md#shared-scenery) controls the shared sun, turf, tree and sky palette. The terrain, pins, markers and ball share one 3D world. The [overhead map](../Unity/README.md#read-the-overhead-map) captures the same planting, bunker contours and ocean. Click a yardage or a dot to switch targets. The camera turns with your aim and can follow a shot all the way to its resting point. The wind moves the grass and flags, and waves break around the rocks. The distant headlands are meshes. A panoramic sky follows the viewing direction. The ocean surface uses animated wave shading and shoreline foam. The [earlier version](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/tour-range-v0.1.0) is available for comparison.

The same height function shapes the mesh and feeds the flight model for impacts and roll. Suggested power is calibrated for a straight shot in calm air from the elevated tee. The range is fictional. Trees and shoreline rocks are decorative, the overhead map is illustrative and the distances are simulated. The standalone sample has no live sensor feed or persistent shot log. Dimple also embeds this scene for practice on iPhone.

The scene, controls and test driver are in [Assets/Tour](../Unity/Assets/Tour). Shared models and shaders are in [Assets/CoastalKit](../Unity/Assets/CoastalKit). The shot integrator is shared with the other modes. The sample adds a surface lookup for its own greens, sand, water, fairway and rough. See [course data notes](PEBBLE.md) for the separate course included in the project. Existing third-party terms apply. No additional redistribution license is granted.

### Shared physics in current builds

On macOS and iOS, [GolfFlight](../Unity/Assets/GolfFlight.cs) calls the same [gameplay adapter](../course/physics.js) and [flight solver](../course/engine/flight.js) as Dimple. The local [JavaScriptCore bridge](../Unity/Assets/DimplePhysics.cs) loads a bundled program once and passes numeric launch inputs and synchronous terrain queries. No network connection is needed. Tour Range uses the course's own slopes and bunker profiles, so its carry and roll can differ from Physics Lab's level fairway. The [player adapter](../course/engine/unity.js) samples by elapsed time for animation and preserves first contact and rest. Arc Lab's WebGL viewer continues to receive precomputed paths from the browser.

After changing the solver, rebuild its Unity text asset from the repository root and verify agreement with the gameplay code.

```sh
npm ci --prefix course
node course/engine/unity-build.js
node --test course/engine/unity.test.js
```

Refresh the [course fixtures and player](../Unity/README.md#rebuild-the-layers-and-verify) after flight changes. An iOS export links the public JavaScriptCore framework to UnityFramework. Rebuild and embed that export to update Tour Range on the phone.

## The 160-yard shot

[View from the tee](../examples/tour/address.png) · [Greenside inspection](../examples/tour/green.png) · [Side-by-side replay with Clear Coast](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/tour-range-v0.3.0/Tour-Range-Comparison.mp4)

The seven cypresses closest to the tee and practice greens use rotated and scaled instances of the kit model. The distant grove still shares two meshes for bark and foliage. Each near tree uses the same wind motion and cutout silhouette in its lighting and shadow passes. Distant shadows are projected onto the terrain grid. The bunkers have modeled sand faces and raised collars. Changing their shape affects ground contact near the lips. The high-detail planting is concentrated around the tee and 160-yard target.

### Third-party assets

The following files under `Unity/Assets/CoastalKit` (sky and bark) and `Unity/Assets/Tour` (rock, grass and sand) are distributed under [CC0](https://polyhaven.com/license). The source links include the original resolutions and additional map formats. The sample uses a tone-mapped JPEG for the sky and 1K diffuse and OpenGL normal textures for the ground.

| Asset | Artist | Included files |
| --- | --- | --- |
| [Kloofendal 48d Partly Cloudy Pure Sky](https://polyhaven.com/a/kloofendal_48d_partly_cloudy_puresky) | Greg Zaal and Jarod Guest | SkyDome.jpg |
| [Seaside Rock](https://polyhaven.com/a/seaside_rock) | Dimitrios Savva | Cliff.jpg, CliffNormal.jpg |
| [Knotted Pine Bark](https://polyhaven.com/a/knotted_pine_bark) | Dimitrios Savva | Bark.jpg |
| [Grass Ground](https://polyhaven.com/a/grass_ground) | Charlotte Baglioni | Fescue.jpg, FescueNormal.jpg |
| [Sand 01](https://polyhaven.com/a/sand_01) | Rob Tuytel | SandBed.jpg, SandNormal.jpg |

## Edit, build and verify

The [editable project](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SwingScope-Golf-Project.zip) includes Unity sources, course inputs and sample captures. Download all release files and the [checksums](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/unity-golf-v0.6.0/SHA256SUMS.txt) together to verify with `shasum -a 256 -c SHA256SUMS.txt`.

Open the extracted Unity folder in an activated Unity 6000.3.12f1 Editor with Mac build support. Let the package manager resolve URP 17.3.0. Open Assets/Tour/TourRange.unity and enter Play Mode. For a standalone build, close the Editor and run these commands from the directory containing Unity. Set UNITY_EDITOR to your Unity.app path for a custom installation.

```bash
bash Unity/build.sh tour
open "Unity/Builds/Mac/Tour Range.app"
```

Quit the player before running the automated check in a graphical Mac session.

```bash
"Unity/Builds/Mac/Tour Range.app/Contents/MacOS/Tour Range" -tourSmoke -logFile -
```

Look for `Tour checks passed` and the capture directory in the log. This tests all five presets, target framing, terrain contact, scout and follow movement, power, shot shape, wind, replay and reset. Add `-tourBenchmark` to measure one warm follow-camera replay. The log reports the actual rendered resolution, average frame rate and 95th percentile frame interval. Run it separately from film capture. To record a silent frame sequence, add `-tourFilm` to the check and look for the film directory in the log. Frames are numbered JPEGs at 24 fps. For changes to shared physics, also run the [regular player checks](../Unity/README.md) and the repository tests. Include updated captures with visual changes.

Watch the [earlier nine-second practice shot](../examples/tour/shot.mp4) or see the [scout view](../examples/tour/scout.png), [tee](../examples/tour/tee.png), [club selection](../examples/tour/clubs.png), [flight](../examples/tour/flight.png), [approach](../examples/tour/follow.png), [landing](../examples/tour/landing.png) and [result](../examples/tour/result.png) from the player.
