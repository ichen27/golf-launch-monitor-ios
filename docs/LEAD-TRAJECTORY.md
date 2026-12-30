# From launch to a timed ball track

The [Lead trajectory adapter](../vision/lead_physics/trajectory.py) takes launch speed in mph, elevation and direction in degrees, spin in rpm and tilt in degrees. A positive heading points right, and positive tilt sends lift to the right. The adapter has no access to the historical shot's landing or video at prediction time.

## Try the unfitted control

Use the [project Python environment](../README.md). The example uses public coefficients and includes a separate test of an absorbing practice screen.

```sh
python - <<'PY'
from vision.lead_physics.trajectory import simulate

launch = [158, 12, 0, 2650, 0]
for conditions in [
    {},
    dict(elevation_m=1350, slope=0.0175, wind_mps=[-2, 3], surface="rough"),
    dict(net_m=3.1, surface="mat"),
]:
    track = simulate(None, launch, tee_m=0.035, **conditions)
    print(track["summary"])
    print([(e["kind"], round(e["time_s"], 5)) for e in track["events"]])
PY
python -m unittest tests.test_lead_trajectory
```

For private generation, `fit(rows, through="YYYY-MM-DD")` takes the original output rows from [the hybrid loader](../vision/hybrid/data.py). The cutoff is inclusive and applies before the label filters or any fitting. `simulate(bundle["flight"], launch, **conditions)` uses the fitted states from [the generation bundle](../vision/lead_physics/fit.py). Only an explicit `None` selects the unfitted control. Keep fits and recordings private.

The air fit uses all supported launch and flight pairs up to the cutoff. The ground fit requires a supported launch, flight summary and total from the same record. Ground training gets terminal speed from the fitted air law. Both use the unchanged [selection and training functions](../vision/hybrid/experiment.py). The two fits are for generation. Test a frozen model on new dates before adding those dates to the next fit.

## Clock and labels

The center starts at `[0, 0, 0.021335 + tee_m]` in metres. Axes are forward, right and up, with positive downrange grade uphill. Time zero is ball separation in the instantaneous impulse approximation. The camera pipeline supplies pre-impact stationary samples. At 240 Hz, one sample spans 4.167 ms. The model does not resolve contact deformation during that interval.

- `times_s`, `positions_m`, `velocities_mps`, `angular_rates_rad_s` and `phases` share indices from time zero through the first sample at or after rest. Angular rates use the solver's cross-product convention. The camera frame rate changes sampling and leaves event times fixed.
- `events` records exact crossing times within the numerical trajectory, positions and both sides of each velocity and angular rate change. Preserve these knots when sampling exposures. Direct interpolation between camera frames would smear a bounce or screen collision.
- `summary` includes the first ground contact and rest coordinates, radial carry and total in yards, signed carry side, time aloft, apex in metres above the tee's ground reference, and rest time. The apex uses integrated flight knots. `net_hit` indicates a clipped track. A clipped carry measures the distance to the floor after interception when the screen precedes landing.
- `environment` identifies force and turf models, density, wind, elevation, grade, tee height, surface and optional screen distance. These are scenario settings. Screen interception and grade are separate from camera pose and image appearance.

## Shared physics and scenario assumptions

[Air training](HYBRID-AIR.md) learns the bounded `rbf_ridge` force map. The adapter evaluates the same coefficients and calls [Dimple's midpoint step](../flight.py) every 10 ms in a uniformly moving air frame. Drag and lift respond to velocity relative to wind. The two wind components are forward and right in m/s. Elevation changes both forces via the pressure ratio in [Arc Lab weather](https://github.com/ichen27/arc-lab/blob/d128cf57f7b26e5ba47178a47f69f01c1f43b1a2/packages/physics/weather.js), using the first [standard atmosphere layer](https://ntrs.nasa.gov/api/citations/20050207438/downloads/20050207438.pdf#page=39). Density at sea level remains 1.184 kg/m³. This approximation holds local temperature and composition fixed. It is separate from ground height and excludes gusts and wind shear. Spin decays at 0.04 per second before landing.

A bracketed crossing finds first contact with the supported-center plane `z = 0.021335 + slope × x`. Grade is a uniform longitudinal section with no cross slope. The model uses a vertical radius offset, consistent with a supplied center-height profile. A mesh floor and that profile need independent registration if used for close-ups. A launch below the local tangent without a tee is unsupported. A grade exceeding available rolling resistance cannot yield a stationary endpoint.

[Ground training](HYBRID-GROUND.md) learns bounded damping, friction and resistance parameters through the scalar `conditioned_turf_soft` map. The adapter applies that law to the magnitude and direction of slip at the bottom of the sphere. Translation and spin share one limited friction impulse in the local tangent frame. The [Arc Lab contact response](https://github.com/ichen27/arc-lab/blob/d128cf57f7b26e5ba47178a47f69f01c1f43b1a2/packages/physics/ground.js) supplies the fairway, rough and green profiles. Their damping, friction and constant rolling resistance scale the fitted fairway values by the corresponding surface ratios. The mat uses assumed values of 0.58 low-speed rebound ratio, 0.018 s/m damping, 0.45 friction and 1.8 m/s² rolling deceleration. They have no claim to represent a measured mat.

Gravity acts during ballistic hops and along slopes during skid and roll. Hops below 1 mm are dissipated. Rolling consumes remaining axial twist and uses the analytical speed law for constant and quadratic resistance, with a separate gravity step on grades. On level ground with aligned spin and heading, tests compare the full trace against the original scalar stopping distance. Oblique spin and grade add directions that the scalar training target cannot identify.

`net_m` optionally models a full-width, perfectly absorbing vertical plane with a vertical drop. This is a synthetic stopping case. The indoor scene pipeline uses the actual venue's separate bowed screen or padded wall contact and does not treat this idealized plane as a measured net.

## Limits and checks

The tests compare learned force and ground maps against the frozen predictors, check date isolation, the exact event clock, weather and terrain perturbations, net interception, contact energy, angular impulse and friction. The visual model must still learn from pixels. Simulation spin and hidden 3D states are diagnostic labels. Normalized simulator totals cannot validate actual turf or individual bounces. [Biber and colleagues](https://link.springer.com/article/10.1007/s12283-023-00442-4) measured velocity and spin before and after impact on natural and artificial surfaces and found substantial rigid-contact errors. An independent test needs those measurements, known surfaces and grades, plus time-resolved ball positions through rest.
