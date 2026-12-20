# Golf scale in SwingScope

See [offline club dimensions](SCENE-FIDELITY.md#equipment-references) for the separate camera study and its socket assumptions.

The ball stays 42.67 mm across at address, in flight, on the ground and during replay. Camera motion changes its apparent size through perspective alone. When it becomes smaller than one pixel, follow the tip of the orange trace. The map also shows a small position symbol. Tracers, labels, touch targets and map symbols are screen graphics and have no effect on distances or scoring.

[At the tee](../examples/ios/unity/course-tee.jpg) · [In flight](../examples/ios/unity/course-flight.jpg) · [Approach](../examples/ios/unity/course-approach.jpg) · [Range](../examples/ios/unity/range-tee.jpg)

## Reference dimensions

| Object | Size used | Basis |
| --- | --- | --- |
| Ball | 42.67 mm diameter | [USGA ball rules](https://www.usga.org/etc/designs/usga/content/rule-book/rule-14324.html) set this minimum. The simulation uses the minimum. |
| Hole | 108 mm diameter | [R&A definition of a hole](https://www.randa.org/rog/definitions?definitionsEdition=RulesOfGolf). The Unity turf shader shows the opening. Auto-putting uses its 54 mm radius. |
| Flagstick | 2.286 m high, 12.7 mm diameter | A 7½ ft [Standard Golf flagstick](https://www.standardgolf.com/product/tournament-flagsticks/) with a simplified constant half-inch shaft. |
| Flag | 508 × 355.6 mm | A 20 × 14 in [course flag](https://www.standardgolf.com/wp-content/uploads/2022/11/2023Catalog-English.pdf#page=28) before folds. |
| Tee markers | 127 mm diameter | A 5 in [marker](https://www.standardgolf.com/wp-content/uploads/2024/12/Full-LR-2025Catalog-English-NoPrice.pdf#page=64). Equipment choices can vary by course. |

## Arc Lab course camera

The web explorer uses the [Pebble Beach grid](PEBBLE.md#scope-and-evidence) directly in metres. The chart covers 2,300 × 2,200 m at 1,150 × 1,100 pixels. A pixel represents two metres on both axes. The [top-down camera](ARC-LAB.md#explore-pebble-beach) uses one orthographic scale independent of aspect ratio. A camera in flight follows the visible terrain triangles, including reduced elevation detail outside the selected hole.

The [two practice maps](ARC-LAB.md#explore-range-and-closest-to-the-pin) each span 200 × 360 yd. The 400 × 720 navigation charts use half a yard per pixel on both axes. The tee is 100 yd from the left and 340 yd from the top. To reach Unity world space, divide the browser’s east, south and height by 0.9144, subtract 100 from east, and subtract south from 340 for the forward distance. The explorer follows the visible relief. Shot comparisons continue to use the separate level range.

The [v6 projection](ARC-LAB.md#read-the-selected-flag) places its marker at the top of a 2.286 m flagstick (2.5 practice yards). The distance and rise both use ground positions. The horizontal value excludes the height difference and ignores intermediate dogleg points. A 150 yd target spans 137.16 m horizontally. The Web player sends metres to the browser, which converts them once for display. Scorecard yardage and modeled tee-to-flag distance can differ.

## Terrain checks

Keep the [geographic outlines and elevation grid](PEBBLE.md#scope-and-evidence) together. Each hole has its own shape. These comparisons check scale and are approximate. The source dates, mowing lines and survey methods differ.

| Measure | SwingScope | Published reference |
| --- | --- | --- |
| Fairway width | 44.6 yd mean across the 14 par 4s and 5s, perpendicular to the route 250 yd from each blue tee | [Pebble Beach](https://www.pebblebeach.com/insidepebblebeach/the-difference-between-u-s-open-conditions-and-resort-play-at-pebble-beach/) reports 43 yd on average for resort play. The 2019 Open setup averaged under 30 yd. |
| Long oceanside bunker on 18 | 143.1 yd between the two most distant vertices | [Golf Monthly](https://www.golfmonthly.com/courses/32-of-the-best-finishing-holes-in-golf) describes a 140 yd bunker. |
| Green area | 3,385 sq ft mean across the 18 polygons containing the pins, excluding interior rings | [Pebble Beach](https://www.pebblebeach.com/insidepebblebeach/pebble-beach-reopens-restored-8th-green/) reports 3,500 sq ft. |

The width check measures the outer fairway outline, including any interior islands. The nearest-pixel width of each Unity contour must agree within two yards at that section. The 1 m grid limits edge precision. Bunker relief, grasses, trees, rocks and pin locations are illustrative. The practice layouts are fictional and use their own design coordinates.

## Adding scenery or a view

- Define physical dimensions in metres in [scale.js](../course/scale.js) and [GolfScale](../Unity/Assets/GolfFlight.cs). Convert lengths once at the scene boundary. Pebble uses metres. Range, Closest to the Pin, Shot Lab and Tour use yards. Divide metres by 0.9144 for yards. Multiply yard-authored kit sizes by 0.9144 for Pebble. Preserve the aspect ratio of the mesh.
- Flight samples give the ball centre in metres and already include its radius. Place a resting ball one radius above the surface. Never add another radius during playback. Keep measured foam-ball calibration independent of the simulated regulation ball.
- Preserve a single pixels-per-unit factor for both axes, including the inverse used for aiming. The iPhone course camera and overlay use 408 × 700. Practice maps span 200 × 360 yd. Unity samples the course contours once per metre and practice contours twice per yard.
- Run `cd course && npm test` to check equipment parity, terrain dimensions, routes, map taps and trajectories. Rebuild both Unity players and both bundled web pages after changes. Inspect a long drive, a short shot and a replay on the phone or simulator.

## How scale is enforced

The repository's `test` check runs [the scale tests](../course/unity.test.js) through `bash ci/run.sh`. To run the focused checks from the repository root, use `node --test course/unity.test.js`. They compare the reference sizes with the simulation, prefab, mesh and renderer sources. They check map dimensions, forward and inverse projections, and every in-bounds outline vertex against its Unity contour. The two-metre boundary tolerance allows for the raster grid and sharp corners.

Unity runs [a pre-build check](../Unity/Assets/GolfScaleValidation.cs) before every player export. Run **SwingScope → Validate golf scale** to check without exporting. It places the imported ball in metre and yard units, measures its three axes and checks that the centre sits one radius above the turf. The dimpled mesh can differ from the nominal diameter by up to 0.25 mm. The camera check projects equal 20-unit offsets across and along each map, then verifies the plotted position and inverse tap.

For a failure, check the scene units, parent scale, mesh bounds and camera aspect before changing any reference. For new layouts, add their camera and overlay sizes to both checks. For new equipment, record the source and test its physical dimensions. Inspect a real render whenever camera or scene code changes. Automated checks cannot judge readability or detect every visual distortion.
