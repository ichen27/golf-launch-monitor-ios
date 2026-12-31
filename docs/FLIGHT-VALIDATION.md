# First-flight validation

[The flight checker](../rust/lead/src/venue/flight_study/validation.rs) compares Arc Lab’s prediction with observations acquired separately. It never retimes a trajectory or fits a launch to a landing. Keep reference files private.

## Run a club-only check

Build the [Rust CLI](RUST-IMPACT.md) and install Node 24. Point `ARC_MATERIAL_CHECKOUT` to the Arc Lab checkout matching the [engine revision](../vision/material_replay.mjs). The engine checks its source fingerprint before replay. Here is an illustrative strike and a **synthetic** reference for testing the file format.

```sh
work=$(mktemp -d)
cat > "$work/request.json" <<'JSON'
{
  "fps": 240, "ball": "golf", "surface": "fairway",
  "delivery": {
    "club": "7 Iron", "clubSpeed": 81, "attack": -4, "path": 0,
    "face": 0, "dynamicLoft": 25, "side": 0, "height": 0
  },
  "air": {
    "pressureHpa": 1005, "temperatureC": 18, "humidityPct": 45,
    "wind": [0, 1.5, 0]
  }
}
JSON
cat > "$work/reference.json" <<'JSON'
{
  "source": "synthetic",
  "target": {
    "forward": 134, "right": 5, "peak": 23, "hang": 5.3, "descent": 45,
    "landingSpeedMps": 30, "landingSpinRpm": 4500
  },
  "track": {
    "timeS": [0.2, 1.5, 3.0, 4.5],
    "positionsM": [[8.8, 0.0, 3.5], [55, 0.6, 18], [94, 2.1, 22.5], [122, 4, 12]]
  }
}
JSON
lead flight-validation "$ARC_MATERIAL_CHECKOUT" "$work/request.json" "$work/reference.json"
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::flight_study::validation
```

The command reads the reference only after the pinned simulation finishes. Use right-handed club speed in mph, delivery angles in degrees and signed strike offsets in millimetres. The [equipment study](EQUIPMENT-REPLAY.md) can specify a frozen ball, shaft and head with independent pre-contact rotation. Leave measured ball launch, smash factor and all outcomes out of the request.

## Specify the delivery frame before scoring

When a selected head has bulge or roll, set the top-level request field `"faceFrame": "strike"` for TrackMan face angle and dynamic loft. Use `"faceFrame": "center"` for angles surveyed at face center. The validator applies this declaration to a detached copy of the selected head before simulation. It records `face_frame` and never reads the reference to choose a frame. Omitting the field is equivalent to `"flat"` and fails on a curved head. Ordinary material scene replay continues to honor the equipment library’s frame when this field is absent.

## Collect physical evidence

1. Identify each shot, ball and club independently. Freeze contact and air parameters before opening a new session. Preserve rejected shots and report the eligible count.
2. Record the conditions independently. Use local station pressure in hPa or elevation in metres, air temperature in Celsius and relative humidity in percent. Alternatively supply measured `density` in kg/m³. Specify `wind` toward forward, right and up in m/s at 10 m. Optional `shearExponent` describes how wind changes with height. Omitting `air` retains the historical fixed density of 1.184 kg/m³ and calm weather. The report includes the resolved air settings.
3. Synchronize a calibrated 3D tracker with launch. Register a single coordinate frame before the test. Use ball-centre positions in metres relative to its launch position, ordered forward, right, up. Clock zero is the start of free flight. Record independent checkpoints on the rise, near the apex and on the descent. Keep scale, timing uncertainty and dropped observations with the capture.
4. Record first landing forward and right in metres, peak height above launch in metres, hang in seconds, and signed descent angle relative to horizontal. Use degrees from −90 to 90, positive downward. A ball that strikes rising terrain while ascending has a negative angle. Normalized TrackMan summaries require positive descent. Use the signed displacement along the forward axis. If given radial carry and side, convert them to forward and right first. Supply speed in m/s and spin magnitude in rpm only if measured immediately before landing. For independent observations omit any unmeasured field. Include measured hang time whenever a track is supplied. A partial target reports only its observed components and needs both horizontal coordinates for a landing miss.

## Read the result

Declare `source` as `independent` for a separate measurement rig. Reserve `normalized` for monitor summaries. This label cannot authenticate a physical measurement. A normalized target supports only the five first-flight landmarks from [the range importer](../rust/lead/src/flight/indoor/material/trackman/inputs.rs). Intervening positions in the Matched replay are inferred and cannot validate flight. Omit the entire `track` when no independently timed samples exist.

Signed errors are predicted minus observed. The landing miss is horizontal distance in metres. The checker uses the maximum sampled height before first contact at 240 Hz, then reads the exact fractional landing event and incoming velocities. Peak height may differ slightly from the solver’s 480 Hz summary. A time series must be strictly increasing after launch through measured first contact. The checker linearly interpolates the simulated trajectory at the original timestamps. It counts observations after simulated landing separately. A zero overlap produces a count without a distance score. Check both coverage and hang error alongside mean, RMS and maximum 3D distances. Sample errors weight each observation equally.

For a separate aerodynamic diagnostic, call `compare(shot, reference)` on each untouched simulation from [the pinned range bridge](../rust/lead/src/flight/indoor/material/trackman.rs). Keep the reported `supplied_launch` and `club` modes separate. Only the latter evaluates the whole club-to-flight calculation. Agreement with normalized monitor summaries alone cannot establish outdoor accuracy.
