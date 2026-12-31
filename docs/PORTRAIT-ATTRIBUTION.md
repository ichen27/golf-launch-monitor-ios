# Which inputs change the first landing?

**The launch, spin and flight errors sometimes cancel.** On the floor-aligned replay, replacing the estimated spin axis with the reference axis reduced mean lateral error from 7.14 to 3.61 yards. Replacing the estimated spin rate alone increased mean carry error from 8.55 to 12.24 yards. Improving a single input can make a virtual landing worse.

This is a diagnostic on the [archived portrait session](PORTRAIT-ACCURACY.md#archived-phone-replay). The phone captured 17 of 18 attempts. All 17 matched shots have five reference launch and spin inputs plus a reference landing. The missing driver stays in the coverage count. One match has an estimated pairing and another has a reduced-accuracy flag for ball speed and both launch angles. Six later shots were outside the recording session. No fitting used this session here. Previous development has inspected the session repeatedly.

## Controlled substitutions

The camera inputs come from a frozen replay using the saved club selections and a reconstructed floor line. The line assumes one mat edge was parallel to the target. The original footage predates the Low and Level guides. The study gives no estimate of their accuracy.

For each row, replace only the named inputs with the corresponding TrackMan readings. Launch groups ball speed, elevation and horizontal direction. The same [Physics Lab solver](../course/engine/flight.js) computes every flight on a level, still-air range using the saved portrait calibration. Carry and lateral errors are mean absolute errors in yards. Landing error is the mean horizontal distance to the reference first landing in yards.

| Reference inputs used | Carry | Lateral | Landing | Landed closer than the phone estimate |
| --- | ---: | ---: | ---: | ---: |
| None, floor-aligned phone replay | 8.55 | 7.14 | 12.31 | — |
| Launch | 7.99 | 6.45 | 11.97 | 12/17 |
| Spin rate | 12.24 | 7.42 | 15.42 | 6/17 |
| Spin axis | 9.52 | 3.61 | 11.62 | 12/17 |
| Launch and rate | 8.37 | 6.41 | 11.78 | 10/17 |
| Launch and axis | 4.88 | 1.50 | 5.62 | 14/17 |
| Rate and axis | 12.41 | 3.16 | 13.51 | 11/17 |
| All five | 6.80 | 1.29 | 6.86 | 12/17 |

The launch, rate and axis effects depend on which of the other inputs have already changed. Averaging the incremental landing-error reduction over all six replacement orders assigns **+3.93 yd to launch, −1.74 yd to rate and +3.25 yd to axis**. Before rounding, these contributions sum to the change between the first and last rows. A negative reduction means the score worsened. The remaining 6.86 yd includes the flight profile, assumptions about conditions and any differences in reference conventions. TrackMan's virtual landing is a comparison target. Physical landing accuracy requires independent measurements.

Excluding the two flagged matches changes the phone spin-axis error from 19.67° to 7.76° and the mean landing error from 12.31 to 10.71 yd. Substituting the reference axis alone then lowers lateral error from 5.69 to 2.35 yd. All five reference inputs leave 7.43 yd of landing error on these same 15 attempts.

## Can earlier shots improve the phone estimates?

The [history estimate](../rust/lead/src/portrait/history.rs) used 283 earlier shots for fitting and 112 later shots for development, both before the replay day. It used simulated measurement noise. This comparison keeps every camera launch fixed. Each alternate changes only rate, only axis, or both. No reference input goes into these flights.

| Floor-aligned input | Rate error, rpm | Axis error, degrees | Carry, yd | Lateral, yd | Landing, yd |
| --- | ---: | ---: | ---: | ---: | ---: |
| Camera | 1,269 | 19.67 | 8.55 | 7.14 | 12.31 |
| History rate | 808 | 19.67 | 10.41 | 7.10 | 13.75 |
| History axis | 1,269 | 18.78 | 8.58 | 6.55 | 11.89 |
| Both history estimates | 808 | 18.78 | 10.43 | 6.62 | 13.47 |

The axis-only comparison improved mean landing error but landed closer on only 7 of 17 shots. On the 15 unflagged shots, axis error rose from 7.76° to 8.04°. Keep these candidates out of scoring. With the original camera heading, the corresponding phone and combined history landing errors were 13.60 and 14.94 yd. These recomputed values differ slightly from the saved scores in the original study, which used a different flight integrator.

## Compare flight profiles independently

The shared gameplay solver at revision `75d482b` reproduced the lab's portrait-profile first landings to within 0.00000001 yd across all 187 floor-aligned flights, including diagnosis and history variants. Two earlier [five-coefficient profiles](FLIGHT-CALIBRATION.md) were fit to 273 historical virtual-range shots under that study's screening rules. Their training dates preceded both the calibration study's evaluation day and this portrait session. This comparison changes the air profile only.

| Profile | Landing error with all five reference inputs | Landing error with floor-aligned phone inputs |
| --- | ---: | ---: |
| Portrait | 6.86 yd | 12.31 yd |
| Earlier fit to landing only | 2.16 yd | 13.57 yd |
| Earlier fit to landing, height, hang time and landing angle | 2.42 yd | 13.37 yd |

The earlier profiles reproduce reference-driven flight better while giving worse results from the current phone readings. Do not switch the scoring profile on this evidence. Evaluate launch, spin and first landing independently on a new day with a measured target line, recorded tee heights and verified club selections.

## Reproduce privately

Build the [Rust CLI](RUST-IMPACT.md#build-and-check) and use Node for the course engine. Run the public fixtures without recordings.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml flight_calibration::portrait::
lead portrait-attribution --answers private/pairs.json \
  --prediction private/frozen.jsonl --flight private/Flight.json \
  --output private/first-landing.json
```

For the optional profile check, append `--air-study private/air-study/summary.json --gameplay /path/to/shared-gameplay-checkout`. This executes the Node batch adapter from that trusted checkout. Supply a checkout containing the unified gameplay solver, such as revision `75d482b`. The study rejects overlapping calibration dates, mismatched baseline flights and unsupported launches. Without the profile check it uses the local lab solver alone.

- `pairs.json` contains an Eastern ISO `date` and `shots`. Each in-session attempt has a unique positive integer `shot`, a `status` of `Paired`, `Clip estimate` or `No clip`, and `trackman.measurement`. Set `dimple` to null for a missed capture. Otherwise include its positive integer `clip` and matching `trackman_shot`. Records marked `After session` are excluded.
- The source measurement must have a unique string `id`, a timezone-aware ISO `time`, and `kind` equal to `Measurement`. Use `ballSpeed` in m/s, `launchAngle`, `launchDirection` and `spinAxisActual` in degrees, `spinRate` in rpm, and `carryActual` and signed `carrySideActual` in metres. Null measurements exclude that attempt from all error rows. The sensitivity panel removes estimated pairings and rows with nonempty `reducedAccuracy`. Reference forward distance is the positive square root of carry squared minus lateral distance squared. Use forward shots only.
- Freeze native predictions before joining references. Each JSONL row has `id` equal to the decimal clip number followed by `-0`, and `values` equal to the 12 numbers from `PortraitAnalysis.values` or null for a no-read. The optional `shadow` array comes from `historyV1`. It must preserve the three launch readings. When a shadow is absent, the history comparison retains the phone reading and reports candidate coverage. The study ignores saved flight outputs and recomputes every first landing.
- Use the capture build's private portrait `Flight.json` with drag and lift percentages. Keep recordings, shot records, coefficients and model weights private. The output contains aggregate results only and requires a new path.
