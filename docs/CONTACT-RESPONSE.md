# Estimating the response of the club and ball

The [contact response](../vision/clubheads/response.py) extends the [measured clubhead study](CLUBHEADS.md) for the TSi3, a Stealth Plus scenario with a related scan and the Pro 241 7-iron. Given a right-handed delivery, the model predicts ball speed, elevation, bearing, spin rate and spin axis. These five numbers can initialize a [timed flight and ground track](LEAD-TRAJECTORY.md). A generated training scene represents a hypothesis about the collision. A historical driver label cannot establish which retail head or ball was used.

## What the measurements support

| Observation | Modeling choice | What could disprove the choice |
| --- | --- | --- |
| [Lambeth, Brunski and Brekke](https://www.mdpi.com/2504-3900/2/6/240) describe measuring rebound across a driver's face. [Experimental strain and contact-time tests](https://www.sciencedirect.com/science/article/pii/S1877705811009891) show why a face simulation also needs ball properties. | Fit the effective normal coefficient of restitution (COR) across strike location and closing speed. This approximates energy return from deformation. It cannot recover the local face deflection or contact time. | At several speeds, compare impact locations on a fixed head and ball with independently measured strike marks. Look for systematic error by location and speed. |
| [McNally and colleagues](https://www.mdpi.com/2504-3900/2/6/245) compared flexible-shaft and free-head impact simulations. Shaft resistance reduced gear effect and altered speed. | Estimate the fractions of free yaw and pitch response separately. Use both in the contact mass matrix and the final energy budget. They can also absorb errors in center of mass or strike origin. | Measure head rotation before and after impact while varying the shaft independently of the head. A camera that sees only launch cannot identify shaft stiffness. |
| [Cross and Dewhurst](https://iopscience.iop.org/article/10.1088/1361-6404/aadda8) observed ball-dependent tangential response during grip. | Couple the two tangent directions and estimate how much relative motion becomes spin. Constrain tangential impulse by friction. | Repeat identical deliveries with identified balls and controlled surface conditions. Check outgoing spin components separately from axis at low spin. |

The same idealized ball, dry contact limits and local face-angle interpretation apply throughout. The CT-derived driver radii enter the moment arms once. No verified iron scan was available. The research above motivates model structure. It supplies no fitted coefficients for these particular heads.

## Dynamics and loss

Scale the incoming head velocity by its speed and the impact impulse by ball mass times that speed. In the local normal, toe and up frame, let `K` equal ball mass times the head inverse contact mass matrix. Each rotational term is weighted by its fitted mobility in [0, 1]. Define `a = 1 + K_nn`, `b = K_tn`, `D = diag(3.5 + K_tt)`. The 3.5 includes translation and solid-sphere rotation. The coupled solve uses

    a j_n + bᵀ j_t = (1 + e) u_n
    j_t = L (u_t − b j_n)
    L = D^(−1/2) G D^(−1/2)

Here `G` is a two-by-two symmetric positive definite matrix of effective tangential gains. Fitted diagonal terms can change with closing speed in the load variants. A friction-limited solution holds the direction of the proposed tangential impulse and solves the normal equation again at a ratio of 0.45. The projected angular impulse gives two spin components in the launch frame.

For the normal response, regress `e` on a constant, normalized closing speed, the two strike coordinates, their squares and their product. Clip the result to [0, 1]. Saturate the regression coordinates beyond ±40 mm horizontally and ±30 mm vertically. The original coordinates still determine the lever. This is a limit on regression extrapolation, never a face-boundary filter.

Fit 12 parameters, or 14 with load-dependent tangential gains, using bounded trust-region reflective least squares. The standard soft-L1 loss applies to each of the following residuals, with a squared-error comparison.

- Ball-to-club speed ratio error divided by 0.04.
- Two spin component errors, each in units of `R ω / (2.5 U)`, divided by 0.009. Here `R` is ball radius and `U` is club speed.
- The chord between unit spin directions, divided by 0.2. Reduce the weight as dimensionless spin falls below 0.035. This respects angular wraparound and removes the directional penalty at zero measured spin.
- Parameter deviations from the stated centers divided by the scales in [the implementation](../vision/clubheads/response.py). The scales control regularization and relative loss weights. They have no interpretation as measured sensor noise.

The comparison starts from the previous restrained-speed model. Retain its launch angles and propose changes to speed, spin rate and spin axis. Interpolate angular differences along the short arc and taper the proposed axis update near zero spin. Finally recover one feasible contact impulse. Apply the original contact bounds, then enforce rebound and available energy with the newly estimated angular mobilities. The projection can change any proposed value.

| Trial | New speed / rate / axis fraction | Purpose |
| --- | --- | --- |
| `combined` | 0.15 / 0.25 / 0.75 | Keep most of the previous speed estimate and test stronger correction of spin direction. |
| `squared`, `load` | 0.15 / 0.25 / 0.75 | Change the loss or add dependence of grip on normal speed, one change at a time. |
| `axis`, `shrink` | 0 / 0 / 1 or 0.40 | Isolate sensitivity to the physical spin direction. |
| `joint`, `normal` | 1 / 1 / 1 or 1 / 0 / 0 | Use the complete fitted response for the three channels or only its speed. |
| `residual`, `residual_half`, `residual_load` | 1, 0.5 or 1 for speed | Fit both spin components using the shared robust kernel with a vertical gear correction and no fixed yaw term. The last variant uses the load-dependent contact solve. |

The kernel fits use [bounded dictionaries](../vision/hybrid/local.py) with at most 384 centers, 512-row accumulation blocks and iterative robust weights. The new physical parameter count stays fixed as data grows. The study fits on complete supported deliveries. Keep partially labeled velocity training separate to avoid treating missing spin as zero.

## Run and interpret the comparison

Use [the project Python environment and frozen hybrid reference](HYBRID-TRAINING.md). The original file list and matching fold map are required. Write results to a new private directory.

```sh
python -m unittest tests.test_clubhead_response tests.test_clubhead_impact tests.test_clubhead_study tests.test_hybrid_impact
python -m vision.clubheads.response_study /private/hybrid-run /private/paths.txt /private/response-run
```

The [study](../vision/clubheads/response_study.py) keeps complete dates together. It refits impact and the shared flight law on the other folds. Only shots with corresponding raw and normalized launch and complete flight and total enter the paired first-landing comparison. The miss is the horizontal distance in yards to normalized first landing, including the lateral component. The two drivers are alternate calculations on the same deliveries.

Within the ten new variants, minimize combined no-reads first and prefer mean absolute speed error within 0.10 mph of the speed-only comparator or better. Then average the [existing impact objective](../vision/hybrid/metrics.py), axis error divided by 4°, speed error divided by 3 mph and landing miss divided by 10 yd. These weights explicitly emphasize the three requested outcomes. The development choice compares new models only. Check both controls before drawing any conclusion about replacement.

`choices.json` and `frozen.json` are written before replaying later dates with the same frozen air law for every head. Use `state_for(frozen[key], choices[key])` from the study for a standalone development-trained state. For generation after scoring, `response.fit(key, inputs, y, variant)` fits on all supplied complete rows through the chosen cutoff. Use `response.predict(state, inputs)` with the [delivery input contract](HYBRID-IMPACT.md). Fitted states contain private transformed observations. Score genuinely new sessions before any future refit. A variant chosen after seeing the later replay is exploratory, even if it improved mean error on both dates.
