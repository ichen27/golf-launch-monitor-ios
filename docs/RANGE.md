# Driving range

Choose **Range** in SwingScope for offline practice. Align the ball and target, lock the camera, wait for Ready and swing. **Preview controls** offers a manual recorder and presets. Both feed the [session archive](GAME-SESSIONS.md) in the app. The separate browser preview and Unity project run independently.

Download [range.html](../examples/range/range.html) and open it in a current WebGL 2 browser. It runs offline with a mouse or touch. On phones, landscape leaves the most room for the shot controls.

![Range preview](../examples/range/driving-range.png)

Choose a club, change power or aim, then tap **Hit shot**. The overhead map marks every 25 yards up to 325. From the tee, short guides mark every 50 yards. The first four guides have smaller numbers that line up from the tee camera. The yellow centerline stays fixed when you adjust aim.

A shallow dip separates the raised tee from the landing area. The fairway winds between a pond on the right and a cart path on the left. The pond, sand bunkers and five red flags are visual landmarks. They do not change your aim or score. The browser and app animate through roll using a flat practice surface. Carry marks indicate the first bounce. There are no tree collisions or sand bounces.

Try a stock 7 iron at 100% and aim one degree left. Expect 159.9 yards of carry and 2.8 yards left. Carry is the straight-line distance from the tee to the first bounce. Yardage lines measure downrange position, so the two distances diverge on angled shots. The map shows the most recent 100 first landings. The counter and average include the whole current practice run.

In SwingScope, start **Closest to the Pin** from the home screen. Each session saves its shots, videos and best first landing on each green. Choose a yardage on the overhead map. Only on-green shots qualify for the best distance, shown in feet. The dedicated map can replace this layout through the [native game bridge](GAME-SESSIONS.md#closest-to-the-pin).

In the standalone browser preview, select **Closest to pin** from the practice menu to play [the ten target greens](../examples/range/closest-to-pin.png). Each flag selects a stock club. The miss distance is measured to the flag, and a landing within the green radius counts as a hit. Switching drills, reloading or pressing reset clears the current run.

## Unity 6

The [Unity project](../Unity) and the browser preview share the terrain grid, turf textures, tree positions, flag locations and 121 sampled trajectories. The two renderers have their own lighting, trees and controls. The screenshots show the browser build.

1. Open the Unity directory in a licensed Unity 6000.3.12f1 editor with Universal Render Pipeline 17.3.0. Allow the package manager to resolve dependencies.
2. Choose **SwingScope → Prepare driving range**. This generates the URP asset, renderer, material, scene and build list inside this project. Enter Play Mode. The scene builds its field at runtime. Tap the upper-left mode control to switch drills. Tap the club to cycle clubs.
3. For a standalone iPhone build, install matching iOS Build Support, activate the iOS Build Profile and choose **SwingScope → Export range to Xcode**. Open the project under Unity/Builds/iOS, configure your team and sign for an iPhone. This export is separate from the Swift capture app.

The C# runtime and editor sources compiled against the editor and URP assemblies. Play Mode, the Unity Xcode export and physical iPhone performance still need validation. The packaged web preview works independently of Unity. Both use deterministic preset shots, an illustrative flight model and accelerated playback. They do not record live swings or persist sessions.

## Rebuild and check

From the repository root, use Node 22 or later.

```sh
cd course
npm ci
npm run range
npm test
```

Edit [terrain.js](../course/range/terrain.js) for the two-yard height grid, landmarks and measurement rows, [field.js](../course/range/field.js) for the two range textures, [paint.js](../course/range/paint.js) for the target illustration and [model.js](../course/range/model.js) for the serialized trajectories. The latter calls the existing [flight integrator](../course/physics.js). Map coordinates use yards, with positive X to the right and positive Z downrange. The tee is at pixel-space coordinate (100, 340) in a 200 by 360 yard map. A landing at (x, z) plots at (100 + x, 340 − z). The WebGL camera looks toward negative world Z. Unity uses positive Z.

The build refreshes the offline HTML and Unity/Assets/Resources together. Commit these outputs with edits to the generator. The original layouts require no game files. The HTML embeds the Three.js license. The repository licensing terms apply to the map sources and exports.
