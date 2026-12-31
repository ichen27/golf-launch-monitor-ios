# Normalized range flight in OpenUSD

Use this optional study when comparing a **normalized** launch-monitor flight
with the same ball state in the [range review](OMNI-FULL-SCENE.md#individual-trackman-flights-in-omniverse).
[TrackMan normalization](https://www.trackman.com/blog/normalization-feature-explained)
calculates a trajectory under specified conditions. A better match to that
trajectory does not establish measured drag, spin decay, outdoor carry or
accuracy on a new device.

## Run a paired comparison

Use a trusted Arc Lab checkout at the pinned revision, a verified scene and the
same private exports in both runs. The study must specify the 45.93 g, 42.67 mm
golf ball and a low-spin aerodynamic calibration. The default regulation ball
also works if the study omits ball properties. A library can specify a separate
base air calibration for each compatible setup.

```sh
python -m vision.trackman_replay "$SCENES" "$ARC_LAB" "$OUT/control" "$EXPORT" \
  --golf-study "$STUDY"
python -m vision.trackman_replay "$SCENES" "$ARC_LAB" "$OUT/adjusted" "$EXPORT" \
  --golf-study "$STUDY" --range-air "$RESPONSE"
```

The second run records the response version and file SHA-256 in
`Review.json`. Compare first landing, peak, descent, time and final position
in the two `Replay.csv` files. Report missing results and equal-coverage
comparisons. Check directions and spin as well as carry. A smaller error
with the normalized launch can coincide with a larger error from the club.
For an honest test, freeze both files before opening results from new days.
Keep fitted weights, equipment, records and review layers private and out of
camera training.

## What the option changes

For the Club path, the pinned solver computes initial velocity and spin
from club delivery alone. Launch uses the reported normalized ball state.
Each path uses its own outgoing state to set a single pair of drag and lift
multipliers before integration. Contact and launch are unchanged. Matched
also uses the reference landmarks and serves only as a reconstruction.

The response file has exactly two fields, `version` set to
`normalized-range-air-v1` and `coefficients` with 90 pairs of finite numbers
in [−1, 1], ordered as log drag and log lift. A zero control for testing is

```sh
python -c 'import json; print(json.dumps(dict(version="normalized-range-air-v1", coefficients=[[0,0]]*90)))' > control-air.json
```

The [adapter](../vision/range_air.mjs) evaluates nine Gaussian basis functions
of log-scaled spin ratio for each of ten terms in speed, elevation and tilt.
Both log multipliers are bounded to ±0.04. Heading and left/right curvature
sign cannot affect the multipliers. The pinned solver checks the resulting
aerodynamic properties and integrates at 480 Hz. There is no endpoint
adjustment. The model is empirical and limited to calm, level range shots.
Do not apply it to wind, terrain, foam balls or shots with barriers.

For a separate contact study, see [Impact response](IMPACT-RESPONSE.md).
With both settings enabled, the contact calibration runs first. Each path
then evaluates air from its own outgoing ball state.
