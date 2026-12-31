# Comparing learned force laws in flight

The [Rust aerodynamic models](../rust/lead/src/impact/aero.rs) use the [same physical integrator](../rust/lead/src/launch.rs), training-only global calibration and launch domain as the [original hybrid study](HYBRID-AIR.md). The original `rbf_ridge` is the comparison model. It fits a readout of fixed Gaussian basis functions. Four alternatives test cubic splines, a hidden neural layer and a mixture of experts.

## What changes in the differential equation

For each launch, let $z$ encode launch speed, elevation, axis tilt and spin ratio. Let $u$ denote instantaneous airspeed in m/s and $s$ the instantaneous ratio of rim speed to airspeed with the existing cap. Write $C_D^0(u,s)$ and $C_L^0(u,s)$ for the shared calibrated coefficients. With $j$ denoting drag or lift, the dynamic models use

$$
C_j(u,s,z) = C_j^0(u,s) \exp\left(\operatorname{clip}\left(
b_j(z) + a_j(z)\,q(u), -0.06, 0.06
\right)\right), \qquad
q(u) = \operatorname{clip}\left(\frac{u-40}{20},-1,1\right).
$$

The network runs once at launch to supply two intercepts and two slopes. Inside each midpoint integration step the force law evaluates those coefficients at the current airspeed and spin ratio. This restricted neural differential equation keeps the learned airspeed interaction affine in $q$. The static spline has zero slopes and clips the intercepts to ±0.04.

The resulting acceleration always combines gravity, dissipative drag and perpendicular lift. The positive multipliers preserve the base model's zero lift at zero spin. Fixed mass, still air, spin decay and level ground follow the reference. The force field can depend on initial conditions even at equal instantaneous airspeed and spin. Its coefficients describe an effective simulator response and cannot independently establish the ball's material properties.

## Architectures

The shared input uses 11 cubic B-splines on $\log(1+s_0/0.05)$ with nine equally spaced breakpoints from 0 to 2.8, clamping the input at the endpoints. Ten further terms include a constant, scaled speed, sine of elevation, two mirror-symmetric tilt features and quadratic interactions. Absolute heading never enters the force predictor. A zero spin rate always uses the same tilt encoding.

| Model | Mapping to coefficient changes | Training |
| --- | --- | --- |
| `tensor_spline` | Tensor product of the 11 splines and 10 terms. Two outputs. | Deterministic ridge |
| `spline_dynamic` | Same 110 features. Four outputs including airspeed slopes. | Deterministic ridge |
| `neural_ode` | A learned 28-unit tanh layer on 21 inputs with a direct spline connection. Four outputs. | Seeded neural fit |
| `gated_ode` | Six learned softmax gates on the same 21 inputs. Each expert uses the 10 terms. A shared spline correction bypasses the gates. Four outputs. | Seeded neural fit |

The expert logits start with overlapping specializations across spin ratio. Training can adjust their specialization in all input dimensions. The neural models use the same random generator and initialization rule at each supplied seed. Dates, row IDs and reference outputs are unavailable at inference.

## Learning and evaluation

The shared air module refits the seven-parameter curve per training fold. It produces a first-order approximation to how the five flight outputs change under small log-coefficient perturbations by integrating training launches at an 18 ms step. No held-out shots enter that approximation.

For shot $i$, let $J_i$ denote the scaled sensitivity matrix, $r_i$ the scaled target minus base prediction and $h_i(\theta)$ the hidden feature vector. The training objective is

$$
\frac12 \sum_i \left\|J_i W^\top h_i(\theta)-r_i\right\|^2 +
\frac12\left\|W\Lambda\right\|_F^2 +
0.05 \left\|\theta-\theta_0\right\|_F^2 .
$$

The diagonal scales of $\Lambda$ are 6 for intercepts and 36 for slopes. The larger penalty discourages cancellation between the two terms. Static residual scales in output order are 0.45 yd carry, 0.35 yd right, 6 ft peak, 0.35 s hang and 6° descent. Dynamic variants use 0.45 yd, 0.35 yd, 1.2 ft, 0.07 s and 1.2°. These are modeling choices, so a comparison with the static model includes a change in training emphasis.

Each evaluation of the neural objective solves the ridge readout $W$ in the linearized problem, accumulating normal equations one launch at a time. At this minimum the derivative with respect to the readout vanishes. This permits analytic differentiation through the hidden activations with $W$ held fixed. [Limited-memory BFGS](../rust/lead/src/impact/aero/optimizer.rs) adjusts hidden weights for up to 25 iterations, retaining the current solution at that budget. This is variable projection on a local approximation. The gradient applies to that approximation.

Score predictions by integrating the nonlinear trajectory again at 10 ms. Poor linearization or clipping can hurt the result. The outputs are radial carry, signed right displacement, peak height, flight time and descent, with terminal speed optionally appended for the ground model. Invalid launches and landings behind the starting line remain missing. Keep predictions from supplied normalized launch separate from the end-to-end club prediction. Simulator agreement still requires independent outdoor testing before any physical accuracy claim.

Run `cargo test --locked --manifest-path rust/lead/Cargo.toml impact::aero` for the architecture checks and replace `impact::aero` with `impact::air` for the hybrid controls. The synthetic checks cover the analytic gradient against finite differences with a fresh readout solve, reproducibility, unsupported inputs, JSON replay, symmetry, terminal speed and force bounds.

The [private replay check](../rust/lead/src/impact/aero/tests.rs) verifies the pinned archive and compares five mean absolute errors on the same 144 later flights. It tests both the frozen gated model and seed-11 refits of all four alternatives on 409 earlier flights. Run it with `LEAD_EVIDENCE` set as in the [Rust workflow](RUST-IMPACT.md) and `cargo test --release --locked --manifest-path rust/lead/Cargo.toml archived_frozen_and_refitted_air -- --ignored`. This checks numerical reproduction on familiar dates.

## Limit at negligible spin

A discontinuous switch at exactly zero rpm lets an almost stationary spin vector change drag through its arbitrary tilt. Multiply the two tilt features by $s^2(3-2s)$, where $s$ is spin in rpm divided by 100 and clamped to [0, 1]. This engineering prior changes only the learned tilt dependence near zero. Continue computing actual lift with the original spin vector.
