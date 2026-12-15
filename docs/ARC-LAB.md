# Export Dimple flights to Arc Lab

[arc_export.py](../arc_export.py) reads a local copy of a saved range game or a frozen research comparison. It writes a JSON array of `arc-lab/test-v1` tests for private playback. It never modifies a session or trains a model. Keep the outputs private even though they omit videos, timestamps, UUIDs, player fields and fitted coefficients. The trajectories and reference values are still shot data.

Use Python 3.13 with the [research environment](../README.md#run-a-shot) and Node 22 or newer. The JavaScript adapter uses only built-in modules. Give every output a fresh filename under the ignored `private/` directory or outside this checkout. Outputs use owner-only permissions.

## Try a synthetic saved shot

```sh
mkdir -p private
python arc_export.py saved examples/arc-lab/range-shot.json --out private/example.json
python -m unittest discover -s tests -p 'test_arc_export.py' -v
```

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

**Pinned** runs the offline replay through the calibrated simulator on a level fairway in still air. **Current** replaces only spin rate and axis with the reference values. Both retain the camera replay's speed, elevation and direction. Both include simulated bounce and roll. The [adapter](../course/arc_export.js) records seconds, meters forward, right and up, and speed in m/s. First landing and apex are indices into these samples. Positive direction, spin tilt and offline distance point right. Replaying these paths preserves the calibration. Recomputing with public defaults can give different results.

The separate ledger counts original launch and spin availability, original no-reads and unmatched attempts. The error summaries cover only matched replays. Reference forward distance is the positive square root of carry squared minus offline distance squared. Landing miss is the distance between first-contact points in this plane. Carry and offline errors are signed prediction minus reference, in yards. The two mean absolute errors summarize those components separately.

Treat the comparison as a development diagnostic. It uses reference spin as an input, so an improvement measures sensitivity to better spin information. It cannot establish that a phone could recover those values or that a learned model would improve by the same amount on independent sessions. TrackMan virtual landing is itself a modeled reference. Keep future evaluation sessions separate from development.
