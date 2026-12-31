# Independent measurements at impact

[Impact measurement](../vision/impact_measurement.py) reduces synchronized, calibrated **3D positions** from a lab capture to angular velocity, apparent normal restitution and energy transfer. This is a measurement step for [material studies](OMNI-FULL-SCENE.md). Arc Lab remains the only forward solver. The importer cannot reconstruct these tracks from scalar TrackMan data. It does not triangulate pixels or estimate launch from a phone video.

For a controlled series, use the [two-date session guide](IMPACT-SESSION.md) to plan randomized strikes, register the center-frame axes, audit every attempt and compare paired replays.

## Capture

1. Survey the head with the markers installed. Locate its mass center, measure mass and inertia about that center, and register at least four widely spaced, uniquely identified rigid markers. Include transverse and depth separation where possible. Register the actual strike and local face normal independently of the ball flight. Allow for face curvature. A shaft or hosel marker by itself cannot define a rigid head pose.
2. Use two overlapping, hardware-synchronized global-shutter views with independent scale and distortion calibration. A practical starting point for an impact rig is 20,000 frames/s. At 40 m/s a 5 µs exposure spans 0.20 mm. Verify lighting, blur and calibration using a moving reference before collecting strikes. A [stereo driver study](https://docs.lib.purdue.edu/resec-isea/2022/session05/2/) measured pre- and post-impact angular velocity. A [club delivery study](https://www.mdpi.com/2504-3900/49/1/96) describes head and ball markers. The time limits below are specific to this reducer.
3. Record first touch and separation on the same clock. Mark the ball for independent optical spin measurement if available. Reconstruct ordered 3D head markers and the center of the ball in meters. Use short, disjoint fits ending before first touch and starting after separation. Exclude deformed-ball frames. A [typical contact of about 450 µs](https://www.usga.org/equipment-standards/research-and-test-center-primer.html/1000) spans about nine 20 kHz intervals. A single 240 Hz interval is 4.17 ms. Resampling cannot supply missing observations.
4. Keep the club, ball model, surface and export settings fixed across a mixed order of center, high, low, toe and heel strikes. Start with clean contact. In a separate turf block measure head speed before the brush and at first touch. Only the earlier speed can be used as input to an additional pre-impact turf loss. Keep real data private.

[TrackMan's conventions](https://www.trackman.com/blog/club-data-definitions) use a geometric reference point for delivery and a face orientation near maximum compression. The local velocity of the material at first touch can differ from the reported center velocity. A swing radius describes the path. It does not determine the rigid head's spin.

## Record and units

Each record is a Python dictionary compatible with JSON. The mass center is the head-frame origin. Express all survey data in a consistent right-handed frame with local X along the strike normal toward the ball, Y along the chosen toe axis and Z up the face. The fixed lab frame is also right-handed. Order every marker array identically.

| Field | Meaning |
| --- | --- |
| `markersM`, `strikeM` | M × 3 survey and 3-vector to the struck face point in local meters |
| `headMassKg`, `headInertiaKgM2` | Head mass and 3 × 3 symmetric inertia tensor in the same local frame |
| `ballMassKg`, `ballRadiusM` | Actual ball mass and radius |
| `firstTouchS`, `separationS` | Ordered timestamps on the capture clock, in seconds |
| `before`, `after` | Each contains `timeS` (N), `headM` (N × M × 3) and `ballM` (N × 3). Positions are in the lab frame. |
| `ballOmegaRadS`, `ballInertiaKgM2` | Optional pair giving outgoing spin vector in rad/s and scalar moment of inertia for an isotropic ball |

The following synthetic check runs from the repository root with the test dependencies installed.

```sh
python -m unittest discover -s tests -p test_impact_measurement.py
python - <<'PY'
from runpy import run_path
from vision.impact_measurement import measure, rotation_input
r = run_path("tests/test_impact_measurement.py")["observation"]()
pre = {key: r["before"][key] for key in ("timeS", "headM")}
print(rotation_input(r["markersM"], pre, r["firstTouchS"]))
audit = measure(r)
print(audit["normalRestitution"], audit["translationFraction"])
PY
```

The example should return a local rate near [2, −20, 12] rad/s, restitution about 0.80354 and a translational fraction about 0.39390. These are numerical fixtures. Validate the physical rig with reference motion and repeat captures before interpreting a measured change.

## Keep observation and prediction separate

`rotation_input` takes only the surveyed markers, pre-impact head track and first-touch time. It returns `headOmegaRadS`, which can override the rate assumption on a study head with a shaft profile. Check the axes before copying this vector into a delivery. Arc Lab uses a horizontal toe axis. For a rolled face, express vectors and the survey in the solver's basis first. In a reflected coordinate system, angular velocities are axial vectors. Reconstruct pose in the desired right-handed frame or apply the determinant sign to the transformed rate. The study assumes principal head axes. Preserve full-tensor measurements for the audit when the solver approximation is unsuitable.

`measure` needs both windows. It fits each rigid pose with a proper rotation and estimates center velocity and angular rate independently on each side of the collision. For an initially stationary ball, the contact velocity is the center velocity plus **ω × r**. Following [the relative normal speed definition](https://www.mdpi.com/2504-3900/49/1/47), divide the outgoing ball-minus-face separation speed by the incoming face approach speed. Use the original normal for both projections and rotate the same surveyed arm with the head. This is an apparent response for one ball, strike and support condition. Sliding, local deformation and migration of the point of contact limit its interpretation.

`translationFraction` divides the outgoing ball translation energy by the incoming head translation plus rotation energy. When separately measured spin and inertia are present, `ballEnergyFraction` includes ball spin energy too. This ratio excludes shaft, grip and turf work. It is neither a closed-system efficiency nor an intrinsic property of one material. Values above one trigger `outsidePassiveRange` and remain visible for review.

Do not feed post-impact rates, observed restitution, smash factor, ball energy or launch outcomes back into the same shot. Fit contact settings on earlier sessions, freeze them and score a different session. Retain rejected records and compare the same shots with rotation enabled and disabled.

## Rejection and uncertainty

The reducer requires at least five samples per side, each window covering 0.15–1 ms with intervals no longer than 100 µs and a gap of at most 150 µs at the impact boundary. It checks marker spread, rigid fit, track residuals, a stationary ball, start and release geometry, continuity and valid approach and separation. The limits in the code are provisional screening choices. A passing fit does not certify metrology accuracy. Constant calibration bias, measurement delay, acceleration and camera clock drift can survive these checks. Repeat captures with a known rotating fixture, vary the fitting window and report errors and rejection counts together.
