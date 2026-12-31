# Learning a ground response from simulated distance

The [ground experiment](../rust/lead/src/impact/ground.rs) predicts the change in radial distance between first landing and rest, in yards. TrackMan supplies a normalized launch, a normalized flight summary and the corresponding normalized total. The training target is total minus carry from that same record. A negative increment is valid. Radial distance change can differ from the path length across the turf.

## What the simulator can teach us

This comparison isolates ground response by supplying the first-flight summary. The first ten input columns follow the launch and flight order in [the air study](HYBRID-AIR.md). Prediction uses the five launch columns, time aloft, descent angle and terminal speed in m/s. The last quantity is calculated, never treated as a measured calibration target. The recorded carry and peak are unused by the predictor. No surface identity is inferred from a date, activity, club or ID. The model can also run on an estimated first flight. Report that chain separately since upstream errors change both the contact and the final distance.

The scalar target includes all bounces, skid and roll. Many combinations of surface behavior can reproduce it. A fitted coefficient can absorb an error in the assumed landing velocity, spin decay, ground slope or simulator conventions. To measure ground physics independently, collect synchronized incoming and outgoing velocity and spin, bounce positions, surface identity and slope, and a measured stopping point. Preserve the same ball and surface identity across repeated tests. A simulated course surface alone cannot demonstrate performance on real turf.

## Contact model

The control reduces [Arc Lab's experimental fairway](https://github.com/ichen27/arc-lab/blob/36376b44f26d4970823983a86dc2896634200cb4/packages/physics/ground.js) to motion along the landing direction on level ground. It approximates this direction as radial. It ignores lateral bounce, side spin after contact, obstacles and changes in surface. The runner refits the selected air model on each training fold and uses its terminal speed as column 11 for all comparisons within that fold. The connected pipeline passes the speed directly from the same trajectory. For isolated ten-column experiments only, a fallback estimates speed with [the public flight curve](../rust/lead/src/launch.rs) at a 40 ms integration step. Resolve that speed into forward speed `u` and positive downward speed `d` using the supplied descent. The signed rim speed `r` is negative for backspin. Use the launch spin projected by the cosine of the tilt with exponential decay at 0.04 per second for the supplied flight time. Predictions require a valid airborne launch, positive flight time through 20 seconds and descent between 0° and 90°.

For a sphere of inertia `K m R²` with `K = 0.4`, the following equations use SI units. The impulse `j` is per unit mass. Damping accounts for energy dissipated by the assumed surface before friction acts.

```
up = 0.48 d / (1 + 0.03 d)
h  = 1 / (1 + k d)
j  = clamp(h (r - u) K/(1 + K), -μ (d + up), μ (d + up))
u' = h u + j
r' = h r - j / K
```

Friction opposes slip and stops at sticking. Translation and rotation share the same impulse. Each rebound dissipates or preserves the incident kinetic energy. A hop travels `2 u' up / g` with gravity 9.80665 m/s². Reapply contact until hop height falls below 1 mm. Remaining slip stops in `|j|/(μ g)` seconds for the full sticking impulse on the ground. Integrate this constant deceleration through the skid, then use the rolling law `dv/dt = −sign(v) (a + b v²)`. Its signed stopping distance is `sign(v) log(1 + b v²/a)/(2 b)`. These analytic increments avoid time stepping through the roll.

## Calibration

Each learned model adjusts the same four parameters through a bounded logistic map centered on the control. Bounds and feature scales are engineering assumptions. The fitted response is fixed through all contacts for a given shot.

| Quantity | Fairway control | Bounds |
| --- | ---: | --- |
| Tangential damping k (s/m) | 0.03 | 0.001–0.18 |
| Sliding friction μ | 0.36 | 0.15–0.95 |
| Constant rolling deceleration a (m/s²) | 1.55 | 0.35–5 |
| Speed-dependent resistance b (1/m) | 0.025 | 0.004–0.095 |

| Candidate | Parameters that vary with the shot | Training |
| --- | --- | --- |
| `fairway` | None | Fixed physical control |
| `global_l2` | None | Levenberg–Marquardt, squared error |
| `global_robust` | None | Trust region, soft L1 |
| `conditional` | k | Linear in incoming forward, downward and rim speed |
| `conditional_nonlinear` | k | Adds squares and pairwise products |
| `conditional_joint` | k and μ | Same quadratic basis |
| `conditioned_roll` | k and b | Quadratic speed, descent and rim terms with three smooth angular basis functions and launch context |
| `conditioned_decay` | k and a | Same basis, adjusting constant rolling deceleration |
| `conditioned_turf` | k, μ and b | Adjusts damping, friction and speed-dependent resistance |
| `conditioned_turf_soft` | k, μ and b | Tighter soft L1 transition |
| `conditioned_turf_cauchy` | k, μ and b | Cauchy loss initialized with the tighter soft L1 fit |

All fits append twice the coefficient vector to distance residuals, shrinking the model toward the control. The conditional models use trust-region least squares. The soft L1 scale is 1.5 yd for the global and simple conditional models, 2 yd for the trajectory-conditioned models and 1 yd for the two tighter variants. Cauchy refinement also uses a 1 yd scale. Stop at convergence or 175 evaluations, increased to 350 for trajectory conditioning. Cauchy refinement gets up to 200 additional evaluations. Candidates that exhaust their budget on any development fold are ineligible for selection.

The trajectory-conditioned family uses Gaussian functions of descent centered at 15°, 30° and 45°, with width parameter 15°. It adds launch speed, elevation, time aloft and absolute spin tilt, plus their products with scaled descent. Features saturate at ±4. Its 44 or 64 weights stay fixed in number as training grows. A finite difference per physical parameter and the chain rule supply all weight sensitivities. On new sessions, check errors by date and trajectory, especially for shallow contact. A small vertical speed limits the friction impulse, so the modeled skid can become long even with physically bounded coefficients.

Run `cargo test --locked --manifest-path rust/lead/Cargo.toml impact::` to check the Arc Lab rebound reference, energy dissipation, signed spin transfer, skid and roll distances, learned sensitivities, invalid inputs and JSON replay. These checks use synthetic states.
