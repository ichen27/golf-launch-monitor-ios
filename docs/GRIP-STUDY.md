# How does shaft bend change delivery for the same grip motion?

[Run the offline comparison](../rust/lead/src/grip.rs) to drive a rigid club and a bending club with identical hand motion. Both use the same length, head mass and face geometry. A single isotropic bending mode approximates the shaft in two transverse directions. No golfer, contact, flight or phone scoring model runs here.

## Two synthetic swings

Use the [Rust research CLI](../README.md#run-a-shot) from the repository root.

```sh
lead grip
cargo test --locked --manifest-path rust/lead/Cargo.toml grip::
```

[Example JSON](../examples/grip/comparison.json) records the assumptions and both deliveries. The demo accelerates a translating and rotating grip for 220 ms. The reference time is the last sample. All equipment and movement parameters are illustrative and uncalibrated.

| Club | Head speed, rigid → flexible (m/s) | Attack (°) | Dynamic loft (°) | Final head separation (mm) |
| --- | ---: | ---: | ---: | ---: |
| Driver | 47.33 → 48.61 | 1.77 → 3.16 | 17.00 → 18.55 | 28.39 |
| 7 Iron | 37.35 → 37.63 | −3.46 → −5.09 | 21.00 → 19.12 | 27.88 |

The average separation is 28.13 mm and the mean signed speed change is +0.78 m/s across these two trajectories. Loft moves in opposite directions. Changing the motion, frequency or sample time can change the sign. The head positions differ enough that a fixed ball might be struck differently or missed. Any downstream comparison assuming centered contact in both cases must reposition the ball for each case and label that assumption. These results cannot predict an equipment benefit.

## Run a measured grip path

Use a calibrated six-degree-of-freedom grip recording. The CSV has no header. Columns in order are seconds, X, Y, Z in meters, then a unit quaternion qx, qy, qz, qw taking grip coordinates into the world. Supply at least four finite samples in increasing time, spanning up to ten seconds. End at the independently identified pre-contact time. Keep real recordings and output under the ignored private directory.

```sh
lead grip --club '7 Iron' --grip private/grip.csv > private/delivery.json
```

The world frame is right-handed, with X forward, Y left and Z up. In the grip frame, the straight shaft points down local Z and the face normal points toward local X tilted upward by the specified loft. Positive reported path and face point right. Positive attack means rising. Register the grip frame to the club before capture. Smooth noisy positions independently before differentiating, and check frame gaps and clock alignment. The code interpolates the supplied samples exactly. Include a quiet lead-in because the shaft starts straight with zero relative rate.

The CLI retains the assumed equipment even on a supplied path. For bench parameters use `lead::grip::replay(&samples, club, 0.002)` with a `Club` specifying length_m, head_kg, loft_deg, frequency_hz and damping_ratio. It returns both time histories of world head position, velocity and orientation plus bending angle and strain energy at input timestamps. Frequency is the **loaded** small-angle frequency without gravity. Changing head mass while keeping this frequency fixed implicitly changes stiffness.

## Mechanical approximation

[McNally, McPhee and Henrikson](https://www.mdpi.com/2504-3900/2/6/245) used measured grip kinematics to test a flexible beam. This experiment adopts their input and validation strategy with a simpler model. A massless link of fixed length L carries a point mass m. Let p and Ω be grip position and world angular velocity, e the straight shaft direction, and n the deflected unit direction. Use ω = 2πf and damping ratio ζ.

```text
rigid position = p + L e           rigid velocity = p' + L (Ω × e)
bent position  = p + L n           bent velocity  = p' + L n'
a = (gravity − p'') / L + ω² e − 2 ζ ω (n' − Ω × n)
n'' = a − (a · n + n' · n') n
strain energy = m L² ω² (1 − e · n)
```

The radial term keeps n on the unit sphere. The shortest rotation from e to n carries the face frame with the shaft. This idealization omits distributed shaft mass, head inertia, torsion, higher modes, grip compliance and feedback to the hands. The grip can do work on the club. A speed increase alone does not establish additional energy from the shaft.

Cubic position and rotation splines drive an adaptive Runge–Kutta solver with step doubling. The [original comparison](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/77756451ead212a5d65e93346433d28a6ab7e60d) used DOP853. The numerical guard rejects bends above 30° at sampled times. This is an illustrative model boundary. Halving the maximum integration step from 2 to 1 ms changed each demo's sampled position by less than 0.001 mm and velocity by less than 0.00001 m/s. This checks numerical convergence only. [Tests](../rust/lead/src/grip/tests.rs) also verify rigid motion, the stiff limit, fixed-grip energy balance and malformed inputs.

## What would validate the model?

Measure dimensions and head mass, then loaded deflection and ring-down in both bending planes with known grip constraints. Measure twist separately. Capture synchronized grip and head poses with independent marker clusters. Withhold entire swings, sessions and golfers from tuning. Compare both models on the same grip paths against head position, orientation, velocity and delivery timing. Track failures as well as returned predictions. Check contact location independently before attaching impact or ball-flight models. A near-ball phone clip alone cannot validate grip motion or hand forces.
