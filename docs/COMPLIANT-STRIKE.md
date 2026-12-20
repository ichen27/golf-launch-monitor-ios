# Finite contact for the shared seven-iron

[The contact solver](../vision/compliant_strike.mjs) predicts the five launch quantities used by [the trajectory adapter](../vision/arc_trajectory.mjs). It advances the compression and shear of one contact patch as the clubhead and ball exchange momentum. The original Arc Lab impulse model remains a separate baseline.

## Run a synthetic strike

Use Node 22 or newer from the repository root. No private inputs or additional npm packages are needed for the contact calculation.

```sh
node --input-type=module <<'JS'
import { strike } from './vision/compliant_strike.mjs'
const result = strike({
  club: '7 Iron', clubSpeed: 81, dynamicLoft: 25, attack: -4,
  face: 0, path: 0, side: 0, height: 0,
}, { trace: true })
const { speed, loft, direction, spin, axis, diagnostics: d } = result
console.log({ speed, loft, direction, spin, axis })
console.log(d.contact_ms, d.compression_mm, d.peak_normal_n, d.slip_fraction)
JS
node --test tests/compliant_strike.test.mjs
```

With the defaults the centered example gives approximately **110.59 mph, 17.90° elevation and 6,833 rpm**. Modeled contact lasts 0.495 ms and reaches 4.70 mm peak combined deflection. These values check reproducibility only.

### Conventions

- Club and ball speeds use mph. Angles use degrees. Positive path, face, launch direction and spin axis are rightward. Attack is positive upward. Face offsets are millimeters, positive toward the toe and high on the face.
- The solver assumes a stationary ball and zero initial head angular velocity. The supplied speed and angles represent the incoming head translation. Any energy loss to turf before ball contact belongs upstream.
- The optional trace uses time in seconds from initial contact. Each row describes a midpoint, its step duration, compression in meters, force in newtons and slip in meters per second. The two shear components use left and up in the local face plane. The reported impulse vector uses forward, right and up in the target frame.
- `impactShot(settings, delivery, flight, options)` passes only the launch quantities and settings into the supplied flight function. It preserves the launch envelope of the Arc Lab impact path. A rejected launch counts as a no-read in evaluation.

## Mechanical model

**Normal load.** The core, mantle, cover and face use the four series stiffnesses from [Dimple mechanics](../course/engine/mechanics.js), respectively 2.5, 8, 10 and 16 MN/m. Effective stiffness is the inverse sum of the four compliances. The damping ratio is a compliance-weighted mean with the original dependence on normal approach speed. The normal force equals stiffness times compression plus damping times compression rate, bounded below by zero. The solver shortens the final step as unloading reaches zero force. Compression includes face deflection.

**Shear.** The two tangential springs share a friction bound. A sticking trial stores deformation at the relative surface velocity. When the trial force exceeds the product of friction and normal force, the solver projects it onto that circle. Slip takes up the excess motion. This allows a gripping patch to release stored energy and permits changes between sticking and sliding during one strike. Spin follows from integrated torque on the ball. There is no added spin multiplier or rpm offset.

**Head rotation.** The [free-head geometry](../course/range/freeHead.js) supplies the 8 mm center depth and three illustrative principal moments. The 266 g head and a uniform 45.93 g sphere of radius 21.335 mm contribute translation and rotation to the contact response. Equal and opposite impulses at the displaced point produce head recoil, head rotation and ball spin. The contact normal and lever arms stay fixed over this short interval. The solver approximates a single patch. It does not resolve groove geometry, individual ball layers in space, a changing patch radius, shaft vibration or moisture.

**Checks.** Implicit midpoint integration updates the velocities and spring deflections together. The solver checks net changes in linear and angular momentum and independently integrates dashpot and sliding losses. The remaining elastic energy at separation is reported separately as internal energy. The sum of those three terms is the energy removed from rigid-body motion. Head rotation is tracked as kinetic energy. Avoid counting it again in an outer energy budget that already groups all untracked motion into a residual. Solver tests cover undamped and damped analytical solutions, per-step friction, mirrored strikes, 108 combinations of delivery and friction, and convergence at a quarter of the default step.

## Parameters and evidence

| Option | Default | Meaning |
| --- | ---: | --- |
| `friction` | 0.23 | Dimple contact friction limit |
| `shearRatio` | 0.55 | Tangential stiffness divided by normal stiffness |
| `shearDamping` | 0.35 | Tangential damping as a fraction of critical damping using the mean inverse tangential mass |
| `lossScale` | 1 | Multiplier on the normal damping ratio |
| `stepUs` | 1 | Maximum integration step in microseconds |
| `trace` | false | Include force and slip history |

The default shear parameters are engineering assumptions. No measured spin value enters the solver. Individual balls and clubfaces require separate checks. [Cross and Dewhurst](https://digitalcommons.uri.edu/mcise_facpubs/166/) found that grip and ball construction influence outgoing spin. [Broadie and Nuttall](https://www.mdpi.com/2504-3900/49/1/27) analyzed the interaction of friction, tangential compliance and launch direction. These findings motivate solving shear together with launch speed and angle.

[Caldwell and McPhee](https://link.springer.com/article/10.1007/s12283-024-00456-6) compared five impact models against club and ball measurements. A two-layer volumetric contact model performed best for their seven-iron comparison. This implementation uses a simpler effective spring and damper. The published error rates do not transfer to it.

Evaluate identical deliveries for both solvers. Freeze parameters before using held-out labels. Report coverage, spin magnitude, signed spin axis, speed, elevation and direction separately. Lower spin error alone can conceal worse launch prediction. The [measurement standard](MEASUREMENT-STANDARD.md) describes the required split and coverage checks.
