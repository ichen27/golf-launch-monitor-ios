# From club delivery to ball launch

[Impact experiment](../rust/lead/src/impact/contact/hybrid.rs) · [Data contract](IMPACT-EVIDENCE.md) · [Contact tests](../rust/lead/src/impact/contact/tests.rs)

The predictor takes a selected club, handedness and seven delivery readings. The intended outputs in order are ball speed in mph, elevation and direction in degrees, spin in rpm and axis in degrees. This experiment uses the raw launch reference. A date, quality flag, ball reading or landing cannot be used as a predictor.

The scope is an initially stationary regulation ball and an approaching, right-handed delivery. Missing and left hand records are unresolved for the signed strike convention. Other no-reads include unsupported club labels, nonfinite or incomplete delivery, speed outside (0, 200] mph, input angle magnitudes at least 90° and offsets at least a metre in magnitude. These broad numerical guards do not establish a clubface boundary. A predicted downward velocity remains a collision result and needs separate handling before flight.

## Comparisons

| Candidate | Intervention |
| --- | --- |
| `physics` | Replays [Dimple’s browser control](../course/range/impact.js) in Rust. A separate Node check verifies the port against the browser code. It shares the legacy Arc Lab impulse equations but has its own input limits. Unsupported clubs and the old ellipse remain visible as control failures. |
| `unfit` | The dry impulse prior passed through the same constraints as the learned variants, without a fitted correction. It has broader club support and omits the browser model's independent post-impact spin offsets. |
| `direct` | Robust regression of ball speed, two launch angles and two spin components directly from nonlinear delivery features. It has no conservation guarantee. |
| `contact_ridge` | Fits five local impulse corrections with squared error and ridge regularization, using a linear solve. |
| `contact_huber` | Same inputs and ridge penalty, with independent robust reweighting per component. |
| `contact_nonlinear` | Adds quadratic interactions, saturated features and one-sided strike terms to the robust contact fit. |
| `contact_spectral` | Uses a robust fit with 48 pairs of random Fourier features on scaled delivery and club family. The fixed basis (seed 17, frequency standard deviation 0.8) keeps model size independent of the shot count. |
| `contact_stack` | Fits blending fractions using only internal date-held-out predictions from direct and spectral models, then applies the shared contact constraints. |
| `contact_local` | Laplacian kernel on scaled delivery and club family, ridge penalty 0.03. |
| `contact_smooth` | Gaussian kernel on smoother delivery features with a 0.3 penalty. |
| `contact_robust` | Four local ridge solves, reweighting high residuals with a soft L1 rule using the median error in each channel. |
| `contact_gear` | The same robust fit around a half-strength legacy gear prior within the final impulse projection. |

[Local regression](../rust/lead/src/impact/kernel.rs) fits velocity and angular impulse with separate label masks. It uses all unique training coordinates up to 384, then a seeded sample of 384 centers with a Nyström approximation, accumulating the system in blocks of 512. The fitted dictionary contains transformed delivery data. Keep it private. The gear prior subtracts 17.5 rpm per mm high and 0.25° per mm toe for drivers and woods or 0.06° for other clubs. These are illustrative starting values. The solver projects the entire correction before generating launch and spin.

Compare the learned variants to `unfit` to isolate learning from changes in solver coverage and geometry support. Also compare on common reads against `physics`. Neither comparison verifies real strike location, physical equipment properties or behavior on a fresh session.

## Contact assumptions

Use forward, right and up axes. The ball has mass 45.93 g, radius 21.335 mm and moment of inertia $I=0.4mR^2$. The local face direction comes from reported face angle and dynamic loft. No extra bulge or roll adjustment is added. The selected club supplies a generic head mass with family estimates for hybrids and unsupported legacy profiles. For toe and height coordinates $s,h$ in millimetres, the prior uses the existing effective point mass

$$M=M_0/(1+(s/50)^2+(h/38)^2).$$

This approximates off-center losses. It does not determine whether the reported coordinates lie on a particular physical head. Exact club selection, head inertia, face flex, shaft work and prior turf effects remain uncertain.

The dry impulse uses normal restitution 0.8, a 0.78 factor on the sticking tangential response and a tangential-to-normal impulse cap of 0.23. The learned corrections adjust three velocity components in the original face frame and two spin components in the outgoing frame. Velocity is normalized by incoming club speed. Spin is represented as back and transverse angular velocity scaled by $R/(2.5 v_{club})$. This avoids a discontinuity at ±180°. A velocity-only record provides no spin supervision. Both spin components are masked together.

The candidate velocity and angular velocity determine an effective contact normal. The angular impulse equation gives the component perpendicular to velocity. The forward component closes the unit vector. Limit the shift to 7° around the original face, project the normal impulse onto restitution between zero and one, and limit the tangential impulse to 0.45 times the normal impulse. These bounds are modeling assumptions. The tangential direction can represent unresolved off-center effects. The ratio cap alone does not establish sliding friction or identify a material coefficient.

For incoming head velocity $U$, impulse $J$ and corrected unit normal $n$, use the same impulse for outgoing velocity $v$, recoil $U'$ and spin $\omega$.

$$m v=J,\qquad M U'=M U-J,\qquad I\omega=(-R n)\times J.$$

Limit tangential impulse further using the positive root of the energy inequality with normal impulse fixed.

$$\tfrac12 m|v|^2+\tfrac12 M|U'|^2+\tfrac12 I|\omega|^2 \le \tfrac12 M|U|^2.$$

The residual is dissipated energy under a zero external work assumption. This budget applies to a reduced point mass at contact. It does not resolve the angular response of an entire club, shaft and golfer.

## Fitting and checks

Features use fixed scales, delivery angles, strike offsets, five broad club families and interactions. The squared-error solvers leave the intercept unpenalized. Robust variants solve six iteratively reweighted ridge systems per coordinate, with a Huber threshold of 1.5 times the current median absolute residual and a numerical floor. Ridge penalties are 0.4 for direct, 8 for the base contact features and 64 for the expanded contact features. Constants and the choice of feature families are development settings.

The stack partitions sorted unique training dates cyclically across up to three inner folds. Each submodel predicts the excluded dates. For each correction coordinate the stack selects a direct-model fraction from 0 through 1 in steps of 0.1 minimizing held-out absolute error, skipping missing labels or failed pairs. Ties and absent evidence favor the contact model. Finally it refits both submodels on the available outer training fold. The saved artifact consists of numeric coefficients, candidate names and any blending fractions. It requires the same feature implementation and pinned dependencies for inference.

Run `cargo test --locked --manifest-path rust/lead/Cargo.toml impact::contact` from the repository root. Checks cover unmodified control parity on a centered shot, no-read alignment, unclamped offsets, serialization, spin masks, held-out date separation and extreme synthetic corrections. The stress test reconstructs recoil, energy, torque impulse, restitution and friction from 300 generated examples. These are algebraic tests of the assumed model.

[Measured head experiments](CLUBHEADS.md) test how CT-derived curvature and rotational recoil affect the same club deliveries.
