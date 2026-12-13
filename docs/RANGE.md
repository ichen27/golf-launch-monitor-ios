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

[Download the Mac player, Unity project or Xcode export](../Unity/README.md#downloads). The [build and test instructions](../Unity/README.md#edit-and-build) cover the Editor menu and command line. The Unity player has separate Range, Closest to Pin and Pebble Beach tabs. Closest to Pin scores first landings in feet and saves a best for each target. The browser and Swift recorder remain separate.

![Unity driving range from the tee](../examples/range/unity/tee.png)

See the [shot in flight](../examples/range/unity/flight.png), [first landing](../examples/range/unity/landing.png) and [175-yard target](../examples/range/unity/pin.png). The Mac player passed both drills. The unsigned Xcode project compiled for iOS. Physical iPhone testing is pending.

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
