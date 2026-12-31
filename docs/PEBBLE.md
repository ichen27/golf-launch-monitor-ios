# Pebble Beach in SwingScope

The [Unity edition](../Unity/README.md) includes all 18 holes, Closest to Pin and Range in one player. The instructions below cover the browser and Swift editions.

[Download the standalone browser simulator](../examples/pebble/index.html) using the raw file download button. Open the saved HTML in a recent Chrome with hardware acceleration and WebGL 2. All terrain, code and artwork are embedded. No account, server or game installation is required.

![View from the seventh tee](../examples/pebble/preview.jpg)

## Play on iPhone

![Seventh hole in the iPhone simulator](../examples/pebble/iphone.jpg)

Choose **Play a Course** in SwingScope. The embedded Unity player opens offline at the first hole. Align the camera and wait for Ready before swinging, or use **Play example swing** in the simulator. Choose **Preview controls** to use presets. Open **…** to review shots, save and exit, or finish the round. [Session history and map integration](GAME-SESSIONS.md).

In Safari, open a hosted copy of the HTML, turn the phone sideways and use the touch controls. A file opened directly in the Files preview may not execute the simulator. Use the sun button for sunset or daylight and the crosshair for a higher camera. The lighting switch changes appearance only. The mobile renderer reduces texture size and visual mesh density. Physics still samples the full elevation grid. Scores are local to the browser or app and do not sync between them.

## Play

The standalone browser version starts at the downhill seventh. Use the hole number to start a round from 1 or jump to any of the 18 holes. The heading shows the blue scorecard yardage along the hole. The pin label shows straight-line horizontal distance from the current lie. The elevation difference is in feet.

1. Tap the course or map to aim, then adjust by half a degree with the arrow keys. A map click changes direction and displays the distance to that point. It leaves club and power under your control. V toggles the elevated view. Click the wind indicator to change weather.
2. Select a club and power and press Space. For an actual launch reading use **Shot data** instead. A positive launch direction starts right of aim. A positive spin axis curves right. Club presets reduce speed in rough and sand. Entered launch speed already reflects the strike.
3. Check carry, total displacement, apex and launch data. Press R for replay, select Mulligan to exclude the shot from the score while retaining it in app history or press Space to accept. Water and off-map landings cost an extra stroke and a rehit. A missed green at five over ends the hole. Scores and accepted lies resume when browser storage is available. Refreshing before accepting discards the last shot. Wind resets on reload.
4. Auto-putting awards one stroke under 10 ft, two through 65 ft and three beyond on the target green. A resting ball inside 54 mm counts as holed. This uses the distances in [Trackman’s fixed putting description](https://support.trackmangolf.com/hc/en-us/articles/36934481228059-Virtual-Golf-Auto-Putting-In-TPS). There is no physical putting input.

## Replay a launch

Select **Shot data → Load local CSV** and choose a row. The local reader supports these SwingScope headings or the same five with a normalized_ prefix. If both sets exist it uses the unprefixed set. Rows with blanks, invalid readings or a nonempty reduced_accuracy flag other than [] are skipped. Limit 5 MB. The page keeps parsed readings in memory only. The CSV is not transmitted. No live launch monitor or camera is connected.

```csv
ball_speed_mph,launch_angle_deg,launch_direction_deg,spin_rate_rpm,spin_axis_deg
78,31,0,9100,0
```

That synthetic shot from the seventh tee in calm weather should carry about 105 yd and finish on the green. A driver at full preset power should go into the water. Use the two outcomes to check scoring and replays.

## Scope and evidence

This is an independent approximation built from geographic data. No PGA 2K or Trackman game assets are included. The [shared flight solver](ENGINE.md) uses wind-relative airspeed, terrain contact and local slopes. Roll, bounce and lie factors are engineering estimates. Presets are ideal strikes with no random dispersion. The game can stop a shot on an approximate trunk. Crowns and rocks are decorative. Property boundaries, pin positions, competition rules and green contours are approximate. The [scale guide](GOLF-SCALE.md) explains equipment sizes, terrain checks and the flight tracer. The ocean is inferred from a height cutoff. Terrain and vector vintages can differ. Do not use this as a course survey or as a benchmark of actual scoring or launch-monitor accuracy.

- [Course routes and surface geometry](../course/layout.json) © OpenStreetMap contributors, available under the [Open Database License 1.0](https://www.openstreetmap.org/copyright). The modified vector database is supplied separately in the repository under ODbL. Each surface polygon contains an outer ring followed by any inner rings. Coordinates are metres east and south from the northwest corner below.
- [USGS 3DEP elevation source](https://prd-tnm.s3.amazonaws.com/StagedProducts/Elevation/1m/Projects/CA_AZ_FEMA_R9_Lidar_2017_D18/TIFF/USGS_1M_10_x59y405_CA_AZ_FEMA_R9_Lidar_2017_D18.tif), public domain. The [cropped grid](../course/height.gz) contains 2,300 × 2,200 little-endian unsigned 16-bit values in 0.05 m increments, row-major from easting 593800, northing 4048200, NAD83 / UTM 10N. Samples are at 1 m cell centers. Quantization does not imply 5 cm accuracy.
- The [Pebble Beach scorecard](https://www.pebblebeach.com/content/uploads/PebbleBeach-Scorecard.pdf) changed between the 2024 and 2026 editions. Dimple uses the 2024 blue tees (6,802 yd, par 72). Arc Lab’s current blue card uses the 2026 edition (6,801 yd, par 72). Hole 15 changed from 393 to 392 yd. The other 17 blue yardages and all pars agree. The course preparation step fits a mapped tee to the imported route length. This does not independently establish its position. The Web display leaves Dimple’s route geometry and saved shots unchanged.
- Three.js is bundled under the MIT license with its notice embedded in the HTML. Original SwingScope code retains the repository terms.

## Rebuild and validate

Use Node.js 22 or newer with npm. Run from the repository root.

```sh
cd course
npm ci
npm test
npm run build
cd ..
bash ci/run.sh
```

The final command also requires the tools listed in the README. The Node tests use the committed data, check all 234 tee and club pairs, exercise parsing, fixed putting, hazards, slope and wind, and compare one airborne shot with the shared engine reference. In Chrome, play the sample and the intentional miss, test score persistence after reload, then use New round from 1 and accept the preset shots through the final scorecard.

The checked-in layers suffice for an offline rebuild after installing packages. To refresh the geography, create a private directory at the repository root. Save the linked USGS tile as private/dem.tif. Save [west](https://api.openstreetmap.org/api/0.6/map.json?bbox=-121.967,36.559,-121.935,36.578) and [east](https://api.openstreetmap.org/api/0.6/map.json?bbox=-121.9355,36.553,-121.914,36.579) OSM extracts as private/map.json and private/east.json. Keep these raw downloads out of Git.

### Refresh the geographic layers

The [Rust preparation command](../rust/course/src/bin/prepare.rs) loads the native C libraries for GDAL 3.7 or later and GEOS 3.9 or later during a refresh. Install matching PROJ data for GDAL. If the shared libraries are outside the dynamic loader's search path, set `COURSE_GDAL` and `COURSE_GEOS` to the paths of the GDAL and GEOS C libraries (`libgdal` and `libgeos_c`). Set `PROJ_DATA` to the directory containing `proj.db` when needed. Loading the committed layers requires none of those tools.

Run from the repository root to make a comparison copy.

```sh
cargo run --locked --manifest-path rust/course/Cargo.toml --bin prepare -- private private/rebuilt
cargo test --locked --manifest-path rust/course/Cargo.toml --bin prepare
```

When the original source snapshots are available, run the full comparison against checked-in coordinates and uncompressed elevation samples.

```sh
COURSE_RAW=private cargo test --locked --manifest-path rust/course/Cargo.toml --bin prepare -- --ignored original_pebble_export
```

The command projects OSM coordinates into NAD83 UTM zone 10N and clips the surface polygons to the one-metre grid. It selects playable tee positions by fitting the 2024 blue yardages. Review changes to hole tags, split polygons, routes and heights before replacing the committed data. Running `prepare` with no arguments reads `private/` and replaces `course/layout.json` and `course/height.gz`. Rebuild the course assets after a refresh.
